//! Issue #306: certificate chooser loop bounds at extreme public
//! inputs. The ALBA retry doubling saturated at `u32::MAX` inside
//! `while r <= r_cap`, so an infeasible request at that cap never
//! returned; the Telescope chain-length bound `8 * n_p` panicked in
//! debug (and wrapped in release) for a large `n_p`, even when a
//! short chain was feasible. Hand-built caller parameters only: no
//! wire path chooses these values.

use tesseract::vote::{choose_params, choose_telescope};

#[test]
fn infeasible_alba_at_max_retry_cap_returns_none() {
    // One adversarial vote cannot meet 128-bit soundness with a
    // revealed vote at any retry count, so every retry trial fails
    // and the loop must end at the cap rather than saturate there.
    assert_eq!(choose_params(2, 1, 128, 40, u32::MAX), None);
}

#[test]
fn telescope_short_chain_survives_a_huge_honest_set() {
    // 8 * n_p does not fit usize, but a short chain already meets
    // these modest targets against a single adversarial seat.
    let n_p = usize::MAX / 4 + 1;
    let p = choose_telescope(n_p, 1, 16, 8, 1 << 16).expect("short chain is feasible");
    assert_eq!(p.n_p, n_p);
    assert!(p.u >= 1);
    assert!(p.soundness_bits() <= -16.0, "{}", p.soundness_bits());
    assert!(p.failure_bits() <= -8.0, "{}", p.failure_bits());
}

#[test]
fn ordinary_choosers_still_choose() {
    let a = choose_params(54, 20, 16, 8, 64).expect("feasible");
    assert!(a.r_max <= 64);
    assert!(a.soundness_bits() <= -16.0);
    assert!(a.failure_bits() <= -8.0);
    let t = choose_telescope(54, 20, 16, 8, 64).expect("feasible");
    assert!(t.starts <= 64);
    assert!(t.soundness_bits() <= -16.0);
    assert!(t.failure_bits() <= -8.0);
    // Caps that are not powers of two terminate as before.
    let _ = choose_params(2, 1, 128, 40, 3);
}
