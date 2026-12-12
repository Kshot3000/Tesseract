//! Issue #379: the ALBA lottery binomial tail at caller-sized and
//! ordinary parameters. The old tail built a factorial table of
//! `n + 1` floats (capacity-overflow panic at huge `n`, wrapped
//! length at `usize::MAX`) and `failure_bits` took `1 - exp(tail)`,
//! which is NaN whenever rounding puts the exponential above 1 —
//! already at p = 1/2, u = 1, n = 50 — so the chooser refused
//! feasible parameters. Caller parameters only: no wire or consensus
//! path chooses these values.

use tesseract::vote::{choose_params, AlbaParams};

fn params(n_p: usize, n_f: usize, u: usize, r_max: u32, threshold: u64) -> AlbaParams {
    AlbaParams {
        n_p,
        n_f,
        u,
        r_max,
        threshold,
    }
}

#[test]
fn edges_are_numbers_not_nan() {
    // Threshold 0: nobody ever wins.
    let p = params(10, 10, 1, 1, 0);
    assert_eq!(p.soundness_bits(), f64::NEG_INFINITY);
    assert_eq!(p.failure_bits(), 0.0);
    // Threshold u64::MAX reads as p = 1 in f64: everybody wins.
    let p = params(10, 10, 1, 1, u64::MAX);
    assert_eq!(p.soundness_bits(), 0.0);
    assert_eq!(p.failure_bits(), f64::NEG_INFINITY);
    // No rounds: no soundness error, certain failure, even at u = 0.
    let p = params(10, 10, 0, 0, 1 << 63);
    assert_eq!(p.soundness_bits(), f64::NEG_INFINITY);
    assert_eq!(p.failure_bits(), 0.0);
    // The old NaNs: P[Bin(n, 1/2) < 1] is exactly 2^-n.
    for n in [50usize, 100, 1000] {
        let p = params(n, n, 1, 1, 1 << 63);
        assert!((p.failure_bits() + n as f64).abs() < 1e-9, "n={n}");
        assert!(p.soundness_bits() <= 0.0 && p.soundness_bits() > -1e-12);
    }
    // u past n, and u = 0.
    assert_eq!(
        params(10, 10, 11, 1, 1 << 63).soundness_bits(),
        f64::NEG_INFINITY
    );
    assert_eq!(params(10, 10, 11, 1, 1 << 63).failure_bits(), 0.0);
    assert_eq!(
        params(10, 10, 0, 1, 1 << 63).failure_bits(),
        f64::NEG_INFINITY
    );
}

#[test]
fn huge_caller_n_returns_instead_of_panicking() {
    let n_p = usize::MAX / 4 + 1;
    let p = choose_params(n_p, 1, 16, 8, 1 << 16).expect("one adversarial vote is feasible");
    assert_eq!((p.n_p, p.u), (n_p, 1));
    assert!(p.soundness_bits() <= -16.0, "{}", p.soundness_bits());
    assert!(p.failure_bits() <= -8.0, "{}", p.failure_bits());
    // Soundness alone at dimensions the old table could not allocate.
    for n_f in [(1usize << 60) - 1, usize::MAX] {
        let p = params(1, n_f, 1, 1, 1 << 63);
        assert_eq!(p.soundness_bits(), 0.0, "n_f={n_f}");
    }
}

#[test]
fn feasible_requests_are_no_longer_refused() {
    // Both were false Nones from the NaN failure; exact arithmetic
    // shows feasible parameters exist for each.
    for (n_p, n_f, sec, rel) in [(2000, 500, 16, 100), (450, 300, 16, 60)] {
        let p = choose_params(n_p, n_f, sec, rel, 1).expect("feasible");
        assert!(p.soundness_bits() <= -f64::from(sec), "{p:?}");
        assert!(p.failure_bits() <= -f64::from(rel), "{p:?}");
    }
    // A zero-bit request needs one revealed vote, not 297.
    let p = choose_params(450, 300, 0, 0, 1).expect("trivial");
    assert_eq!(p.u, 1);
    // The audit's 15-second timeout case returns and meets its bounds.
    let p = choose_params(3000, 2000, 128, 40, 1 << 16).expect("feasible");
    assert!(p.soundness_bits() <= -128.0, "{p:?}");
    assert!(p.failure_bits() <= -40.0, "{p:?}");
}

/// The old factorial-table tail, kept here as a differential reference
/// at sizes where it was valid.
fn reference_ln_tail(n: usize, p: f64, u: usize) -> f64 {
    let mut lf = vec![0.0; n + 1];
    for i in 1..=n {
        lf[i] = lf[i - 1] + (i as f64).ln();
    }
    let (lp, lq) = (p.ln(), (-p).ln_1p());
    let terms: Vec<f64> = (u..=n)
        .map(|k| lf[n] - lf[k] - lf[n - k] + k as f64 * lp + (n - k) as f64 * lq)
        .collect();
    let m = terms.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    m + terms.iter().map(|t| (t - m).exp()).sum::<f64>().ln()
}

#[test]
fn tail_matches_reference_and_exact_values() {
    for n in [10usize, 54, 300, 450, 1000, 2000] {
        for threshold in [1u64 << 60, 1 << 62, 1 << 63, 3 << 62, 15 << 60] {
            for u in (1..=n).step_by((n / 13).max(1)) {
                let p = params(n, n, u, 1, threshold);
                let want = reference_ln_tail(n, p.p(), u) / std::f64::consts::LN_2;
                assert!(
                    (p.soundness_bits() - want).abs() < 1e-9,
                    "n={n} u={u} thr={threshold}: {} vs {want}",
                    p.soundness_bits()
                );
                assert!(!p.failure_bits().is_nan());
            }
        }
    }
    // Exact integer arithmetic: log2 P[Bin(1000, 1/2) >= 600], and
    // log2 P[Bin(100000, 1/2) >= 51000] (the old table's value was
    // already off in the tenth digit at the second).
    let p = params(1000, 1000, 600, 1, 1 << 63);
    assert!((p.soundness_bits() + 32.771191857776415).abs() < 1e-12);
    let p = params(100_000, 100_000, 51_000, 1, 1 << 63);
    assert!((p.soundness_bits() + 32.84704422718009).abs() < 1e-11);
}

#[test]
fn published_grid_is_unchanged() {
    // docs/vote-aggregation.md and bench/results/vote-cert.md rows
    // (128-bit soundness, 2^-40 failure, 2^16 cap), plus the 900/500
    // control and the adversarial fixture's 54/20. u and r exactly.
    let grid = [
        (475, 250, 128, 40, 1 << 16, 189, 65536),
        (450, 250, 128, 40, 1 << 16, 199, 65536),
        (450, 300, 128, 40, 1 << 16, 267, 65536),
        (450, 350, 128, 40, 1 << 16, 342, 32768),
        (425, 300, 128, 40, 1 << 16, 281, 65536),
        (400, 250, 128, 40, 1 << 16, 222, 65536),
        (375, 125, 128, 40, 1 << 16, 95, 32768),
        (900, 500, 128, 40, 1 << 16, 274, 65536),
        (54, 20, 16, 8, 64, 15, 32),
    ];
    for (n_p, n_f, sec, rel, cap, u, r) in grid {
        let p = choose_params(n_p, n_f, sec, rel, cap).expect("feasible");
        assert_eq!((p.u, p.r_max), (u, r), "n_p={n_p} n_f={n_f}");
        assert!(p.soundness_bits() <= -f64::from(sec), "{p:?}");
        assert!(p.failure_bits() <= -f64::from(rel), "{p:?}");
    }
}
