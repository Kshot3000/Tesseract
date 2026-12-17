//! Anchored hash KES has two valid header shapes (SPEC section 7b): the
//! short slot signature once the branch carries the period anchor, and
//! the full self-anchoring signature while it does not. The headers here
//! are shape-only (zero signature bytes); decoding is not validity, and
//! the ledger's form-per-parent rule is covered by tests/anchors.rs.

use tesseract::block::{Header, HeaderBody};
use tesseract::genesis::params_sane;
use tesseract::hashkes::{HashKesSignature, SlotSig, LEN};
use tesseract::ivrf::{depth_for, IvrfProof};
use tesseract::kes::KesSig;
use tesseract::merkle::depth;
use tesseract::params::{Era, EraSchedule, KesScheme, Params};
use tesseract::wire::{self, MAX_HEADER_BYTES};

fn anchored_params(era: Era) -> Params {
    let mut p = Params::small();
    p.era_schedule = EraSchedule::always(era, KesScheme::HashAnchored);
    p
}

fn header(p: &Params, scheme_id: u8, kes_sig: KesSig) -> Header {
    let def = tesseract::scheme::lookup(scheme_id).unwrap();
    Header {
        body: HeaderBody {
            scheme_id,
            block_no: 1,
            slot: 0,
            prev: [0; 32],
            body_hash: [0; 32],
            pool_id: [0; 32],
            leader_proof: IvrfProof {
                value: [0; 32],
                path: vec![[0; 32]; depth_for(p.slots_per_epoch)],
            },
            opcert_counter: 0,
        },
        kes_sig: Some(kes_sig),
        classical_sig: def.classical.then_some([0; 64]),
    }
}

fn short_form(p: &Params, id: u8) -> Header {
    header(
        p,
        id,
        KesSig::Slot(SlotSig {
            wots: vec![[0; 16]; LEN],
            bottom_path: vec![[0; 16]; depth(p.slots_per_kes_period)],
        }),
    )
}

fn full_form(p: &Params, id: u8) -> Header {
    header(
        p,
        id,
        KesSig::Hash(HashKesSignature {
            period: 0,
            offset: 0,
            pub_seed: [0; 16],
            wots: vec![[0; 16]; LEN],
            bottom_path: vec![[0; 16]; depth(p.slots_per_kes_period)],
            top_wots: vec![[0; 16]; LEN],
            top_path: vec![[0; 16]; depth(u64::from(p.max_kes_periods))],
        }),
    )
}

#[test]
fn anchored_schemes_have_two_shapes_and_canonical_is_the_short_one() {
    for (era, id, unanchored) in [(Era::Hybrid, 0x06, 0x02), (Era::PqOnly, 0x07, 0x03)] {
        let p = anchored_params(era);
        let short = short_form(&p, id);
        let full = full_form(&p, id);
        assert_eq!(
            wire::canonical_header_len(&p, id),
            Some(short.encode().len())
        );
        assert!(
            full.encode().len() > short.encode().len(),
            "scheme {id:#04x}"
        );
        assert_eq!(wire::largest_header_len(&p, id), Some(full.encode().len()));
        assert_eq!(
            wire::largest_header_len(&p, id),
            wire::canonical_header_len(&p, unanchored)
        );
        for h in [short, full] {
            assert_eq!(wire::decode_header(&h.encode(), &p), Ok(h));
        }
    }
}

#[test]
fn largest_equals_canonical_for_every_other_scheme_and_none_cases() {
    let p = Params::small();
    for def in tesseract::scheme::REGISTRY {
        if def.kes != Some(KesScheme::HashAnchored) {
            assert_eq!(
                wire::largest_header_len(&p, def.id),
                wire::canonical_header_len(&p, def.id)
            );
        }
    }
    assert_eq!(wire::largest_header_len(&p, 0), None, "unregistered id");
    let mut zero = p.clone();
    zero.slots_per_epoch = 0;
    for def in tesseract::scheme::REGISTRY {
        assert_eq!(wire::largest_header_len(&zero, def.id), None);
    }
}

#[test]
fn self_anchoring_full_form_fits_the_cap_at_every_sanity_extreme() {
    // Why no genesis changes verdict today: even the largest shape is
    // inside the cap at the sanity bounds, and decodes.
    for (era, id) in [(Era::Hybrid, 0x06), (Era::PqOnly, 0x07)] {
        let mut p = anchored_params(era);
        p.slots_per_epoch = u64::MAX;
        p.slots_per_kes_period = 1 << 20;
        p.max_kes_periods = 1 << 16;
        let full = full_form(&p, id);
        assert_eq!(wire::largest_header_len(&p, id), Some(full.encode().len()));
        assert!(
            full.encode().len() <= MAX_HEADER_BYTES,
            "scheme {id:#04x}: {}",
            full.encode().len()
        );
        assert!(params_sane(&p), "scheme {id:#04x}");
        assert!(wire::decode_header(&full.encode(), &p).is_ok());
    }
}
