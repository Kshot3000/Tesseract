//! Issue #479: a ledger whose live total stake is zero has no shares to
//! report: every pool's relative stake is 0.0, never NaN from
//! 0.0 / 0.0. Consensus never reads this float (`is_leader_exact`
//! already fails closed at a zero total); this pins the reporting
//! helper to the same answer an unknown pool already gets.

use tesseract::block::COLD_VK_LEN;
use tesseract::ledger::Ledger;
use tesseract::params::{leader_threshold, Params};

#[test]
fn zero_total_relative_stake_is_zero_not_nan() {
    let mut l = Ledger::new(Params::small(), [7; 32]);
    // Zero stake is a registrable state, at genesis and after it.
    let a = l.register_pool(vec![1; COLD_VK_LEN], 0, None).unwrap();
    let b = l.register_pool(vec![2; COLD_VK_LEN], 0, None).unwrap();
    assert_eq!(l.stake_for(&a, 1), (0, 0));
    assert_eq!(l.relative_stake(&a), 0.0);
    assert_eq!(l.relative_stake(&b), 0.0);
    assert_eq!(l.relative_stake(&[9; 32]), 0.0, "unknown pool");
    // The float threshold built on the share is likewise a number.
    assert_eq!(leader_threshold(0.05, l.relative_stake(&a)), 0.0);
}

#[test]
fn draining_the_total_to_zero_reports_zero_and_recovers() {
    let mut l = Ledger::new(Params::small(), [7; 32]);
    let a = l.register_pool(vec![1; COLD_VK_LEN], 100, None).unwrap();
    let b = l.register_pool(vec![2; COLD_VK_LEN], 50, None).unwrap();
    assert_eq!(l.relative_stake(&a), 100.0 / 150.0);
    assert_eq!(l.relative_stake(&b), 50.0 / 150.0);

    l.set_stake(&a, 0, 10).unwrap();
    assert_eq!(l.relative_stake(&a), 0.0);
    assert_eq!(l.relative_stake(&b), 1.0);

    l.set_stake(&b, 0, 11).unwrap();
    assert_eq!(l.relative_stake(&a), 0.0, "total drained to zero");
    assert_eq!(l.relative_stake(&b), 0.0, "total drained to zero");

    // Stake returning restores ordinary shares.
    l.set_stake(&b, 25, 12).unwrap();
    assert_eq!(l.relative_stake(&a), 0.0);
    assert_eq!(l.relative_stake(&b), 1.0);
}
