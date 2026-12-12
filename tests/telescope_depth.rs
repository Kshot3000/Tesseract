//! Issue #363: the Telescope search recursed once per chain step,
//! so call-stack depth was driven by the public `TelescopeParams::u`.
//! #357 removed the dimension-sized preallocations, but a chain that
//! actually survives many steps — one bin, so the only seat matches
//! at every step — still aborted the process on stack overflow
//! before the final filter. Observed pre-fix on 31987d3, debug and
//! release: `u = 100_000`, threshold 0, stack-overflow abort
//! (SIGABRT). Hand-built caller parameters only: the chooser emits
//! short chains, no wire path chooses these values, and this is not
//! a work bound — a surviving chain still costs its hashes.

use tesseract::vote::{choose_telescope, telescope_search, TelescopeParams};

#[test]
fn long_one_bin_chain_returns_instead_of_overflowing() {
    // Threshold 0 never passes the final filter, so the search walks
    // the whole chain and returns None after exactly `u` hashes.
    let p = TelescopeParams {
        n_p: 1,
        n_f: 0,
        u: 100_000,
        starts: 1,
        threshold: 0,
    };
    assert_eq!(telescope_search(&p, 5, &[3; 32], &[7]), (None, 100_000));
    // The success form: the same walk, a filter the chain passes.
    let p = TelescopeParams {
        threshold: u64::MAX,
        ..p
    };
    let (found, work) = telescope_search(&p, 5, &[3; 32], &[7]);
    let (start, chain) = found.expect("one-bin chain passes");
    assert_eq!(start, 0);
    assert_eq!(chain, vec![7; 100_000]);
    assert_eq!(work, 100_000);
}

#[test]
fn ordinary_search_order_chain_and_work_unchanged() {
    // Expected values observed on the pre-fix tree (31987d3): the
    // explicit stack must keep the recursive search's exact order,
    // chain and hash count, in both seat orders.
    let p = choose_telescope(54, 20, 16, 8, 64).expect("feasible");
    let seats: Vec<u32> = (0..54).collect();
    assert_eq!(
        telescope_search(&p, 2, &[9; 32], &seats),
        (
            Some((2, vec![26, 41, 8, 3, 45, 35, 6, 30, 34, 49, 41, 52, 28, 17])),
            64
        )
    );
    let reversed: Vec<u32> = (0..54).rev().collect();
    assert_eq!(
        telescope_search(&p, 2, &[9; 32], &reversed),
        (
            Some((2, vec![26, 41, 8, 41, 44, 0, 42, 16, 39, 4, 5, 37, 44, 50])),
            28
        )
    );
}

#[test]
fn backtracking_and_exhaustion_unchanged() {
    // Single start, work 14 for a 5-seat chain: branches died on
    // empty bins and the search backtracked before succeeding.
    // Reversed input order takes a different, direct chain. Both
    // observed pre-fix (31987d3).
    let p = TelescopeParams {
        n_p: 8,
        n_f: 0,
        u: 5,
        starts: 1,
        threshold: u64::MAX,
    };
    let seats: Vec<u32> = (0..8).collect();
    assert_eq!(
        telescope_search(&p, 36, &[9; 32], &seats),
        (Some((0, vec![5, 5, 0, 4, 3])), 14)
    );
    let reversed: Vec<u32> = (0..8).rev().collect();
    assert_eq!(
        telescope_search(&p, 36, &[9; 32], &reversed),
        (Some((0, vec![5, 5, 1, 1, 5])), 5)
    );
    // Exhaustion: every branch dies, None after 5 hashes.
    let p = TelescopeParams { u: 6, ..p };
    assert_eq!(telescope_search(&p, 0, &[9; 32], &seats), (None, 5));
}
