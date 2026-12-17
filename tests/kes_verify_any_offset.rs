//! Issue #461: `kes::verify_any` takes the slot offset within a KES
//! period, but its ML-DSA branch used to ignore that argument
//! entirely: a genuine
//! signature verified at offsets no period contains, while the
//! hash-KES branch refused them. The ledger caller always passes
//! `slot % slots_per_kes_period`, so this pins the public verifier's
//! domain, not a ledger-reachable header.

use tesseract::hashkes::HashKesSecret;
use tesseract::kes::{self, KesScheme, KesSecret, KesSig};
use tesseract::params::{Era, EraSchedule, Params};

fn mldsa_params() -> Params {
    let mut params = Params::small();
    params.max_kes_periods = 8;
    params.slots_per_kes_period = 8;
    params.era_schedule = EraSchedule::always(Era::PqOnly, KesScheme::MlDsa44);
    params
}

#[test]
fn mldsa_verify_any_refuses_offsets_outside_the_period() {
    let mut params = mldsa_params();
    let key = KesSecret::generate(&[21; 32], 8);
    let pk = key.public_key();
    let sig = KesSig::MlDsa(key.sign(b"msg"));

    assert!(!kes::verify_any(&params, &pk, 0, 8, b"msg", &sig));
    assert!(!kes::verify_any(&params, &pk, 0, u64::MAX, b"msg", &sig));
    // A zero-length period contains no offset at all, matching the
    // hash-KES verifier rather than failing open.
    params.slots_per_kes_period = 0;
    assert!(!kes::verify_any(&params, &pk, 0, 0, b"msg", &sig));
}

#[test]
fn in_range_and_hash_offsets_are_unchanged() {
    let params = mldsa_params();
    let key = KesSecret::generate(&[22; 32], 8);
    let pk = key.public_key();
    let sig = KesSig::MlDsa(key.sign(b"msg"));
    assert!(kes::verify_any(&params, &pk, 0, 7, b"msg", &sig));

    let mut params = mldsa_params();
    params.era_schedule = EraSchedule::always(Era::PqOnly, KesScheme::HashWots);
    let mut key = HashKesSecret::generate(&[23; 32], 8, 8);
    let pk = key.public_key();
    let sig = KesSig::Hash(key.sign(3, b"msg").unwrap());
    assert!(kes::verify_any(&params, &pk, 0, 3, b"msg", &sig));
    assert!(!kes::verify_any(&params, &pk, 0, 8, b"msg", &sig));
}
