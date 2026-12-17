//! Issue #321: a genesis the sanity check accepts must not require a
//! canonical header the strict decoder refuses for size alone.
//!
//! The headers here are canonical in shape only (right tags, lengths and
//! ranges, zero signature bytes): decoding is not validity, and size is
//! decided before any signature is checked.

use tesseract::block::{Header, HeaderBody};
use tesseract::genesis::{params_sane, Genesis};
use tesseract::hashkes::{HashKesSignature, SlotSig, LEN};
use tesseract::ivrf::{depth_for, IvrfProof};
use tesseract::kes::{KesSig, KesSignature, SIG_LEN, VK_LEN};
use tesseract::merkle::depth;
use tesseract::params::{Era, EraSchedule, KesScheme, Params};
use tesseract::wire::{self, WireError, MAX_HEADER_BYTES};

fn params(era: Era, kes: KesScheme, slots_per_epoch: u64) -> Params {
    let mut p = Params::small();
    p.slots_per_epoch = slots_per_epoch;
    p.era_schedule = EraSchedule::always(era, kes);
    p
}

/// The ordinary canonical header shape `p`'s slot-0 scheme requires,
/// with zero credentials (an anchored scheme's longer self-anchoring
/// form is tests/hashanchored_header_shapes.rs).
fn canonical_header(p: &Params) -> Header {
    let def = tesseract::scheme::lookup(p.scheme_id_at(0)).unwrap();
    let kes_sig = def.kes.map(|kes| match kes {
        KesScheme::MlDsa44 => KesSig::MlDsa(KesSignature {
            period: 0,
            vk: vec![0; VK_LEN],
            sig: vec![0; SIG_LEN],
            path: vec![[0; 32]; depth(u64::from(p.max_kes_periods))],
        }),
        KesScheme::HashWots => KesSig::Hash(HashKesSignature {
            period: 0,
            offset: 0,
            pub_seed: [0; 16],
            wots: vec![[0; 16]; LEN],
            bottom_path: vec![[0; 16]; depth(p.slots_per_kes_period)],
            top_wots: vec![[0; 16]; LEN],
            top_path: vec![[0; 16]; depth(u64::from(p.max_kes_periods))],
        }),
        KesScheme::HashAnchored => KesSig::Slot(SlotSig {
            wots: vec![[0; 16]; LEN],
            bottom_path: vec![[0; 16]; depth(p.slots_per_kes_period)],
        }),
    });
    let header = Header {
        body: HeaderBody {
            scheme_id: def.id,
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
        kes_sig,
        classical_sig: def.classical.then_some([0; 64]),
    };
    // The length formula the sanity check trusts is the encoder's.
    assert_eq!(
        wire::canonical_header_len(p, def.id),
        Some(header.encode().len())
    );
    header
}

#[test]
fn ml_dsa_hybrid_boundary_is_exact() {
    // 64 KES periods (depth 6): an epoch of 2^26 slots (iVRF depth 26)
    // is the last hybrid ML-DSA header under the cap; one more iVRF
    // level adds 32 bytes and crosses it.
    let fits = params(Era::Hybrid, KesScheme::MlDsa44, 1 << 26);
    let bytes = canonical_header(&fits).encode();
    assert!(bytes.len() <= MAX_HEADER_BYTES, "{} bytes", bytes.len());
    assert!(params_sane(&fits));
    assert!(wire::decode_header(&bytes, &fits).is_ok());

    let over = params(Era::Hybrid, KesScheme::MlDsa44, 1 << 27);
    let bytes = canonical_header(&over).encode();
    assert!(bytes.len() > MAX_HEADER_BYTES, "{} bytes", bytes.len());
    assert_eq!(wire::decode_header(&bytes, &over), Err(WireError::TooLarge));
    assert!(!params_sane(&over), "sane genesis, undecodable header");
}

#[test]
fn ml_dsa_pq_only_boundary_and_genesis_decode() {
    // Without the 64-byte classical signature two more iVRF levels fit.
    let fits = params(Era::PqOnly, KesScheme::MlDsa44, 1 << 28);
    assert!(canonical_header(&fits).encode().len() <= MAX_HEADER_BYTES);
    assert!(params_sane(&fits));

    // The KES path counts too: same epoch, a deeper period tree.
    let mut over = fits.clone();
    over.max_kes_periods = 128;
    assert!(canonical_header(&over).encode().len() > MAX_HEADER_BYTES);
    assert!(!params_sane(&over));
    let genesis = Genesis {
        params: over,
        nonce: [0; 32],
        pools: Vec::new(),
    };
    assert_eq!(
        wire::decode_genesis(&genesis.encode().unwrap()).unwrap_err(),
        WireError::OutOfRange("genesis parameters")
    );
}

#[test]
fn a_later_era_over_the_cap_refuses_the_genesis() {
    // Slot 0 is classical and small; the scheduled hybrid ML-DSA era
    // is the one whose headers could never be decoded.
    let mut p = params(Era::Classical, KesScheme::MlDsa44, 1 << 27);
    p.era_schedule = EraSchedule::from_eras(
        &[(0, Era::Classical), (100, Era::Hybrid)],
        KesScheme::MlDsa44,
    )
    .unwrap();
    assert!(!params_sane(&p));
}

#[test]
fn hash_anchored_and_classical_extremes_stay_sane() {
    // No blanket epoch bound: at every sanity extreme at once these
    // schemes' canonical headers still fit, so they stay accepted
    // (issue #300's huge-epoch decoder totality included).
    for (era, kes) in [
        (Era::Hybrid, KesScheme::HashWots),
        (Era::Hybrid, KesScheme::HashAnchored),
        (Era::Classical, KesScheme::HashWots),
    ] {
        let mut p = params(era, kes, u64::MAX);
        p.slots_per_kes_period = 1 << 20;
        p.max_kes_periods = 1 << 16;
        let bytes = canonical_header(&p).encode();
        assert!(
            bytes.len() <= MAX_HEADER_BYTES,
            "{era:?} {kes:?}: {}",
            bytes.len()
        );
        assert!(params_sane(&p), "{era:?} {kes:?}");
        assert!(wire::decode_header(&bytes, &p).is_ok(), "{era:?} {kes:?}");
    }
    // Presets, every KES construction.
    for kes in [
        KesScheme::HashWots,
        KesScheme::HashAnchored,
        KesScheme::MlDsa44,
    ] {
        assert!(params_sane(&Params::small().with_kes(kes)));
        assert!(params_sane(&Params::cardano_mainnet_like().with_kes(kes)));
    }
}
