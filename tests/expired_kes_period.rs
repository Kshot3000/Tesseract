//! Issue #317: a Merkle tree's padding is not key lifetime. Five
//! periods and eight periods both have depth 3, so checking only the
//! path depth let a key generated for eight periods satisfy a
//! verifier configured for five at period 7.

use tesseract::hashkes::{self, HashKesSecret};
use tesseract::kes::{self, KesScheme, KesSecret, KesSig};
use tesseract::params::{Era, EraSchedule, Params};
use tesseract::vote::{verify_full, verify_vote, vote_message, Committee, FullCert, Vote};

#[test]
fn full_hash_kes_refuses_a_padded_expired_period() {
    let mut key = HashKesSecret::generate(&[17; 32], 8, 8);
    let pk = key.public_key();
    assert!(key.evolve_to(7));
    let sig = key.sign(0, b"msg").unwrap();

    assert!(!hashkes::verify(&pk, 5, 8, 7, 0, b"msg", &sig));
    assert!(hashkes::verify_and_anchor(&pk, 5, 8, 7, 0, b"msg", &sig).is_none());
    // The same signature is genuine under the lifetime it was made for.
    assert!(hashkes::verify(&pk, 8, 8, 7, 0, b"msg", &sig));
}

#[test]
fn expired_vote_satisfies_no_certificate() {
    let mut key = HashKesSecret::generate(&[18; 32], 8, 8);
    let committee = Committee {
        keys: vec![key.public_key()],
        max_periods: 5,
        rounds_per_period: 8,
        scheme_id: 1,
    };
    let block = [9; 32];
    let round = 56; // period 7, offset 0
    assert!(key.evolve_to(7));
    let vote = Vote {
        seat: 0,
        sig: key.sign(0, &vote_message(1, round, &block)).unwrap(),
    };

    assert!(!verify_vote(&committee, round, &block, &vote));
    assert!(!verify_full(
        &committee,
        round,
        &block,
        1,
        &FullCert { votes: vec![vote] }
    ));
}

#[test]
fn mldsa_verify_any_refuses_a_padded_expired_period() {
    let mut params = Params::small();
    params.max_kes_periods = 5;
    params.era_schedule = EraSchedule::always(Era::PqOnly, KesScheme::MlDsa44);
    let mut key = KesSecret::generate(&[19; 32], 8);
    let pk = key.public_key();
    assert!(key.evolve_to(7));
    let sig = KesSig::MlDsa(key.sign(b"msg"));

    assert!(!kes::verify_any(&params, &pk, 7, 0, b"msg", &sig));
    params.max_kes_periods = 8;
    assert!(kes::verify_any(&params, &pk, 7, 0, b"msg", &sig));
}

#[test]
fn last_declared_period_still_verifies() {
    let mut key = HashKesSecret::generate(&[20; 32], 5, 8);
    let pk = key.public_key();
    assert!(key.evolve_to(4));
    let sig = key.sign(3, b"msg").unwrap();
    assert!(hashkes::verify(&pk, 5, 8, 4, 3, b"msg", &sig));
}
