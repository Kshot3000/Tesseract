//! Issue #308: a `VerifyCache` entry must cover the exact header fields
//! the crypto checks read, not only `Header::hash()`. The wire encoding
//! is not injective for in-memory public-field headers (the hash-KES
//! offset is written `as u32`; ML-DSA `vk`/`sig` carry no lengths), so
//! encoding aliases used to reuse a passed check that `apply` refuses.
//! The strict wire decoder only builds canonical forms; this pins the
//! in-memory `apply_with` == `apply` contract.

use tesseract::block::Header;
use tesseract::forge::Forger;
use tesseract::kes::{KesScheme, KesSig};
use tesseract::ledger::{Error, Ledger};
use tesseract::params::Params;

fn first_header(scheme: KesScheme) -> (Ledger, Header) {
    let params = Params::small().with_kes(scheme);
    let mut ledger = Ledger::new(params.clone(), [42; 32]);
    let mut pool = Forger::new(&[1; 32], &params);
    pool.register(&mut ledger, 100).unwrap();
    pool.commit(&mut ledger, 0, None).unwrap();
    pool.commit(&mut ledger, 1, None).unwrap();
    let slot = (0..)
        .find(|&s| pool.check_leader(&mut ledger.clone(), s).is_some())
        .unwrap();
    let header = pool.forge(&mut ledger.clone(), slot, b"txs").unwrap();
    (ledger, header)
}

#[test]
fn hash_kes_offset_alias_cannot_reuse_a_passed_check() {
    let (ledger, header) = first_header(KesScheme::HashWots);
    let cache = ledger.preverify(&[&header], 1);
    assert_eq!(cache.len(), 1);
    // Control: the exact header still hits the cache.
    assert!(ledger.clone().apply_with(&header, &cache).unwrap());

    let mut alias = header.clone();
    match alias.kes_sig.as_mut().unwrap() {
        KesSig::Hash(s) => s.offset += 1 << 32,
        other => panic!("expected hash KES, got {other:?}"),
    }
    assert_ne!(alias, header);
    assert_eq!(alias.encode(), header.encode(), "the alias premise");
    assert_eq!(alias.hash(), header.hash());
    assert_eq!(ledger.clone().apply(&alias), Err(Error::BadKesSignature));
    assert_eq!(
        ledger.clone().apply_with(&alias, &cache),
        Err(Error::BadKesSignature),
        "apply_with must reject exactly what apply rejects"
    );
}

#[test]
fn ml_dsa_vk_sig_boundary_alias_cannot_reuse_a_passed_check() {
    let (ledger, header) = first_header(KesScheme::MlDsa44);
    let cache = ledger.preverify(&[&header], 1);
    assert_eq!(cache.len(), 1);
    assert!(ledger.clone().apply_with(&header, &cache).unwrap());

    let mut alias = header.clone();
    match alias.kes_sig.as_mut().unwrap() {
        KesSig::MlDsa(s) => {
            let byte = s.vk.pop().unwrap();
            s.sig.insert(0, byte);
        }
        other => panic!("expected ML-DSA KES, got {other:?}"),
    }
    assert_ne!(alias, header);
    assert_eq!(alias.encode(), header.encode(), "the alias premise");
    assert_eq!(alias.hash(), header.hash());
    assert_eq!(ledger.clone().apply(&alias), Err(Error::BadKesSignature));
    assert_eq!(
        ledger.clone().apply_with(&alias, &cache),
        Err(Error::BadKesSignature),
        "apply_with must reject exactly what apply rejects"
    );
}
