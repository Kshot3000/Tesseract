use std::time::{Duration, Instant};

use tesseract::block::{Block, Header};
use tesseract::forge::Forger;
use tesseract::kes::KesSig;
use tesseract::ledger::{Error, Ledger, COMMITMENT_HORIZON_EPOCHS};
use tesseract::params::{KesScheme, Params};

fn setup(n: usize) -> (Ledger, Vec<Forger>) {
    setup_with(n, KesScheme::HashWots)
}

fn setup_with(n: usize, scheme: KesScheme) -> (Ledger, Vec<Forger>) {
    let params = Params::small().with_kes(scheme);
    let mut ledger = Ledger::new(params.clone(), [42; 32]);
    let mut pools: Vec<Forger> = (0..n)
        .map(|i| Forger::new(&[i as u8 + 1; 32], &params))
        .collect();
    for p in pools.iter_mut() {
        p.register(&mut ledger, 100).unwrap();
        p.commit(&mut ledger, 0, None).unwrap();
        p.commit(&mut ledger, 1, None).unwrap();
    }
    (ledger, pools)
}

/// First slot >= `from` where pool `i` leads.
fn next_lead(ledger: &mut Ledger, pools: &[Forger], i: usize, from: u64) -> u64 {
    (from..)
        .find(|&s| pools[i].check_leader(ledger, s).is_some())
        .unwrap()
}

fn forge_at(ledger: &mut Ledger, pools: &mut [Forger], i: usize, from: u64) -> Header {
    let s = next_lead(ledger, pools, i, from);
    pools[i].forge(ledger, s, b"txs").unwrap()
}

#[test]
fn honest_block_is_accepted() {
    let (mut ledger, mut pools) = setup(3);
    let hd = forge_at(&mut ledger, &mut pools, 0, 0);
    ledger.apply(&hd).unwrap();
    assert_eq!(ledger.tip().unwrap().1, 0);
}

#[test]
fn non_leader_slot_is_rejected() {
    let (mut ledger, mut pools) = setup(3);
    let s = (0..)
        .find(|&s| pools[0].check_leader(&mut ledger, s).is_none())
        .unwrap();
    // Forge anyway, skipping the leader check.
    let hd = pools[0].forge(&mut ledger, s, b"txs").unwrap();
    assert_eq!(ledger.apply(&hd), Err(Error::NotLeader));
}

#[test]
fn stolen_slot_proof_is_rejected() {
    let (mut ledger, mut pools) = setup(3);
    let mut hd = forge_at(&mut ledger, &mut pools, 0, 0);
    // Another pool tries to claim the win as its own.
    hd.body.pool_id = pools[1].pool_id();
    assert_eq!(ledger.apply(&hd), Err(Error::BadLeaderProof));
}

#[test]
fn tampered_header_is_rejected() {
    let (mut ledger, mut pools) = setup(3);
    let mut hd = forge_at(&mut ledger, &mut pools, 0, 0);
    hd.body.body_hash[0] ^= 1;
    assert_eq!(ledger.apply(&hd), Err(Error::BadKesSignature));
}

#[test]
fn late_commitment_is_rejected() {
    let (mut ledger, mut pools) = setup(1);
    let slots = ledger.params.slots_per_epoch;
    // During epoch 1, committing for epoch 2 is too late (its nonce is being formed now).
    assert!(matches!(
        pools[0].commit(&mut ledger, 2, Some(slots + 5)),
        Err(Error::LateCommitment { .. })
    ));
    // Committing for epoch 3 is on time.
    pools[0].commit(&mut ledger, 3, Some(slots + 5)).unwrap();
}

/// Found by `tests/fuzz.rs`. A header's epoch nonce is folded forward
/// epoch by epoch, so a commitment for a far epoch, which rule 7.1 used to
/// accept as "early", let one pool stall every node with one header for that
/// epoch: about 2^30 hashes and map entries before the leader proof was
/// even read. The parallel sync path folded nonces the same way with no
/// commitment at all.
#[test]
fn a_far_future_commitment_or_header_cannot_stall_a_node() {
    let (mut ledger, mut pools) = setup(1);
    let far = 1u64 << 30;
    assert!(matches!(
        pools[0].commit(&mut ledger, far, Some(5)),
        Err(Error::EarlyCommitment { target, slot: 5 }) if target == far
    ));
    let h = COMMITMENT_HORIZON_EPOCHS;
    assert!(matches!(
        pools[0].commit(&mut ledger, h + 1, Some(5)),
        Err(Error::EarlyCommitment { .. })
    ));
    pools[0].commit(&mut ledger, h, Some(5)).unwrap();

    // An honest header moved to a far slot is refused before any nonce work,
    // by `apply` and by the parallel sync path.
    let mut hd = forge_at(&mut ledger, &mut pools, 0, 0);
    hd.body.slot = far * ledger.params.slots_per_epoch;
    let start = Instant::now();
    assert!(matches!(
        ledger.clone().apply(&hd),
        Err(Error::TooFarAhead { epoch, .. }) if epoch == far
    ));
    let block = Block {
        header: hd,
        registrations: vec![],
        payload: vec![],
    };
    assert!(ledger.clone().apply_blocks(&[block], 2).is_err());
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn missing_commitment_means_no_block() {
    let (mut ledger, mut pools) = setup(1);
    let slot = ledger.params.slots_per_epoch * 2; // epoch 2, never committed
    assert!(pools[0].check_leader(&mut ledger, slot).is_none());
    assert!(pools[0].forge(&mut ledger, slot, b"").is_none());
}

#[test]
fn replayed_header_is_rejected() {
    let (mut ledger, mut pools) = setup(2);
    let hd = forge_at(&mut ledger, &mut pools, 0, 0);
    ledger.apply(&hd).unwrap();
    assert_eq!(ledger.apply(&hd), Err(Error::NotAfterTip));
}

#[test]
fn rotating_kes_key_revokes_the_old_one_after_the_activation_delay() {
    let (mut ledger, mut pools) = setup(2);
    let delay = ledger.params.opcert_activation_delay;
    let old = forge_at(&mut ledger, &mut pools, 0, 0);
    let activation = old.body.slot + delay;
    // The pool registers a rotated hot key, timed from the old header's slot.
    pools[0]
        .rotate_kes(&mut ledger, &[99; 32], 0, Some(old.body.slot))
        .unwrap();
    // Until the delay elapses the OLD certificate is still current: the old
    // header validates, and a header from the new key is stale.
    ledger.apply(&old).unwrap();
    let early = forge_at(&mut ledger, &mut pools, 0, old.body.slot + 1);
    assert!(
        early.body.slot < activation,
        "test needs a pre-activation lead"
    );
    assert_eq!(ledger.apply(&early), Err(Error::StaleOpCert));
    // From the activation slot on, the new certificate is current.
    let slot = next_lead(&mut ledger, &pools, 0, activation);
    let new = pools[0].forge(&mut ledger, slot, b"txs").unwrap();
    ledger.apply(&new).unwrap();
}

#[test]
fn pending_opcert_counter_must_also_increase() {
    let (mut ledger, pools) = setup(2);
    let id = pools[0].pool_id();
    // Queue counter 2 at slot 0 (pending until the activation delay elapses).
    let queued = pools[0].cold.issue_opcert(0x03, None, [2; 32], 2, 0);
    ledger.register_opcert(&id, queued, Some(0)).unwrap();
    // Counter 1 is below the pending counter, and counter 2 replays it:
    // both are rejected even though the active counter is still 0.
    for counter in [1u64, 2] {
        let oc = pools[0].cold.issue_opcert(0x03, None, [3; 32], counter, 0);
        assert_eq!(
            ledger.register_opcert(&id, oc, Some(0)),
            Err(Error::OpCertCounterNotIncreased)
        );
    }
    // A higher counter replaces the pending certificate that never activated.
    let newer = pools[0].cold.issue_opcert(0x03, None, [4; 32], 3, 0);
    ledger.register_opcert(&id, newer, Some(0)).unwrap();
}

/// Issue #286: promotion was lazy (only a header from the pool ran it), so
/// a certificate whose activation slot had passed was discarded outright
/// when a newer one landed before the pool forged — the old certificate
/// stayed current for another full delay, and "current at slot s" depended
/// on whether the pool happened to forge, not on the chain alone (§7a).
#[test]
fn a_due_pending_opcert_is_not_discarded_by_a_newer_registration() {
    let (mut ledger, mut pools) = setup(1);
    let delay = ledger.params.opcert_activation_delay;
    let slot = next_lead(&mut ledger, &pools, 0, delay);
    assert!(slot < 2 * delay, "test needs a lead in B's window");
    // A's header for that slot, signed before the key is replaced.
    let under_a = pools[0].forge(&mut ledger, slot, b"txs").unwrap();
    let without_b = ledger.clone();
    // B lands at slot 0, so it is current from `delay` on. The pool forges
    // no header in between, and C lands exactly at B's activation slot.
    pools[0]
        .rotate_kes(&mut ledger, &[99; 32], 0, Some(0))
        .unwrap();
    let without_c = ledger.clone();
    let id = ledger.params.scheme_id_at(slot);
    let c = pools[0].cold.issue_opcert(id, None, [9; 32], 2, 0);
    ledger
        .register_opcert(&pools[0].pool_id(), c, Some(delay))
        .unwrap();
    let under_b = pools[0].forge(&mut ledger, slot, b"txs").unwrap();
    // B took effect at `delay`, so C queues behind it instead of replacing
    // it: B's header validates until C's own delay elapses, A's is stale,
    // and preverify guesses the same certificate apply uses (a cache hit).
    let cache = ledger.preverify(&[&under_b], 2);
    assert_eq!(ledger.clone().apply_with(&under_b, &cache), Ok(true));
    ledger.clone().apply(&under_b).unwrap();
    assert_eq!(ledger.clone().apply(&under_a), Err(Error::StaleOpCert));
    // Branch-local, as the registrations are: a branch that never carried
    // B rejects its header, and one that carried B but not C accepts it.
    assert_eq!(without_b.clone().apply(&under_b), Err(Error::StaleOpCert));
    without_c.clone().apply(&under_b).unwrap();
}

#[test]
fn a_pending_opcert_replaced_before_activation_never_takes_effect() {
    // The other edge of #286, which §7a already stated: C landing one slot
    // before B's activation replaces a B that never took effect, so A stays
    // current until C's delay elapses.
    let (mut ledger, mut pools) = setup(1);
    let delay = ledger.params.opcert_activation_delay;
    let slot = next_lead(&mut ledger, &pools, 0, delay);
    assert!(slot < 2 * delay - 1, "test needs a lead before C activates");
    let under_a = pools[0].forge(&mut ledger, slot, b"txs").unwrap();
    pools[0]
        .rotate_kes(&mut ledger, &[99; 32], 0, Some(0))
        .unwrap();
    let id = ledger.params.scheme_id_at(slot);
    let c = pools[0].cold.issue_opcert(id, None, [9; 32], 2, 0);
    ledger
        .register_opcert(&pools[0].pool_id(), c, Some(delay - 1))
        .unwrap();
    let under_b = pools[0].forge(&mut ledger, slot, b"txs").unwrap();
    assert_eq!(ledger.clone().apply(&under_b), Err(Error::StaleOpCert));
    ledger.clone().apply(&under_a).unwrap();
}

#[test]
fn an_anchor_registered_against_a_due_pending_opcert_still_covers_it() {
    // Issue #286 under the anchored scheme: B's period anchor registers
    // while B is pending (§7b accepts current-or-pending keys), B comes
    // due, C lands before the pool forges — B is current, so its short
    // header checks against that anchor instead of the anchor outliving a
    // certificate that never became current.
    let (mut ledger, mut pools) = setup_with(1, KesScheme::HashAnchored);
    let delay = ledger.params.opcert_activation_delay;
    let slot = next_lead(&mut ledger, &pools, 0, delay);
    assert!(slot < 2 * delay, "test needs a lead in B's window");
    pools[0]
        .rotate_kes(&mut ledger, &[99; 32], 0, Some(0))
        .unwrap();
    let period = ledger.params.kes_period_of(slot).unwrap();
    pools[0].register_anchor(&mut ledger, period).unwrap();
    let id = ledger.params.scheme_id_at(slot);
    let c = pools[0].cold.issue_opcert(id, None, [9; 32], 2, 0);
    ledger
        .register_opcert(&pools[0].pool_id(), c, Some(delay))
        .unwrap();
    let under_b = pools[0].forge(&mut ledger, slot, b"txs").unwrap();
    assert!(matches!(under_b.kes_sig, Some(KesSig::Slot(_))));
    ledger.clone().apply(&under_b).unwrap();
}

#[test]
fn opcert_must_be_signed_by_pool_and_counter_must_increase() {
    let (mut ledger, pools) = setup(2);
    let other = Forger::new(&[200; 32], &Params::small());
    // Signed by the wrong cold key.
    let forged = other.cold.issue_opcert(0x03, None, [1; 32], 5, 0);
    assert_eq!(
        ledger.register_opcert(&pools[0].pool_id(), forged, None),
        Err(Error::BadOpCert)
    );
    // Replaying counter 0 is not an upgrade.
    let replay = pools[0].cold.issue_opcert(0x03, None, [1; 32], 0, 0);
    assert_eq!(
        ledger.register_opcert(&pools[0].pool_id(), replay, None),
        Err(Error::OpCertCounterNotIncreased)
    );
}

#[test]
fn header_fits_cardano_cap() {
    let (mut ledger, mut pools) = setup(3);
    let hd = forge_at(&mut ledger, &mut pools, 0, 0);
    assert!(hd.size() < 5_000, "header is {} bytes", hd.size());
}

#[test]
fn cold_key_is_hash_based_and_small() {
    let (_, pools) = setup(1);
    // SLH-DSA-SHA2-128s public key: 32 bytes, the same size as Ed25519's today.
    assert_eq!(pools[0].cold.vk.len(), 32);
}

#[test]
fn ml_dsa_kes_still_works() {
    let (mut ledger, mut pools) = setup_with(3, KesScheme::MlDsa44);
    let hd = forge_at(&mut ledger, &mut pools, 0, 0);
    ledger.apply(&hd).unwrap();
    let mut bad = forge_at(&mut ledger, &mut pools, 1, hd.body.slot + 1);
    bad.body.body_hash[0] ^= 1;
    assert_eq!(ledger.apply(&bad), Err(Error::BadKesSignature));
}

#[test]
fn signature_from_the_other_scheme_is_rejected() {
    let (mut ml_ledger, mut ml_pools) = setup_with(1, KesScheme::MlDsa44);
    let (mut h_ledger, mut h_pools) = setup_with(1, KesScheme::HashWots);
    let ml = forge_at(&mut ml_ledger, &mut ml_pools, 0, 0);
    let mut hd = forge_at(&mut h_ledger, &mut h_pools, 0, 0);
    hd.kes_sig = ml.kes_sig;
    // Caught by the tag/variant check, before any cryptography runs.
    assert_eq!(h_ledger.apply(&hd), Err(Error::CredentialMismatch));
}

#[test]
fn hash_kes_header_is_much_smaller() {
    let (mut l1, mut p1) = setup_with(1, KesScheme::MlDsa44);
    let (mut l2, mut p2) = setup_with(1, KesScheme::HashWots);
    let a = forge_at(&mut l1, &mut p1, 0, 0).size();
    let b = forge_at(&mut l2, &mut p2, 0, 0).size();
    assert!(b + 2_000 < a, "hash {b} B vs ML-DSA {a} B");
}

#[test]
fn stake_changes_only_count_from_a_later_snapshot() {
    let (mut ledger, pools) = setup(2);
    let id = pools[0].pool_id();
    let slots = ledger.params.slots_per_epoch;
    assert_eq!(ledger.stake_for(&id, 2), (100, 200));
    // A change during epoch 1, while epoch 2's randomness is forming, must not
    // affect epoch 2: that would let a pool grind with its stake.
    ledger.set_stake(&id, 0, slots + 50).unwrap();
    assert_eq!(ledger.stake_for(&id, 1), (100, 200));
    assert_eq!(ledger.stake_for(&id, 2), (100, 200));
    assert_eq!(ledger.stake_for(&id, 3), (0, 100));
}

#[test]
fn late_registration_waits_for_the_snapshot() {
    let (mut ledger, pools) = setup(2);
    let id = pools[0].pool_id();
    let s = ledger.params.slots_per_epoch;
    let late = Forger::new(&[77; 32], &ledger.params.clone());
    // Registered mid-epoch 1, while epoch 2's randomness is forming.
    let now = s + 50;
    let new_id = ledger
        .register_pool(late.cold.vk.clone(), 10_000, Some(now))
        .unwrap();
    // Epochs 1 and 2 are untouched: neither the new pool nor the total moves.
    assert_eq!(ledger.stake_for(&id, 1), (100, 200));
    assert_eq!(ledger.stake_for(&id, 2), (100, 200));
    assert_eq!(ledger.stake_for(&new_id, 2), (0, 200));
    // Epoch 3's snapshot is taken at the start of epoch 2, after it.
    assert_eq!(ledger.stake_for(&id, 3), (100, 10_200));
    assert_eq!(ledger.stake_for(&new_id, 3), (10_000, 10_200));
}

#[test]
fn emptied_pool_stops_leading_after_the_snapshot() {
    let (mut ledger, mut pools) = setup(2);
    let slots = ledger.params.slots_per_epoch;
    let id = pools[0].pool_id();
    for e in 2..4 {
        pools[0].commit(&mut ledger, e, Some(0)).unwrap();
    }
    ledger.set_stake(&id, 0, 10).unwrap(); // in epoch 0: counts from epoch 2
    let leads = |l: &mut Ledger, p: &Forger, from: u64, to: u64| {
        (from..to)
            .filter(|&s| p.check_leader(l, s).is_some())
            .count()
    };
    assert!(leads(&mut ledger, &pools[0], slots, 2 * slots) > 0); // epoch 1: still old stake
    assert_eq!(leads(&mut ledger, &pools[0], 2 * slots, 3 * slots), 0); // epoch 2: zero
}

#[test]
fn commitment_must_settle_before_the_nonce_forms() {
    let (mut ledger, mut pools) = setup(1);
    let s = ledger.params.slots_per_epoch;
    let w = ledger.params.stability_window;
    // Epoch 3's nonce starts forming at the first slot of epoch 2.
    let deadline = 2 * s;
    assert!(matches!(
        pools[0].commit(&mut ledger, 3, Some(deadline - w + 1)),
        Err(Error::LateCommitment { .. })
    ));
    pools[0].commit(&mut ledger, 3, Some(deadline - w)).unwrap();
}

#[test]
fn nonce_preview_matches_the_nonce_that_finalises() {
    let (mut ledger, mut pools) = setup(3);
    let spe = ledger.params.slots_per_epoch;
    for p in pools.iter_mut() {
        p.commit(&mut ledger, 2, Some(0)).unwrap();
        p.commit(&mut ledger, 3, Some(0)).unwrap();
    }
    // Forge every led slot of epoch 1, in order, on one chain.
    for slot in spe..2 * spe {
        for p in pools.iter_mut() {
            if p.check_leader(&mut ledger, slot).is_some() {
                let hd = p.forge(&mut ledger, slot, b"txs").unwrap();
                ledger.apply(&hd).unwrap();
                break;
            }
        }
    }
    // The preview on the end-of-epoch-1 tip state is the nonce epoch 2
    // actually finalises with; folding one more output in changes it.
    let (target, preview) = ledger.preview_next_nonce(None);
    assert_eq!(target, 2);
    assert_eq!(ledger.nonce_for(2), preview);
    let (_, other) = ledger.preview_next_nonce(Some(&[7u8; 32]));
    assert_ne!(other, preview);
}

#[test]
fn leader_slot_count_matches_the_leader_check() {
    let (mut ledger, pools) = setup(3);
    let spe = ledger.params.slots_per_epoch;
    let nonce = ledger.nonce_for(1);
    let counted = pools[0].count_leader_slots(&ledger, 1, &nonce).unwrap();
    let actual = (spe..2 * spe)
        .filter(|&s| pools[0].check_leader(&mut ledger, s).is_some())
        .count() as u64;
    assert_eq!(counted, actual);
    assert!(counted > 0);
}
