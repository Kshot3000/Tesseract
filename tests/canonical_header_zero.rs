//! Issue #481: a canonical header length exists only where a canonical
//! header can:
//! every header carries an iVRF proof, so a zero-slot epoch has none
//! under any scheme, and a scheme with a KES signature needs both a
//! period a slot can fall in and a period the key covers. A classical
//! header carries no KES signature, so the KES parameters do not
//! change its length.
//!
//! Hand-built parameters only: `genesis::params_sane` refuses every
//! zero here before it asks for a length, so only direct public
//! callers could see the invented lengths.

use tesseract::genesis::params_sane;
use tesseract::params::{Era, EraSchedule, KesScheme, Params};
use tesseract::scheme::REGISTRY;
use tesseract::wire::canonical_header_len;

#[test]
fn zero_slot_epoch_has_no_canonical_header_under_any_scheme() {
    let mut p = Params::small();
    assert!(REGISTRY
        .iter()
        .all(|def| canonical_header_len(&p, def.id).is_some()));
    p.slots_per_epoch = 0;
    for def in REGISTRY {
        assert_eq!(
            canonical_header_len(&p, def.id),
            None,
            "scheme {:#04x}",
            def.id
        );
    }
}

#[test]
fn zero_kes_parameters_refuse_only_schemes_with_a_kes_signature() {
    let base = Params::small();
    let mut zero_slots = base.clone();
    zero_slots.slots_per_kes_period = 0;
    let mut zero_periods = base.clone();
    zero_periods.max_kes_periods = 0;
    for p in [&zero_slots, &zero_periods] {
        for def in REGISTRY {
            let want = def
                .kes
                .is_none()
                .then(|| canonical_header_len(&base, def.id))
                .flatten();
            assert_eq!(
                canonical_header_len(p, def.id),
                want,
                "scheme {:#04x}",
                def.id
            );
        }
    }
}

#[test]
fn the_guard_is_zero_only_and_genesis_stays_blanket() {
    // One slot and one period are legitimate depth-0 trees, KES
    // magnitudes past the genesis sanity bounds still have defined
    // lengths, and a u64::MAX epoch stays total: the guard refuses
    // zeros, it does not import `params_sane`.
    let mut p = Params::small();
    p.slots_per_epoch = 1;
    p.slots_per_kes_period = 1;
    p.max_kes_periods = 1;
    assert!(REGISTRY
        .iter()
        .all(|def| canonical_header_len(&p, def.id).is_some()));
    p.slots_per_epoch = u64::MAX;
    p.slots_per_kes_period = (1 << 20) + 1;
    p.max_kes_periods = (1 << 16) + 1;
    assert!(REGISTRY
        .iter()
        .all(|def| canonical_header_len(&p, def.id).is_some()));
    assert_eq!(canonical_header_len(&p, 0), None, "unregistered id");

    // Genesis sanity stays blanket even under a classical-only
    // schedule, where the length function keeps the classical length.
    let mut classical = Params::small();
    classical.era_schedule = EraSchedule::always(Era::Classical, KesScheme::HashWots);
    for zero in [
        |p: &mut Params| p.slots_per_epoch = 0,
        |p: &mut Params| p.slots_per_kes_period = 0,
        |p: &mut Params| p.max_kes_periods = 0,
    ] {
        let mut p = classical.clone();
        zero(&mut p);
        assert!(!params_sane(&p));
    }
}
