//! Issue #453: the checked iVRF evaluation must refuse slot indices
//! outside the epoch it is handed, not only indices past the key's
//! leaves. A
//! same-depth larger key is intentionally accepted (issue #399): a
//! 16-leaf key under a 10-slot epoch shares depth 4, so leaves
//! 10..=15 exist even though the epoch has no such slots. The FFI
//! already refuses `index >= slots` on both evaluation and
//! verification; the public checked API must carry the same bound.
//! API hardening only: in-repository forger consumers derive the
//! index from an actual slot or iterate below `slots_per_epoch`, so
//! no ledger path reached the bad indices.

use tesseract::ivrf::IvrfKey;

#[test]
fn checked_eval_refuses_indices_outside_the_epoch() {
    let key = IvrfKey::generate(&[7; 32], 3, 16);
    let nonce = [1; 32];

    // Same-depth larger keys remain supported for real slots, and
    // the checked output is the unchecked one byte for byte.
    for index in 0..10 {
        assert!(key.can_eval(10, index), "slot {index} must evaluate");
        assert_eq!(
            key.eval_checked(10, index, &nonce),
            Some(key.eval(index, &nonce)),
            "slot {index}"
        );
    }

    // Leaves 10..=15 exist, but a 10-slot epoch has no such slots.
    for index in 10..16 {
        assert!(!key.can_eval(10, index), "index {index} is no slot");
        assert_eq!(key.eval_checked(10, index, &nonce), None, "index {index}");
    }
}

#[test]
fn checked_eval_refuses_a_zero_slot_epoch() {
    // A one-leaf key shares depth 0 with a zero-slot epoch and has a
    // leaf at 0, so depth plus leaf alone made index 0 evaluable.
    // `covers_epoch` already refuses zero; the checked evaluation
    // must too.
    let key = IvrfKey::generate(&[8; 32], 3, 1);
    let nonce = [1; 32];

    assert!(key.can_eval(1, 0));
    assert!(key.eval_checked(1, 0, &nonce).is_some());
    assert!(!key.can_eval(0, 0));
    assert_eq!(key.eval_checked(0, 0, &nonce), None);
}
