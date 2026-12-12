//! Issue #357: `telescope_search` preallocated from the public
//! `TelescopeParams` dimensions — a dense `vec![Vec::new(); p.n_p]`
//! and `Vec::with_capacity(p.u)` — so a hand-built huge `n_p` or `u`
//! panicked on capacity overflow (or attempted an enormous
//! allocation) before any work, even with a handful of seats. #306
//! made the chooser survive a huge `n_p`; the search did not.
//! Hand-built caller parameters only: no wire path chooses these
//! values, and this is not a work bound — a chain that actually
//! survives many steps still costs that work.

use tesseract::vote::{choose_telescope, telescope_search, TelescopeParams};

#[test]
fn huge_bin_count_with_few_seats_returns_none() {
    // `usize::MAX` bins cannot be allocated densely; sparsely there
    // are only the three occupied bins, and no start's target is one
    // of them, so no chain hash is ever computed.
    let p = TelescopeParams {
        n_p: usize::MAX,
        n_f: 1,
        u: 4,
        starts: 4,
        threshold: u64::MAX,
    };
    assert_eq!(telescope_search(&p, 1, &[7; 32], &[0, 1, 2]), (None, 0));
}

#[test]
fn huge_chain_length_with_no_matching_seat_returns_none() {
    // At ordinary `u` this round's first target bin is already empty
    // (work 0), so a huge `u` must return at once instead of
    // preallocating the path.
    let p = TelescopeParams {
        n_p: 200,
        n_f: 100,
        u: usize::MAX,
        starts: 1,
        threshold: u64::MAX,
    };
    assert_eq!(telescope_search(&p, 0, &[0; 32], &[0]), (None, 0));
}

#[test]
fn ordinary_search_order_results_and_work_unchanged() {
    // Expected values observed on the pre-fix tree (6653300): sparse
    // bins must keep the exact chain and hash count, in both seat
    // orders — the reversed input finds a different chain with less
    // work, so seat order within a bin is input order, not sorted.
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
    // One bin, every seat in it: the depth-first search takes the
    // first seat in input order at every step.
    let one = TelescopeParams {
        n_p: 1,
        n_f: 0,
        u: 3,
        starts: 1,
        threshold: u64::MAX,
    };
    assert_eq!(
        telescope_search(&one, 5, &[3; 32], &[7, 3, 9]),
        (Some((0, vec![7, 7, 7])), 3)
    );
}
