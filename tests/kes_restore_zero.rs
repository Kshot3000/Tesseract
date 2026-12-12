//! Issue #343: a hash-KES key with zero slots per period (or zero periods) cannot
//! exist: `generate` asserts it as a precondition. The restore paths
//! around it already carry a refusal channel (`Option` / `Result`), so
//! they must refuse those parameters instead of reaching that assert or
//! handing back a state no key can have. The hole was `last_signed:
//! None`: an offset check (`o >= slots_per_period`) never fires when
//! nothing was signed, so zero slots slipped past every guard.
//!
//! Hand-built parameters only: decoded genesis is `params_sane`-checked,
//! the C ABI and WASM layers bound parameters before calling in, and no
//! in-repo caller builds these values. Boundary hardening, not evidence
//! an attacker can rewrite an honest node's config.

use tesseract::anchor::resume_state;
use tesseract::checkpoint::CheckpointStore;
use tesseract::hashkes::{HashKesSecret, HashKesState};
use tesseract::kes::KesKey;

fn fresh() -> HashKesState {
    HashKesState {
        period: 0,
        last_signed: None,
    }
}

#[test]
fn restore_refuses_zero_slots_instead_of_panicking() {
    let seed = [5u8; 32];
    assert!(HashKesSecret::restore(&seed, 4, 0, &fresh()).is_none());
    assert!(HashKesSecret::restore(&seed, 0, 8, &fresh()).is_none());
    // The KesKey forwarder reaches the same guard.
    assert!(KesKey::restore_hash(&seed, 4, 0, &fresh()).is_none());
    // Ordinary parameters still restore, signed or not.
    assert!(HashKesSecret::restore(&seed, 4, 8, &fresh()).is_some());
    let signed = HashKesState {
        period: 1,
        last_signed: Some(3),
    };
    assert!(HashKesSecret::restore(&seed, 4, 8, &signed).is_some());
}

#[test]
fn checkpoint_decode_refuses_parameters_no_key_can_have() {
    let bytes = fresh().encode();
    assert!(HashKesState::decode(&bytes, 4, 0).is_none());
    assert!(HashKesState::decode(&bytes, 0, 8).is_none());
    assert_eq!(HashKesState::decode(&bytes, 4, 8), Some(fresh()));

    // The file store validates through the decoder (#337), so a store
    // built with zero slots can neither save nor load a checkpoint.
    let dir = std::env::temp_dir().join(format!("tess-kes-zero-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let zero = CheckpointStore::new(dir.join("kes.ckpt"), 4, 0);
    assert!(zero.save(&fresh()).is_err());
    let normal = CheckpointStore::new(dir.join("kes.ckpt"), 4, 8);
    normal.save(&fresh()).unwrap();
    assert!(zero.load().is_err());
    assert_eq!(normal.load().unwrap(), Some(fresh()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn resume_state_refuses_parameters_no_key_can_have() {
    assert!(resume_state(fresh(), None, 4, 0).is_err());
    assert!(resume_state(fresh(), None, 0, 8).is_err());
    assert_eq!(resume_state(fresh(), None, 4, 8), Ok(fresh()));
}
