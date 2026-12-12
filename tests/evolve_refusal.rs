//! Issue #329: a refused evolution must leave the key as it was.
//! `evolve_to` used to evolve first and discover exhaustion afterwards,
//! so asking for a period the key does not have returned false only
//! after irreversibly erasing every period up to the last — while a
//! backwards refusal touched nothing. The FFI already documented the
//! non-destructive contract; the Rust keys now keep it themselves, so
//! unguarded callers (the forger passes a slot-derived period with no
//! lifetime check) cannot burn a pool's current period by asking about
//! a slot past the key's lifetime.

use tesseract::hashkes::{self, HashKesSecret};
use tesseract::kes::{self, KesKey, KesScheme, KesSecret};

#[test]
fn hash_kes_refusal_past_the_lifetime_keeps_the_current_period() {
    let mut k = HashKesSecret::generate(&[7; 32], 4, 8);
    let pk = k.public_key();
    assert!(k.evolve_to(1));
    // Exactly at the lifetime and far past it: both refused, neither
    // destructive.
    assert!(!k.evolve_to(4));
    assert_eq!(k.period(), 1);
    assert!(!k.evolve_to(u32::MAX));
    assert_eq!(k.period(), 1);
    // The current period still signs and verifies.
    let sig = k.sign(0, b"msg").unwrap();
    assert!(hashkes::verify(&pk, 4, 8, 1, 0, b"msg", &sig));
    // Backwards refusal is unchanged, and valid evolution still works,
    // including to the last period.
    assert!(!k.evolve_to(0));
    assert_eq!(k.period(), 1);
    assert!(k.evolve_to(3));
    assert_eq!(k.period(), 3);
    assert!(!k.evolve_to(4));
    assert_eq!(k.period(), 3);
}

#[test]
fn mldsa_kes_refusal_past_the_lifetime_keeps_the_current_period() {
    let mut k = KesSecret::generate(&[8; 32], 4);
    let pk = k.public_key();
    assert!(k.evolve_to(1));
    assert!(!k.evolve_to(4));
    assert_eq!(k.period(), 1);
    assert!(!k.evolve_to(u32::MAX));
    assert_eq!(k.period(), 1);
    let sig = k.sign(b"msg");
    assert_eq!(sig.period, 1);
    assert!(kes::verify(&pk, 4, 1, b"msg", &sig));
    assert!(!k.evolve_to(0));
    assert_eq!(k.period(), 1);
    assert!(k.evolve_to(3));
    assert!(!k.evolve_to(4));
    assert_eq!(k.period(), 3);
}

#[test]
fn the_wrapper_inherits_the_non_destructive_refusal() {
    // Hash wrapper: the checkpoint names the period the key kept.
    let mut k = KesKey::generate(KesScheme::HashWots, &[9; 32], 4, 8);
    assert!(k.evolve_to(2));
    assert!(!k.evolve_to(9));
    assert_eq!(k.hash_checkpoint().unwrap().period, 2);
    assert!(k.sign(KesScheme::HashWots, 0, b"msg").is_some());

    // ML-DSA wrapper: the signature names the period the key kept.
    let mut m = KesKey::generate(KesScheme::MlDsa44, &[10; 32], 4, 8);
    assert!(m.evolve_to(2));
    assert!(!m.evolve_to(9));
    match m.sign(KesScheme::MlDsa44, 0, b"msg").unwrap() {
        tesseract::kes::KesSig::MlDsa(s) => assert_eq!(s.period, 2),
        other => panic!("expected an ML-DSA signature, got {other:?}"),
    }
}
