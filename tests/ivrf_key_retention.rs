//! Issue #339: a commitment at the furthest epoch rule 7.1 accepts must
//! not prune the iVRF key for the epoch the pool is still in.

use tesseract::forge::Forger;
use tesseract::ledger::{Ledger, COMMITMENT_HORIZON_EPOCHS};
use tesseract::params::Params;

fn setup() -> (Ledger, Forger) {
    let params = Params::small();
    let mut ledger = Ledger::new(params.clone(), [42; 32]);
    let mut pool = Forger::new(&[1; 32], &params);
    pool.register(&mut ledger, 100).unwrap();
    pool.commit(&mut ledger, 0, None).unwrap();
    pool.commit(&mut ledger, 1, None).unwrap();
    (ledger, pool)
}

#[test]
fn max_horizon_commit_keeps_current_and_previous_epoch_keys() {
    let (mut ledger, mut pool) = setup();
    let slots = ledger.params.slots_per_epoch;
    // In epoch 1, epoch 1 + horizon is the furthest target the ledger
    // accepts. It used to drop both epoch 1's key and epoch 0's.
    pool.commit(&mut ledger, 1 + COMMITMENT_HORIZON_EPOCHS, Some(slots + 5))
        .unwrap();
    assert!(pool.ivrf_output(&mut ledger, 5).is_some(), "previous epoch");
    assert!(
        pool.ivrf_output(&mut ledger, slots + 5).is_some(),
        "current epoch"
    );

    // Retention is still bounded: one horizon step later, epoch 0 goes
    // and epoch 1 becomes the preserved previous epoch.
    pool.commit(
        &mut ledger,
        2 + COMMITMENT_HORIZON_EPOCHS,
        Some(2 * slots + 5),
    )
    .unwrap();
    assert!(pool.ivrf_output(&mut ledger, 5).is_none());
    assert!(pool.ivrf_output(&mut ledger, slots + 5).is_some());
}

#[test]
fn max_horizon_prepared_commitment_keeps_current_and_previous_epoch_keys() {
    let (mut ledger, mut pool) = setup();
    let slots = ledger.params.slots_per_epoch;
    // The block-carried path: the same furthest registerable target from
    // epoch 1, prepared without a ledger.
    pool.prepare_commitment(1 + COMMITMENT_HORIZON_EPOCHS, slots);
    assert!(pool.ivrf_output(&mut ledger, 5).is_some(), "previous epoch");
    assert!(
        pool.ivrf_output(&mut ledger, slots + 5).is_some(),
        "current epoch"
    );
}
