//! A hand-built classical ledger with `slots_per_kes_period = 0`:
//! a classical header carries no KES signature and has no KES offset
//! (issue #323 gave it no KES period), but both cache paths computed
//! `slot_in_kes_period` unconditionally, so `preverify` and even an
//! empty-cache `apply_with` panicked on modulo by zero where uncached
//! `apply` accepted the same header. Decoded genesis parameters are
//! sanity-checked (`params_sane` refuses zero), so this is direct
//! public-field callers only; nothing was forgeable.

use tesseract::forge::Forger;
use tesseract::ledger::{Error, Ledger, VerifyCache};
use tesseract::params::{Era, EraSchedule, KesScheme, Params};

const S: u64 = 2_400; // slots per epoch in Params::small()

/// An ordinary one-pool ledger and a valid header for its first
/// leader slot; tests then set the public KES period length to zero,
/// as a hand-built caller can.
fn setup(era: Era) -> (Ledger, tesseract::block::Header) {
    let params = Params::small().with_eras(EraSchedule::always(era, KesScheme::HashWots));
    let mut pool = Forger::new(&[77; 32], &params);
    let mut ledger = Ledger::new(params, [3; 32]);
    pool.register(&mut ledger, 100).unwrap();
    pool.commit(&mut ledger, 0, None).unwrap();
    let slot = (0..S)
        .find(|&s| pool.check_leader(&mut ledger, s).is_some())
        .expect("a single pool leads some slot in the epoch");
    let header = pool.forge(&mut ledger, slot, b"txs").unwrap();
    (ledger, header)
}

#[test]
fn preverify_caches_a_classical_header_at_a_zero_kes_period() {
    let (mut ledger, header) = setup(Era::Classical);
    assert!(header.kes_sig.is_none() && header.classical_sig.is_some());
    ledger.params.slots_per_kes_period = 0;
    // Uncached apply always accepted it.
    ledger.clone().apply(&header).unwrap();
    let cache = ledger.preverify(&[&header], 2);
    assert_eq!(cache.len(), 1);
    assert_eq!(ledger.apply_with(&header, &cache), Ok(true));
}

#[test]
fn an_empty_cache_does_not_panic_on_a_classical_header_at_zero() {
    let (mut ledger, header) = setup(Era::Classical);
    ledger.params.slots_per_kes_period = 0;
    assert_eq!(
        ledger.apply_with(&header, &VerifyCache::default()),
        Ok(false)
    );
}

#[test]
fn ordinary_and_kes_headers_are_unchanged() {
    // Classical at an ordinary period length still caches and hits.
    let (mut ledger, header) = setup(Era::Classical);
    let cache = ledger.preverify(&[&header], 2);
    assert_eq!(ledger.apply_with(&header, &cache), Ok(true));

    // A KES header at a zero period length has no period: no cache
    // entry, and apply refuses it out of range, cached or not.
    let (mut ledger, header) = setup(Era::PqOnly);
    assert!(header.kes_sig.is_some());
    let cache = ledger.preverify(&[&header], 2);
    assert_eq!(ledger.clone().apply_with(&header, &cache), Ok(true));
    ledger.params.slots_per_kes_period = 0;
    assert!(ledger.preverify(&[&header], 2).is_empty());
    assert_eq!(
        ledger.apply_with(&header, &VerifyCache::default()),
        Err(Error::KesPeriodOutOfRange)
    );
}
