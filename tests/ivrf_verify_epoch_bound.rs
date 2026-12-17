//! Issue #465: `ivrf::verify` takes the declared epoch, not a bare
//! Merkle depth. Depth alone cannot tell a 10-slot epoch from a
//! 16-slot one, so a same-depth 16-leaf key's genuine proofs used
//! to verify at indices 10..=15 under `depth_for(10)`, and a 1-leaf
//! key verified index 0 under `depth_for(0)`. Public-API hardening
//! only: the ledger derives `slot % slots_per_epoch` and the FFI
//! and WASM entry points already refuse `index >= slots`, so no
//! header ever reached this. The verifier-side twin of #453.

use tesseract::ivrf::{self, IvrfKey};

#[test]
fn proofs_past_the_epoch_are_refused() {
    let nonce = [9u8; 32];
    // The shape the verifier intentionally accepts (#349/#399): a
    // 16-leaf key under a 10-slot epoch, both depth 4.
    let k = IvrfKey::generate(&[7; 32], 0, 16);
    assert_eq!(ivrf::depth_for(10), ivrf::depth_for(16));

    // Every real slot still verifies, byte-identical to `eval`.
    for i in 0..10u64 {
        let (out, proof) = k.eval(i, &nonce);
        assert_eq!(
            ivrf::verify(&k.commitment(), 10, i, &nonce, &proof),
            Some(out),
            "index {i}"
        );
    }
    // Genuine proofs, but not slots of a 10-slot epoch.
    for i in 10..=15u64 {
        let (_, proof) = k.eval(i, &nonce);
        assert_eq!(
            ivrf::verify(&k.commitment(), 10, i, &nonce, &proof),
            None,
            "index {i}"
        );
    }
    // The same proof under the epoch it actually belongs to.
    let (out, proof) = k.eval(15, &nonce);
    assert_eq!(
        ivrf::verify(&k.commitment(), 16, 15, &nonce, &proof),
        Some(out)
    );
}

#[test]
fn zero_slot_epoch_and_bad_proofs_are_refused() {
    let nonce = [9u8; 32];
    let k1 = IvrfKey::generate(&[7; 32], 0, 1);
    let (_, proof) = k1.eval(0, &nonce);
    assert_eq!(ivrf::verify(&k1.commitment(), 0, 0, &nonce, &proof), None);
    // One declared slot still works.
    assert!(ivrf::verify(&k1.commitment(), 1, 0, &nonce, &proof).is_some());

    let k = IvrfKey::generate(&[7; 32], 0, 16);
    let (_, mut short) = k.eval(3, &nonce);
    short.path.pop();
    assert_eq!(ivrf::verify(&k.commitment(), 10, 3, &nonce, &short), None);
    let (_, mut forged) = k.eval(3, &nonce);
    forged.value[0] ^= 1;
    assert_eq!(ivrf::verify(&k.commitment(), 10, 3, &nonce, &forged), None);
}
