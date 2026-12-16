//! Issue #409: the forger must refuse a slot past the commitment
//! horizon before touching the nonce state or the forward-only KES
//! key. `apply` refuses a header more than
//! `COMMITMENT_HORIZON_EPOCHS` (4) epochs past the chain's current
//! epoch before any nonce work (`TooFarAhead`, SPEC §6a and §7
//! rule 1), and `leader_output` carries the same bound (#331), but
//! `check_leader`, `ivrf_output`, and `forge` went straight to
//! `nonce_for`, which finalises one epoch at a time and clears the
//! accumulator — and `forge` then spent the KES key (and, anchored,
//! the external reservation and checkpoint) on a header the ledger
//! refuses first. Honest-operator liveness only: it takes a local
//! iVRF key prepared for the far epoch (`prepare_commitment` has no
//! horizon input) plus a drifted slot, and no verifier accepted
//! anything new. `count_leader_slots` takes a supplied nonce and
//! mutates nothing, so it is not part of this class.

use std::fs;
use std::sync::Arc;

use tesseract::anchor::{InMemorySignerAnchor, SignerMonotonicAnchor};
use tesseract::checkpoint::CheckpointStore;
use tesseract::forge::Forger;
use tesseract::ledger::Ledger;
use tesseract::params::{Era, EraSchedule, KesScheme, Params};

const S: u64 = 16; // slots per epoch, and per KES period

fn params() -> Params {
    let mut p = Params::small();
    p.slots_per_epoch = S;
    p.slots_per_kes_period = S;
    p.max_kes_periods = 8;
    p.nonce_cutoff = 10;
    p.stability_window = 4;
    p.opcert_activation_delay = 4;
    p.active_slot_coeff = (1, 2);
    p
}

/// A ledger at nonce epoch 1 (so the horizon allows up to epoch 5)
/// and its one pool, holding iVRF keys for epochs 0, 1, 5, and 6.
/// Epoch 5's commitment is registered for real, at the first slot
/// whose epoch reaches it; epoch 6's key can only be prepared,
/// because the ledger would refuse its commitment.
fn setup(p: Params) -> (Ledger, Forger) {
    let mut ledger = Ledger::new(p.clone(), [3; 32]);
    let mut pool = Forger::new(&[7; 32], &p);
    pool.register(&mut ledger, 100).unwrap();
    // The far key first: retention is keyed to the prepared epoch.
    pool.prepare_commitment(6, S);
    pool.commit(&mut ledger, 5, Some(S)).unwrap();
    pool.commit(&mut ledger, 0, None).unwrap();
    pool.commit(&mut ledger, 1, None).unwrap();
    (ledger, pool)
}

#[test]
fn past_the_horizon_refuses_before_nonce_or_kes_work() {
    let (mut ledger, mut pool) = setup(params());
    // Land one early block first, so the accumulator the far calls
    // used to clear is not the zero one.
    let slot = (0..10)
        .find(|&s| pool.check_leader(&mut ledger, s).is_some())
        .expect("a single pool leads some early slot");
    let header = pool.forge(&mut ledger, slot, b"txs").unwrap();
    ledger.apply(&header).unwrap();
    let before = ledger.preview_next_nonce(None);
    assert_eq!(before.0, 2, "the ledger still sits at nonce epoch 1");

    // Epoch 6 is current+5. Pre-fix these calls reached `nonce_for`
    // and finalised the nonce state toward epoch 6.
    let far = 6 * S + 3;
    assert!(pool.ivrf_output(&mut ledger, far).is_none());
    assert!(pool.check_leader(&mut ledger, far).is_none());
    assert!(pool.forge(&mut ledger, far, b"txs").is_none());
    // The block wrappers go through `forge`, so they inherit it.
    assert!(pool.forge_block(&mut ledger, far, Vec::new()).is_none());
    assert_eq!(
        ledger.preview_next_nonce(None),
        before,
        "a refused far slot finalises no epoch and clears no accumulator"
    );

    // And it spent no KES position: the next slot still forges.
    assert!(pool.forge(&mut ledger, slot + 1, b"txs").is_some());
}

#[test]
fn the_horizon_boundary_still_works() {
    // Epoch 5 is current+4, inside the bound, with its commitment
    // registered: the queries answer and the forged header applies.
    let (mut ledger, mut pool) = setup(params());
    let mut probe = ledger.clone();
    let slot = (5 * S..6 * S)
        .find(|&s| pool.check_leader(&mut probe, s).is_some())
        .expect("a single pool leads some slot of epoch 5");
    assert!(pool.ivrf_output(&mut ledger.clone(), slot).is_some());
    // Keep the original current+4 parent: `forge` advances the
    // ledger it is handed, so applying there would not isolate
    // `apply`'s own boundary.
    let mut parent = ledger.clone();
    let header = pool
        .forge(&mut ledger, slot, b"txs")
        .expect("current+4 is inside the horizon");
    parent.apply(&header).unwrap();
}

#[test]
fn anchored_refusal_reserves_and_checkpoints_nothing() {
    let p = params();
    let seed = [7; 32];
    let fresh = Forger::new(&seed, &p);
    let (signer, key) = (fresh.pool_id(), fresh.kes_public_key());
    let anchor = Arc::new(InMemorySignerAnchor::new(signer, key));
    let dir = std::env::temp_dir().join(format!(
        "tesseract-forge-horizon-anchor-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    let checkpoint = dir.join("kes.ckpt");
    let store = CheckpointStore::new(
        checkpoint.clone(),
        p.max_kes_periods,
        p.slots_per_kes_period,
    );
    let mut pool = Forger::restored_with_anchor(&seed, &p, store, anchor.clone()).unwrap();
    pool.prepare_commitment(6, S);
    pool.prepare_commitment(0, S);
    let mut ledger = Ledger::new(p, [3; 32]);

    // Restore persists an initial record; the refusal must not
    // move it.
    let before = fs::read(&checkpoint).unwrap();
    assert!(pool.forge(&mut ledger, 6 * S + 3, b"txs").is_none());
    assert_eq!(anchor.high_water(&signer, &key).unwrap(), None);
    assert_eq!(fs::read(&checkpoint).unwrap(), before);

    assert!(pool.forge(&mut ledger, 3, b"txs").is_some());
    assert!(anchor.high_water(&signer, &key).unwrap().is_some());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn classical_era_is_bound_too() {
    // Apply's horizon is scheme-blind, so the producer's is too: a
    // classical header spends no KES key, but the far call still
    // finalised the nonce state for a header refused first.
    let p = params().with_eras(EraSchedule::always(Era::Classical, KesScheme::HashWots));
    let (mut ledger, mut pool) = setup(p);
    let before = ledger.preview_next_nonce(None);
    assert!(pool.forge(&mut ledger, 6 * S + 3, b"txs").is_none());
    assert_eq!(ledger.preview_next_nonce(None), before);
    let header = pool.forge(&mut ledger, 3, b"txs").unwrap();
    assert!(header.kes_sig.is_none() && header.classical_sig.is_some());
}

#[test]
fn a_huge_prepared_epoch_refuses_without_the_loop() {
    // Preparing the key is cheap — its cost is the epoch's slots,
    // not the epoch number — but pre-fix `nonce_for` looped once per
    // epoch toward it. The last slot there is refuses at once.
    let p = params();
    let mut pool = Forger::new(&[7; 32], &p);
    pool.prepare_commitment(u64::MAX / S, S);
    let mut ledger = Ledger::new(p, [3; 32]);
    let before = ledger.preview_next_nonce(None);
    assert!(pool.ivrf_output(&mut ledger, u64::MAX).is_none());
    assert!(pool.check_leader(&mut ledger, u64::MAX).is_none());
    assert!(pool.forge(&mut ledger, u64::MAX, b"txs").is_none());
    assert_eq!(ledger.preview_next_nonce(None), before);
}
