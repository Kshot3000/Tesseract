//! Registrations carried in block bodies (SPEC §12): a commitment or an
//! operational certificate lands only on the branch of the block that
//! carries it, timed from that block's slot.

use tesseract::block::{Block, Header, Registration};
use tesseract::chain::{Added, ChainStore};
use tesseract::forge::Forger;
use tesseract::kes::KesKey;
use tesseract::ledger::{Error, Ledger};
use tesseract::params::Params;

fn setup(n: usize) -> (Ledger, Vec<Forger>) {
    let params = Params::small();
    let mut ledger = Ledger::new(params.clone(), [42; 32]);
    let mut pools: Vec<Forger> = (0..n)
        .map(|i| Forger::new(&[i as u8 + 50; 32], &params))
        .collect();
    for p in pools.iter_mut() {
        p.register(&mut ledger, 100).unwrap();
        p.commit(&mut ledger, 0, None).unwrap();
        p.commit(&mut ledger, 1, None).unwrap();
    }
    (ledger, pools)
}

/// Pool `i` forges a header at its first leader slot after `from`, on `state`.
fn forge_on(state: &Ledger, pools: &mut [Forger], i: usize, from: u64) -> Header {
    let mut view = state.clone();
    let s = (from..)
        .find(|&s| pools[i].check_leader(&mut view, s).is_some())
        .unwrap();
    pools[i].forge(&mut view, s, b"txs").unwrap()
}

/// Pool `i` forges a block carrying `regs` at its first leader slot after
/// `from`, on `state`.
fn forge_block_on(
    state: &Ledger,
    pools: &mut [Forger],
    i: usize,
    from: u64,
    regs: Vec<Registration>,
) -> Block {
    let mut view = state.clone();
    let s = (from..)
        .find(|&s| pools[i].check_leader(&mut view, s).is_some())
        .unwrap();
    pools[i].forge_block(&mut view, s, regs).unwrap()
}

/// After applying `h` to `state`.
fn after(state: &Ledger, h: &Header) -> Ledger {
    let mut s = state.clone();
    s.apply(h).unwrap();
    s
}

#[test]
fn commitment_carried_in_a_block_counts_only_on_that_branch() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 10);
    let spe = genesis.params.slots_per_epoch;

    // Pool 0's commitment for epoch 2, carried by a block pool 1 forges.
    let c = pools[0].prepare_commitment(2, spe);
    let reg = Registration::Commitment {
        pool: pools[0].pool_id(),
        epoch: 2,
        commitment: c,
    };
    let a1 = forge_block_on(&genesis, &mut pools, 1, 0, vec![reg]);
    // Rule 7.1 is timed from the slot the registration lands in: it must
    // settle a stability window before epoch 1 starts.
    assert!(
        a1.header.body.slot + genesis.params.stability_window <= spe,
        "carrying block landed too late for the settlement rule"
    );
    assert_eq!(store.add_block(&a1), Ok(Added::NewTip { rolled_back: 0 }));
    let a_state = store.tip_state().clone();

    // A competing branch that never carried the registration. (Pool 1's
    // next leader slot, not a1's: the hash KES refuses to sign one slot
    // twice, even on a different branch.)
    let b1 = forge_on(&genesis, &mut pools, 1, a1.header.body.slot + 1);
    assert_eq!(store.add(&b1), Ok(Added::SideBranch));
    let b_state = after(&genesis, &b1);

    // In epoch 2, pool 0 can lead on branch A (the commitment is in its
    // state) but not on branch B (no commitment there). Same KES rule:
    // hd_b uses pool 0's next leader slot after hd_a's.
    let hd_a = forge_on(&a_state, &mut pools, 0, 2 * spe);
    after(&a_state, &hd_a);
    let hd_b = forge_on(&b_state, &mut pools, 0, hd_a.body.slot + 1);
    let mut s = b_state.clone();
    assert_eq!(s.apply(&hd_b), Err(Error::NoCommitment { epoch: 2 }));
}

#[test]
fn block_whose_body_hash_does_not_match_is_rejected() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 10);
    let c = pools[0].prepare_commitment(2, genesis.params.slots_per_epoch);
    let reg = Registration::Commitment {
        pool: pools[0].pool_id(),
        epoch: 2,
        commitment: c,
    };
    let mut block = forge_block_on(&genesis, &mut pools, 1, 0, vec![reg]);
    // Swap the registrations after the header was signed over their hash.
    block.registrations.clear();
    assert_eq!(store.add_block(&block), Err(Error::WrongBodyHash));
}

#[test]
fn late_commitment_in_a_block_invalidates_the_block() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 10);
    let spe = genesis.params.slots_per_epoch;
    let c = pools[0].prepare_commitment(2, spe);
    let reg = Registration::Commitment {
        pool: pools[0].pool_id(),
        epoch: 2,
        commitment: c,
    };
    // First leader slot too late for the commitment to settle before
    // epoch 1 starts (deadline: slot + stability window <= slots per epoch).
    let late_from = spe - genesis.params.stability_window + 1;
    let block = forge_block_on(&genesis, &mut pools, 1, late_from, vec![reg]);
    let slot = block.header.body.slot;
    assert_eq!(
        store.add_block(&block),
        Err(Error::LateCommitment {
            target: 2,
            slot: Some(slot)
        })
    );
}

#[test]
fn opcert_carried_in_a_block_counts_only_on_that_branch() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 10);
    let params = genesis.params.clone();
    let scheme_id = params.scheme_id_at(0);

    // Pool 0's next operational certificate (counter 1), bound to a fresh
    // KES key the forger will rotate to below (same seed, so same key).
    let new_kes = KesKey::generate(
        params.kes_scheme(),
        &[7; 32],
        params.max_kes_periods,
        params.slots_per_kes_period,
    );
    let new_oc = pools[0]
        .cold
        .issue_opcert(scheme_id, None, new_kes.public_key(), 1, 0);
    let reg = Registration::OpCert {
        pool: pools[0].pool_id(),
        opcert: new_oc,
    };

    // Branch A: a block by pool 0, then a block carrying the new
    // certificate (both signed with the old key, counter 0).
    let a1 = forge_on(&genesis, &mut pools, 0, 0);
    assert_eq!(store.add(&a1), Ok(Added::NewTip { rolled_back: 0 }));
    let a1_state = after(&genesis, &a1);
    let a2 = forge_block_on(&a1_state, &mut pools, 0, a1.body.slot + 1, vec![reg]);
    assert_eq!(store.add_block(&a2), Ok(Added::NewTip { rolled_back: 0 }));
    let a2_state = store.tip_state().clone();

    // Branch B from genesis: never carries the certificate.
    let b1 = forge_on(&genesis, &mut pools, 1, 0);
    assert_eq!(store.add(&b1), Ok(Added::SideBranch));
    let b_state = after(&genesis, &b1);

    // The certificate carried by a2 only takes effect after the activation
    // delay (§7a), timed from a2's slot. Forge an old-key header at a slot
    // past activation now, while the forger still holds the old key.
    let activation = a2.header.body.slot + genesis.params.opcert_activation_delay;
    let old_late = forge_on(&a2_state, &mut pools, 0, activation);

    // Pool 0 rotates to the new key (registered into a scratch ledger;
    // the rotation itself is not the thing under test).
    let mut scratch = genesis.clone();
    pools[0]
        .rotate_kes(&mut scratch, &[7; 32], 0, None)
        .unwrap();

    // On branch A, before activation the new certificate is not current
    // yet: the rotated key's header is stale, exactly as on a branch that
    // never carried it.
    let early = forge_on(&a2_state, &mut pools, 0, a2.header.body.slot + 1);
    assert!(
        early.body.slot < activation,
        "test needs a pre-activation lead"
    );
    let mut s = a2_state.clone();
    assert_eq!(s.apply(&early), Err(Error::StaleOpCert));

    // From the activation slot on, branch A's new certificate is current:
    // the rotated key leads, and the old key's header is the stale one.
    let hd_a = forge_on(&a2_state, &mut pools, 0, activation);
    after(&a2_state, &hd_a);
    let mut s = a2_state.clone();
    assert_eq!(s.apply(&old_late), Err(Error::StaleOpCert));

    // On branch B the ledger still holds counter 0: the same forger's
    // header is stale there. (Forged after hd_a's slot: a KES key cannot
    // evolve backwards to an earlier period.)
    let hd_b = forge_on(&b_state, &mut pools, 0, hd_a.body.slot + 1);
    let mut s = b_state.clone();
    assert_eq!(s.apply(&hd_b), Err(Error::StaleOpCert));
}

#[test]
fn payload_is_bound_by_the_body_hash() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 10);
    let mut view = genesis.clone();
    let s = (0..)
        .find(|&s| pools[1].check_leader(&mut view, s).is_some())
        .unwrap();
    let block = pools[1]
        .forge_block_with_payload(&mut view, s, vec![], b"txs")
        .unwrap();
    assert_eq!(
        store.add_block(&block),
        Ok(Added::NewTip { rolled_back: 0 })
    );

    // Changing the payload after the header was signed over its hash is
    // the same offence as swapping the registrations.
    let mut tampered = block.clone();
    tampered.payload = b"other txs".to_vec();
    let mut store2 = ChainStore::new(genesis.clone(), 10);
    assert_eq!(store2.add_block(&tampered), Err(Error::WrongBodyHash));
}

#[test]
fn rival_block_differing_only_by_payload_is_a_valid_second_block() {
    let (genesis, mut pools) = setup(2);
    let spe = genesis.params.slots_per_epoch;
    // A cloned key state for pool 1 (same seed, [51; 32] in `setup`): the
    // hash KES refuses to sign one slot twice, so equivocation needs the
    // twin — the forward-security failure KES exists to punish.
    let mut twin = Forger::new(&[51u8; 32], &genesis.params);
    twin.prepare_commitment(0, spe);
    twin.prepare_commitment(1, spe);

    let mut view = genesis.clone();
    let s = (0..)
        .find(|&s| pools[1].check_leader(&mut view, s).is_some())
        .unwrap();
    let original = pools[1]
        .forge_block_with_payload(&mut genesis.clone(), s, vec![], &[])
        .unwrap();
    let rival = twin
        .forge_block_with_payload(&mut genesis.clone(), s, vec![], b"rival")
        .unwrap();

    // Same slot, same parent, same pool — two different valid blocks.
    assert_eq!(original.header.body.slot, rival.header.body.slot);
    assert_eq!(original.header.body.prev, rival.header.body.prev);
    assert_ne!(original.header.hash(), rival.header.hash());
    let mut store_a = ChainStore::new(genesis.clone(), 10);
    assert_eq!(
        store_a.add_block(&original),
        Ok(Added::NewTip { rolled_back: 0 })
    );
    let mut store_b = ChainStore::new(genesis.clone(), 10);
    assert_eq!(
        store_b.add_block(&rival),
        Ok(Added::NewTip { rolled_back: 0 })
    );
}

/// KNOWN GAP (SPEC §12, issue #175), not desired behaviour: a commitment
/// registration carries no credential binding it to the pool it names, and
/// the first root for a pool and epoch wins. An attacker that produces an
/// early block can therefore burn a victim's future epoch with a bogus
/// root; the victim's genuine, on-time commitment is accepted but ignored.
/// The prototype has no transaction/authentication layer, so this pins the
/// prototype as coded, not what a real Cardano transaction layer would do.
#[test]
fn known_gap_unauthenticated_bogus_commitment_burns_a_victims_epoch() {
    let (genesis, mut pools) = setup(2);
    let spe = genesis.params.slots_per_epoch;
    let genuine_root = pools[0].prepare_commitment(2, spe);
    let bogus_root = [0xa5; 32];
    assert_ne!(bogus_root, genuine_root);
    let bogus = Registration::Commitment {
        pool: pools[0].pool_id(),
        epoch: 2,
        commitment: bogus_root,
    };
    let genuine = Registration::Commitment {
        pool: pools[0].pool_id(),
        epoch: 2,
        commitment: genuine_root,
    };
    let on_time = |slot: u64| slot + genesis.params.stability_window <= spe;

    // Pool 1's real early block carries the bogus root naming pool 0. No
    // signature or other pool-0 credential exists in the registration for
    // the ledger to check.
    let attack = forge_block_on(&genesis, &mut pools, 1, 0, vec![bogus]);
    assert!(on_time(attack.header.body.slot));
    let mut attacked = genesis.clone();
    assert_eq!(attacked.apply_block(&attack), Ok(()));

    // Pool 0's genuine commitment then lands on time, in its own real block
    // on the same branch. It is accepted (`Ok`), not refused as a conflict.
    let genuine_block = forge_block_on(
        &attacked,
        &mut pools,
        0,
        attack.header.body.slot + 1,
        vec![genuine.clone()],
    );
    assert!(
        on_time(genuine_block.header.body.slot),
        "genuine commitment must still meet rule 7.1"
    );
    assert_eq!(attacked.apply_block(&genuine_block), Ok(()));

    // Control branch from the same genesis: the genuine root lands first.
    // Pool 1 carries it at its next leader slot, because its hash KES
    // cannot sign the attack block's slot twice.
    let control_block = forge_block_on(
        &genesis,
        &mut pools,
        1,
        attack.header.body.slot + 1,
        vec![genuine],
    );
    assert!(on_time(control_block.header.body.slot));
    let mut control = genesis.clone();
    assert_eq!(control.apply_block(&control_block), Ok(()));

    // On the attacked branch the genuine registration changed nothing:
    // pool 0's epoch-2 leader proof, made with its own iVRF key, is checked
    // against the bogus root and refused.
    let victim_header = forge_on(&attacked, &mut pools, 0, 2 * spe);
    assert_eq!(attacked.apply(&victim_header), Err(Error::BadLeaderProof));

    // The same pool and iVRF key validate where the genuine root landed
    // first. A later leader slot than the refused header's, so the hash KES
    // never re-signs an offset.
    let control_header = forge_on(&control, &mut pools, 0, victim_header.body.slot + 1);
    assert_eq!(genesis.params.epoch_of(control_header.body.slot), 2);
    assert_eq!(control.apply(&control_header), Ok(()));
}
