//! Issue #298: leader-threshold arithmetic at extreme hand-built parameters: the
//! active-slot-coefficient guard must refuse (with its documented
//! message, in both profiles) every `f` outside (0, 1/2], and the
//! public leader check must fail closed on a `c` no valid `f` produces
//! past its fixed-point precondition.

use std::panic::{catch_unwind, AssertUnwindSafe};
use tesseract::leader::{is_leader_exact, neg_ln_one_minus};
use tesseract::ledger::Ledger;
use tesseract::params::Params;

fn refuses_coeff(num: u64, den: u64) {
    let r = catch_unwind(|| neg_ln_one_minus(num, den));
    let payload = r.expect_err(&format!("f = {num}/{den} was accepted"));
    let msg = payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_default();
    assert!(
        msg.contains("active slot coefficient must be in (0, 1/2]"),
        "f = {num}/{den} refused with the wrong panic: {msg}"
    );
}

#[test]
fn wrapped_doubling_cannot_admit_an_invalid_coefficient() {
    // 2 * 2^63 wraps to 0 in release (and overflows in debug), so the
    // old `2 * num <= den` guard admitted f just past 1/2 and f ~ 0.71.
    refuses_coeff(1 << 63, u64::MAX);
    refuses_coeff(1 << 63, 13_000_000_000_000_000_000);
    refuses_coeff(1 << 63, 0);
    refuses_coeff(u64::MAX, u64::MAX - 1);
    // Ordinary invalid shapes keep the same refusal.
    refuses_coeff(0, 20);
    refuses_coeff(1, 0);
    refuses_coeff(3, 4);
    refuses_coeff(1, 1);
}

#[test]
fn f_equal_one_is_refused_not_an_endless_series() {
    // Release, before the fix: 2 * MAX wrapped to MAX - 1 <= MAX, f was
    // exactly 1, and the power series never decayed — Ledger::new hung.
    refuses_coeff(u64::MAX, u64::MAX);
    refuses_coeff(1 << 63, 1 << 63);
}

#[test]
fn valid_boundary_coefficients_still_work() {
    for (num, den) in [
        (1, 20),
        (1, 2),
        (1, u64::MAX),
        ((1 << 63) - 1, u64::MAX), // largest numerator any valid f can carry
        ((1 << 63) - 1, u64::MAX - 1),
    ] {
        let c = neg_ln_one_minus(num, den);
        assert!(
            !c.to_string().starts_with('-') && c.to_string() != "0",
            "f = {num}/{den}"
        );
        assert!(is_leader_exact(&[0; 32], &c, 1, 1), "f = {num}/{den}");
        assert!(!is_leader_exact(&[0xFF; 32], &c, 1, 1), "f = {num}/{den}");
    }
    // The published coefficient is bit-identical: -ln(1 - 1/20) at 10^34.
    assert_eq!(
        neg_ln_one_minus(1, 20).to_string(),
        "512932943875505334261961442546864"
    );
}

#[test]
fn hand_built_params_cannot_smuggle_an_invalid_coefficient_into_a_ledger() {
    let mut p = Params::small();
    p.active_slot_coeff = (1 << 63, 13_000_000_000_000_000_000);
    let r = catch_unwind(AssertUnwindSafe(|| Ledger::new(p, [7; 32])));
    assert!(r.is_err(), "ledger accepted f ~ 0.71");
}

#[test]
fn out_of_range_c_fails_closed() {
    // `c` is neg_ln_one_minus(f) for f in (0, 1/2], so 0 < c < 10^34.
    // A direct caller past that used to hit lt_exp's debug_assert in
    // debug and, in release, a huge c made every output a leader.
    let half = neg_ln_one_minus(1, 2); // ~0.693 * 10^34
    assert!(is_leader_exact(&[0; 32], &half, 1, 1));
    assert!(!is_leader_exact(&[0; 32], &(&half - &half), 1, 1));
    assert!(!is_leader_exact(&[0; 32], &(-&half), 1, 1));
    assert!(!is_leader_exact(&[0; 32], &(&half * 2), 1, 1));
    assert!(!is_leader_exact(&[0; 32], &(&half * 1000), 1, 1));
}
