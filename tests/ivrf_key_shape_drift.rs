//! Issue #399: a forger must refuse an iVRF key whose shape drifted
//! from the ledger's epoch before touching the nonce state or the
//! forward-only KES key. `prepare_commitment` stores the key with
//! whatever `slots_per_epoch` the caller handed it, and the four
//! `Option` consumers used to evaluate it unchecked: past the key
//! they panicked in `MerkleTree::prove`, and in range at the wrong
//! depth `forge` returned a header every verifier refuses on path
//! length, spending the one-time KES leaf (and, anchored, the
//! external reservation) doing it. Honest-operator liveness only:
//! no verifier accepted anything new.

use std::fs;
use std::sync::Arc;

use tesseract::anchor::{InMemorySignerAnchor, SignerMonotonicAnchor};
use tesseract::checkpoint::CheckpointStore;
use tesseract::forge::Forger;
use tesseract::ivrf;
use tesseract::ledger::Ledger;
use tesseract::params::Params;

fn params(slots_per_epoch: u64) -> Params {
    let mut p = Params::small();
    p.slots_per_epoch = slots_per_epoch;
    p.slots_per_kes_period = 8;
    p.max_kes_periods = 8;
    p
}

fn make_pool(seed: u8, p: &Params, key_leaves: u64) -> Forger {
    let mut pool = Forger::new(&[seed; 32], p);
    pool.prepare_commitment(0, key_leaves);
    pool
}

#[test]
fn past_the_key_refuses_instead_of_panicking() {
    // An 8-leaf key under a 2,400-slot epoch: pre-fix slot 100
    // panicked at `src/merkle.rs:70`, and the count panicked
    // part-way through the epoch.
    let p = params(2_400);
    let pool = make_pool(11, &p, 8);
    let mut ledger = Ledger::new(p, [3; 32]);
    assert!(pool.check_leader(&mut ledger, 100).is_none());
    assert!(pool.ivrf_output(&mut ledger, 100).is_none());
    assert!(pool.count_leader_slots(&ledger, 0, &[3; 32]).is_none());

    // Same depth, fewer leaves than the epoch (9 leaves, 10 slots,
    // both depth 4): the last slot has no leaf, and the count
    // refuses whole rather than counting part of an epoch.
    let p = params(10);
    let pool = make_pool(12, &p, 9);
    let mut ledger = Ledger::new(p, [3; 32]);
    assert!(pool.ivrf_output(&mut ledger, 9).is_none());
    assert!(pool.count_leader_slots(&ledger, 0, &[3; 32]).is_none());
}

#[test]
fn wrong_depth_in_range_refuses_and_keeps_the_kes_key() {
    // In range but depth 3 under a depth-12 ledger: pre-fix `forge`
    // returned that header and spent the one-time KES leaf, so a
    // second forge at the same slot returned `None`.
    let p = params(2_400);
    let mut pool = make_pool(21, &p, 8);
    let mut ledger = Ledger::new(p.clone(), [3; 32]);
    assert!(pool.ivrf_output(&mut ledger, 3).is_none());
    assert!(pool.check_leader(&mut ledger, 3).is_none());
    assert!(pool.forge(&mut ledger, 3, b"txs").is_none());

    // The refusal spent nothing: with a key of the ledger's own
    // shape the same slot still forges, at the depth the verifier
    // demands.
    let commitment = pool.prepare_commitment(0, p.slots_per_epoch);
    let header = pool
        .forge(&mut ledger, 3, b"txs")
        .expect("the refused slot must not have spent the key");
    assert_eq!(
        header.body.leader_proof.path.len(),
        ivrf::depth_for(p.slots_per_epoch)
    );
    assert!(ivrf::verify(
        &commitment,
        ivrf::depth_for(p.slots_per_epoch),
        3,
        &[3; 32],
        &header.body.leader_proof,
    )
    .is_some());

    // Deeper than the ledger is drift too: a 16-leaf key under an
    // 8-slot epoch signs paths a level too long, and the count
    // refuses instead of counting under the wrong tree.
    let p = params(8);
    let mut pool = make_pool(22, &p, 16);
    let mut ledger = Ledger::new(p, [3; 32]);
    assert!(pool.ivrf_output(&mut ledger, 3).is_none());
    assert!(pool.count_leader_slots(&ledger, 0, &[3; 32]).is_none());
    assert!(pool.forge(&mut ledger, 3, b"txs").is_none());
}

#[test]
fn anchored_refusal_reserves_nothing() {
    // The anchored copy of the burn: pre-fix the external anchor
    // reserved the position for a header that cannot stand.
    let p = params(2_400);
    let seed = [31; 32];
    let fresh = Forger::new(&seed, &p);
    let (signer, key) = (fresh.pool_id(), fresh.kes_public_key());
    let anchor = Arc::new(InMemorySignerAnchor::new(signer, key));
    let dir = std::env::temp_dir().join(format!(
        "tesseract-ivrf-drift-anchor-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    let store = CheckpointStore::new(
        dir.join("kes.ckpt"),
        p.max_kes_periods,
        p.slots_per_kes_period,
    );
    let mut pool = Forger::restored_with_anchor(&seed, &p, store, anchor.clone()).unwrap();
    pool.prepare_commitment(0, 8);
    let mut ledger = Ledger::new(p.clone(), [3; 32]);
    assert!(pool.forge(&mut ledger, 3, b"txs").is_none());
    assert_eq!(anchor.high_water(&signer, &key).unwrap(), None);

    pool.prepare_commitment(0, p.slots_per_epoch);
    assert!(pool.forge(&mut ledger, 3, b"txs").is_some());
    assert!(anchor.high_water(&signer, &key).unwrap().is_some());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn matching_and_same_depth_keys_still_work() {
    // The ledger's own shape, every consumer.
    let p = params(2_400);
    let mut pool = make_pool(41, &p, p.slots_per_epoch);
    let mut ledger = Ledger::new(p, [3; 32]);
    assert!(pool.ivrf_output(&mut ledger, 100).is_some());
    assert!(pool.count_leader_slots(&ledger, 0, &[3; 32]).is_some());
    assert!(pool.forge(&mut ledger, 3, b"txs").is_some());

    // Depth, not exact length (issue #349): a 16-leaf key under a
    // 10-slot epoch shares depth 4 and is what the verifier
    // intentionally accepts, so exact-length refusal would break
    // a working flow.
    let p = params(10);
    let mut pool = Forger::new(&[42; 32], &p);
    let commitment = pool.prepare_commitment(0, 16);
    let mut ledger = Ledger::new(p.clone(), [3; 32]);
    assert!(pool.ivrf_output(&mut ledger, 9).is_some());
    assert!(pool.count_leader_slots(&ledger, 0, &[3; 32]).is_some());
    let header = pool.forge(&mut ledger, 3, b"txs").unwrap();
    assert!(ivrf::verify(
        &commitment,
        ivrf::depth_for(p.slots_per_epoch),
        3,
        &[3; 32],
        &header.body.leader_proof,
    )
    .is_some());
}
