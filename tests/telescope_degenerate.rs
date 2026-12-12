//! Issue #381: the public `TelescopeParams` model helpers returned
//! NaN for hand-built degenerate parameters, the class issue #379
//! closed for `AlbaParams`. Observed pre-fix on 25c5819: `starts =
//! 0` with a certain start gave `failure_bits = NaN` (`0 *
//! ln_1p(-1)`), `u = 0` with `n_f = 0` or `n_p = 0` and a zero
//! factor against an infinite ratio gave `soundness_bits = NaN`,
//! `n_p = 0, u > 0` gave `start_success = NaN` — 605 of the 2,880
//! grid combinations below produced NaN from at least one helper.
//! Caller-parameter hardening only: search, verify and the wire
//! decoder already refuse `u = 0` / `n_p = 0` (issue #304) and the
//! chooser never emits degenerate values, so no wire or consensus
//! path and no published number is involved. The semantics are the
//! formula's, as in #379, not the verifier's refusal.

use tesseract::vote::{choose_telescope, AlbaParams, TelescopeParams};

fn p(n_p: usize, n_f: usize, u: usize, starts: u32, threshold: u64) -> TelescopeParams {
    TelescopeParams {
        n_p,
        n_f,
        u,
        starts,
        threshold,
    }
}

#[test]
fn named_degenerate_cases_keep_the_formulas_meaning() {
    // No starts: no soundness error, failure certain — even when a
    // start would have succeeded for sure, and even against the
    // vacuous no-bins ratio.
    for x in [
        p(54, 20, 0, 0, u64::MAX),
        p(1, 1, 5, 0, u64::MAX),
        p(0, 20, 5, 0, u64::MAX / 4),
    ] {
        assert_eq!(x.soundness_bits(), f64::NEG_INFINITY, "{x:?}");
        assert_eq!(x.failure_bits(), 0.0, "{x:?}");
    }
    assert_eq!(p(54, 20, 0, 0, u64::MAX).start_success(), 1.0);

    // A filter that never passes: -inf soundness, no success,
    // certain failure, again even with no bins.
    for x in [p(54, 20, 5, 8, 0), p(0, 20, 5, 8, 0), p(0, 0, 0, 8, 0)] {
        assert_eq!(x.soundness_bits(), f64::NEG_INFINITY, "{x:?}");
        assert_eq!(x.start_success(), 0.0, "{x:?}");
        assert_eq!(x.failure_bits(), 0.0, "{x:?}");
    }

    // u = 0 drops the ratio term ((n_f / n_p)^0 = 1), whatever the
    // ratio would have been: log2(8) + log2(1/4) = 1, success q.
    for (n_p, n_f) in [(54, 20), (54, 0), (0, 20), (0, 0), (1, usize::MAX)] {
        let x = p(n_p, n_f, 0, 8, u64::MAX / 4);
        assert_eq!(x.soundness_bits(), 1.0, "{x:?}");
        assert_eq!(x.start_success(), 0.25, "{x:?}");
    }

    // A positive chain with no adversarial seats has no sequence,
    // bins or not.
    assert_eq!(
        p(54, 0, 5, 8, u64::MAX / 4).soundness_bits(),
        f64::NEG_INFINITY
    );
    assert_eq!(
        p(0, 0, 5, 8, u64::MAX / 4).soundness_bits(),
        f64::NEG_INFINITY
    );

    // No bins against positive seats, chain, starts and filter:
    // the union bound is vacuous (+inf, not a number), and a
    // positive-length chain over no honest seats never succeeds,
    // so failure is certain.
    for u in [1, 5, usize::MAX] {
        let x = p(0, 20, u, 8, u64::MAX / 4);
        assert_eq!(x.soundness_bits(), f64::INFINITY, "{x:?}");
        assert_eq!(x.start_success(), 0.0, "{x:?}");
        assert_eq!(x.failure_bits(), 0.0, "{x:?}");
    }
}

#[test]
fn no_public_combination_gives_nan() {
    // Every axis across 0 / 1 / ordinary / max-ish, including the
    // Fatou-jump chain lengths. 605 of these 2,880 gave NaN pre-fix.
    let mut total = 0;
    for n_p in [0, 1, 2, 54, 450, usize::MAX] {
        for n_f in [0, 1, 20, 300, usize::MAX] {
            for u in [0, 1, 14, 228, 100_001, usize::MAX] {
                for starts in [0, 1, 10_240, u32::MAX] {
                    for threshold in [0, 1, u64::MAX / 4, u64::MAX] {
                        let x = p(n_p, n_f, u, starts, threshold);
                        total += 1;
                        assert!(!x.soundness_bits().is_nan(), "{x:?}");
                        let y = x.start_success();
                        assert!((0.0..=1.0).contains(&y), "{x:?} success {y}");
                        let f = x.failure_bits();
                        assert!(!f.is_nan() && f <= 0.0, "{x:?} failure {f}");
                    }
                }
            }
        }
    }
    assert_eq!(total, 2_880);
}

#[test]
fn alba_helpers_stay_nan_free_on_the_same_class_grid() {
    // The other public vote-certificate model helpers, cleared by
    // #379 and re-checked here so the class has one grid. The axes
    // avoid a u near the mode of a huge n, which #379 records as
    // work, not NaN; Peras and netsim reuse these two parameter
    // types, and there is no FFI/WASM copy of either helper.
    for n_p in [0, 1, 10, 450, usize::MAX] {
        for n_f in [0, 1, 10, 300, usize::MAX] {
            for u in [0, 1, 10, usize::MAX] {
                for r_max in [0, 1, u32::MAX] {
                    for threshold in [0, 1, u64::MAX / 2, u64::MAX] {
                        let x = AlbaParams {
                            n_p,
                            n_f,
                            u,
                            r_max,
                            threshold,
                        };
                        assert!(!x.soundness_bits().is_nan(), "{x:?}");
                        assert!(!x.failure_bits().is_nan(), "{x:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn ordinary_and_chosen_values_are_unchanged() {
    // The (450, 300) control observed pre-fix on 25c5819, bit for
    // bit: the guards only fire on zero fields the chooser never
    // emits (n_p >= 2, u >= 1, starts >= 1, threshold > 0).
    let x = p(450, 300, 228, 10_240, 72_057_594_037_927_936);
    assert_eq!(x.soundness_bits(), -128.04952206953627);
    assert_eq!(x.start_success(), 0.002704105031045016);
    assert_eq!(x.failure_bits(), -40.00238665963946);
    assert_eq!(choose_telescope(450, 300, 128, 40, 1 << 16), Some(x));
}
