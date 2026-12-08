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

    // Pool 0 rotates to the new key (registered into a scratch ledger;
    // the rotation itself is not the thing under test).
    let mut scratch = genesis.clone();
    pools[0].rotate_kes(&mut scratch, &[7; 32], 0).unwrap();

    // On branch A the new certificate is on chain: the rotated key leads.
    let hd_a = forge_on(&a2_state, &mut pools, 0, a2.header.body.slot + 1);
    after(&a2_state, &hd_a);
    // On branch B the ledger still holds counter 0: the same forger's
    // header is stale there. (Forged after hd_a's slot: a KES key cannot
    // evolve backwards to an earlier period.)
    let hd_b = forge_on(&b_state, &mut pools, 0, hd_a.body.slot + 1);
    let mut s = b_state.clone();
    assert_eq!(s.apply(&hd_b), Err(Error::StaleOpCert));
}
