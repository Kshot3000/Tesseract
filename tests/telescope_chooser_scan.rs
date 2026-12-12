//! Issue #375: `choose_telescope` scanned chain lengths that could
//! never be chosen. It `continue`d over the soundness-skipped
//! prefix one `u` at a time (the whole saturated bound when
//! `n_f / n_p` rounds to 1 in `f64`), and after even `q = 1`
//! needed more starts than the cap it still tried every larger
//! `u`. Observed pre-fix on ae523a3, release, 15-second timeouts:
//! `(1_000_000, 600_000, 128, 40, 1)`, `(10_000, 9_900, 128, 40,
//! 1 << 16)` and `(usize::MAX / 2, usize::MAX / 2 - 1, 128, 40,
//! 1 << 16)` all timed out, while a zero cap at `rel_bits = 0`
//! returned a one-start `Some`. Caller-chosen parameters only: no
//! wire path chooses these values, and no published number moves.
//! The prune is not a work bound — a request that stays feasible
//! at the cap for very many chain lengths still scans them. The
//! in-crate differential test `pruned_chooser_matches_the_old_scan`
//! checks the pruned scan against the old one over a grid.

use tesseract::vote::{choose_telescope, TelescopeParams};

#[test]
fn infeasible_and_skipped_scans_return_none() {
    // One start cannot meet 40-bit reliability at the first
    // non-skipped chain length (u = 87), and longer chains succeed
    // no oftener.
    assert_eq!(choose_telescope(1_000_000, 600_000, 128, 40, 1), None);
    // A narrow ratio: the skipped prefix ends at u = 4,414 and the
    // cap is out of reach shortly after, not 80,000 chain lengths
    // later.
    assert_eq!(choose_telescope(10_000, 9_900, 128, 40, 1 << 16), None);
    // n_f / n_p is 1 in f64, so past 64 security bits every u is
    // skipped; the whole saturated bound is not walked.
    assert_eq!(
        choose_telescope(usize::MAX / 2, usize::MAX / 2 - 1, 128, 40, 1 << 16),
        None
    );
    // An estimate far past the bound settles on the skipped bound.
    assert_eq!(choose_telescope(100, 99, 128, 40, 1 << 16), None);
    // A zero cap admits no starts, even when rel_bits = 0 needs
    // none (pre-fix: Some with starts = 1).
    assert_eq!(choose_telescope(450, 300, 128, 0, 0), None);
    assert_eq!(choose_telescope(54, 20, 16, 8, 0), None);
}

#[test]
fn ordinary_and_boundary_parameters_are_unchanged() {
    // Pinned pre-fix on ae523a3. The 450 case crosses the skip
    // jump (first non-skipped u = 110, chosen 228); 64 security
    // bits skips nothing; 16 bits is the repo's small control.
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
        choose_telescope(30, 13, 64, 20, 1 << 16).expect("feasible"),
        TelescopeParams {
            n_p: 30,
            n_f: 13,
            u: 57,
            starts: 821,
            threshold: 576_460_752_303_423_488,
        }
    );
    // The #306 huge short chain stays Some, exactly as pre-fix:
    // refusing n_p past 65,536 is a separate decision, not this
    // prune.
    let n_p = usize::MAX / 4 + 1;
    assert_eq!(
        choose_telescope(n_p, 1, 16, 8, 1 << 16).expect("short chain is feasible"),
        TelescopeParams {
            n_p,
            n_f: 1,
            u: 1,
            starts: 6,
            threshold: u64::MAX,
        }
    );
}

#[test]
fn success_at_q_one_is_non_increasing_in_chain_length() {
    // The infeasible-at-cap exit rests on this, so pin the f64
    // values themselves, not just the mathematics: threshold
    // u64::MAX is q = 1, and the chain lengths cross the direct /
    // Fatou boundary at 100,000, the f64 plateaus past 2^53, and
    // the saturated end. n_p >= 2 is the chooser's own domain
    // (0 < n_f < n_p); n = 1 never reaches it.
    for n_p in [2, 3, 54, 450, 1_000_000, usize::MAX] {
        let mut prev = f64::INFINITY;
        for u in [
            1,
            2,
            87,
            4_414,
            99_999,
            100_000,
            100_001,
            100_002,
            200_000,
            1_000_000,
            1usize << 40,
            1usize << 53,
            (1usize << 53) + 1,
            (1usize << 53) + 2,
            1usize << 60,
            usize::MAX - 1,
            usize::MAX,
        ] {
            let y = TelescopeParams {
                n_p,
                n_f: 0,
                u,
                starts: 1,
                threshold: u64::MAX,
            }
            .start_success();
            assert!(
                y > 0.0 && y <= prev,
                "n_p={n_p} u={u} y={y:e} prev={prev:e}"
            );
            prev = y;
        }
    }
}
