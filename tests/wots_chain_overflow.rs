//! Issue #487: a WOTS+ chain range that overflows `u32` has no chain output:
//! the unchecked `start + steps` panicked in debug and, in release,
//! wrapped the end below the start, so the empty range returned the
//! input unhashed. This form has no refusal channel, so it panics
//! with a named precondition in both profiles instead.
//!
//! Direct public callers only: every in-repo caller is bounded by
//! construction (digits and `W - 1`), and no wire, ledger, FFI or
//! WASM input reaches `start` or `steps`.

use tesseract::wots::{chain, Blake2b, N};

#[test]
#[should_panic(expected = "WOTS+ chain range overflows u32")]
fn chain_range_overflow_panics_in_both_profiles() {
    let _ = chain::<Blake2b>([9; N], u32::MAX, 2, &[3; N], &[1, 2, 5], 0);
}

#[test]
fn non_overflowing_chains_are_unmoved() {
    // Zero steps is not overflow, even at the top of the range.
    assert_eq!(
        chain::<Blake2b>([9; N], u32::MAX, 0, &[3; N], &[1, 2, 5], 0),
        [9; N]
    );
    assert_eq!(
        chain::<Blake2b>([9; N], 0, 0, &[3; N], &[1, 2, 5], 0),
        [9; N]
    );
    // An ordinary chain split in two reaches the same end.
    let whole = chain::<Blake2b>([9; N], 0, 15, &[3; N], &[1, 2, 5], 0);
    let mid = chain::<Blake2b>([9; N], 0, 6, &[3; N], &[1, 2, 5], 0);
    assert_eq!(chain::<Blake2b>(mid, 6, 9, &[3; N], &[1, 2, 5], 0), whole);
    assert_ne!(whole, [9; N]);
}
