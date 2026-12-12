//! Issue #367: `telescope_success` looped `u` times, so a hand-built
//! huge `TelescopeParams::u` hung `start_success()` /
//! `failure_bits()` even after #357/#363 made the search survive
//! those dimensions. Observed pre-fix on e8cf5ce, release:
//! `u = usize::MAX` did not return inside a 5-second timeout, at
//! `n_p = 54` or `n_p = 1`, while ordinary controls returned at
//! once. Caller-chosen dimensions: this repo's controls choose
//! chains of 14–228 and no wire path chooses these values, but the
//! public fields (and an extreme chooser request) can exceed 100,000.
//! A model helper's robustness, not a security claim or a search
//! work bound.

use tesseract::vote::{choose_telescope, TelescopeParams};

fn params(n_p: usize, u: usize, threshold: u64) -> TelescopeParams {
    TelescopeParams {
        n_p,
        n_f: 0,
        u,
        starts: 1,
        threshold,
    }
}

/// The pre-fix loop, verbatim: the reference the accelerated path
/// must agree with, and the ordinary path must equal exactly.
fn direct(n: usize, u: usize, q: f64) -> f64 {
    let nf = n as f64;
    let mut y = q;
    for _ in 0..u {
        y = -(nf * (-y / nf).ln_1p()).exp_m1();
    }
    y
}

#[test]
fn huge_chain_length_returns_a_small_probability() {
    // A critical branching process dies like 1/(a*u), a = (n-1)/(2n):
    // at u = usize::MAX the probability is tiny, positive and finite,
    // not clamped to a cap and not zero.
    for n in [2, 3, 54, 450, usize::MAX] {
        let p = params(n, usize::MAX, u64::MAX);
        let y = p.start_success();
        let u = usize::MAX as f64;
        assert!(y > 1.0 / u && y < 5.0 / u, "n={n} y={y:e}");
        assert!(p.failure_bits() < 0.0 && p.failure_bits() > -1e-15);
        // Halving the chain about doubles the chance, and more chain
        // never helps.
        let half = params(n, usize::MAX / 2, u64::MAX).start_success();
        assert!(half > y && (half / y - 2.0).abs() < 0.01, "n={n}");
    }
    // The smallest positive threshold still decays, from below the
    // jump threshold's y, and stays positive.
    let tiny = params(54, usize::MAX, 1);
    assert!(tiny.start_success() > 0.0 && tiny.start_success() < tiny.q());
}

#[test]
fn accelerated_jump_matches_direct_iteration() {
    // Feasible large u, across bin counts and filters. The tolerance
    // is the direct loop's own rounding drift, not the jump's: at
    // n = 3, q = 2^-40, u = 1,000,000 a 30-digit direct check gives
    // 9.0949442604614097753e-13, the jump 9.094944260461411e-13 and
    // the f64 loop 9.094944261133731e-13.
    for &(n, u, threshold) in &[
        (2, 200_000, u64::MAX),
        (2, 1_000_000, u64::MAX / 4),
        (3, 1_000_000, 1u64 << 24),
        (10, 200_000, u64::MAX / 2),
        (54, 1_000_000, u64::MAX),
        (450, 1_000_000, 1u64 << 44),
        (100_000, 200_000, u64::MAX),
        (usize::MAX, 200_000, u64::MAX / 2),
    ] {
        let p = params(n, u, threshold);
        let want = direct(n, u, p.q());
        let got = p.start_success();
        assert!(
            (got - want).abs() / want < 1e-9,
            "n={n} u={u} got={got:e} direct={want:e}"
        );
    }
}

#[test]
fn ordinary_values_are_the_direct_loop_exactly() {
    // At most 100,000 steps is the pre-fix iteration bit for bit,
    // including n = 1 (whose f64 step is not quite the identity).
    for &(n, u, threshold) in &[
        (54, 14, u64::MAX / 4),
        (200, 40, u64::MAX / 4),
        (450, 100, u64::MAX),
        (2, 1_000, u64::MAX),
        (54, 100_000, u64::MAX / 2),
        (1, 1_000, u64::MAX / 4),
    ] {
        let p = params(n, u, threshold);
        assert_eq!(p.start_success(), direct(n, u, p.q()), "n={n} u={u}");
    }
    // Chosen parameters observed pre-fix on e8cf5ce are unchanged.
    assert_eq!(
        choose_telescope(54, 20, 16, 8, 64).expect("feasible"),
        TelescopeParams {
            n_p: 54,
            n_f: 20,
            u: 14,
            starts: 56,
            threshold: 5_484_249_825_272_419_328,
        }
    );
    assert_eq!(
        choose_telescope(450, 300, 128, 40, 1 << 16).expect("feasible"),
        TelescopeParams {
            n_p: 450,
            n_f: 300,
            u: 228,
            starts: 10_240,
            threshold: 72_057_594_037_927_936,
        }
    );
}

#[test]
fn edges_keep_their_semantics() {
    assert_eq!(params(54, 0, u64::MAX / 4).start_success(), 0.25);
    assert_eq!(params(0, 0, u64::MAX / 4).start_success(), 0.25);
    // No bins: a positive chain never succeeds. This pinned the
    // loop's NaN until issue #381 gave the degenerate model
    // helpers the formula's meaning.
    assert_eq!(params(0, usize::MAX, u64::MAX / 4).start_success(), 0.0);
    assert_eq!(params(54, usize::MAX, 0).start_success(), 0.0);
    // One bin: the chain never dies, so a huge chain keeps q
    // mathematically exactly, not the direct loop's one-ulp f64 drift.
    assert_eq!(params(1, usize::MAX, u64::MAX / 4).start_success(), 0.25);
    assert_eq!(params(1, usize::MAX, u64::MAX).start_success(), 1.0);
}
