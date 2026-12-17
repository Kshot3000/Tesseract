//! `IvrfKey::generate` is the one key generator in the set with no
//! precondition of its own: at `slots == 0` it built an empty leaf
//! vector and panicked three calls deep inside `MerkleTree::new`
//! ("Merkle tree needs at least one leaf"), a message that names
//! neither the function nor the offending parameter. Its siblings
//! state the precondition at the point of failure
//! (`HashKesSecret::generate`, `KesSecret::generate`), and the FFI
//! crate had to grow its own compensating guard (`ivrf_slots_ok`)
//! because the core function had none. A zero-slot epoch has no slot
//! a leader proof can be for (`genesis::params_sane` requires
//! `slots_per_epoch > 0`); generation must refuse it by name, at its
//! own boundary. Key generation only: no key, commitment, or proof
//! bytes change for any positive slot count.

use std::panic::{catch_unwind, AssertUnwindSafe};

use tesseract::ivrf::IvrfKey;

fn panic_message(slots: u64) -> String {
    let r = catch_unwind(AssertUnwindSafe(|| {
        let _ = IvrfKey::generate(&[7u8; 32], 0, slots);
    }));
    let payload = r.expect_err("generate must refuse a zero-slot epoch");
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        String::new()
    }
}

#[test]
fn generate_zero_slots_panics_naming_slots() {
    let msg = panic_message(0);
    assert!(
        msg.contains("slots"),
        "panic must name the slots parameter, got: {msg}"
    );
}

#[test]
fn generate_one_slot_still_works() {
    let k = IvrfKey::generate(&[7u8; 32], 0, 1);
    assert_eq!(k.epoch(), 0);
    let _ = k.commitment();
}
