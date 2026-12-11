//! Issue #300: Merkle depth past 2^63 leaves. The depth copies used
//! `n.next_power_of_two().trailing_zeros()`, and `u64::next_power_of_two`
//! panics in debug builds above 2^63 even though the exact depth there
//! is 64 (release reached 64 only because the wrapped value is zero). That was
//! reachable with parameters `genesis::params_sane` accepts (it does not
//! bound `slots_per_epoch` above), so a peer header could panic a decoder
//! SPEC §6a requires to be total.

use tesseract::genesis::params_sane;
use tesseract::hashkes::{self, HashKesSignature, PeriodAnchor, SlotSig};
use tesseract::ivrf::depth_for;
use tesseract::params::Params;
use tesseract::wire::{self, WireError};

#[test]
fn depth_is_exact_at_every_u64_boundary() {
    assert_eq!(depth_for(0), 0);
    assert_eq!(depth_for(1), 0);
    assert_eq!(depth_for(2), 1);
    assert_eq!(depth_for(3), 2);
    assert_eq!(depth_for(4), 2);
    assert_eq!(depth_for(5), 3);
    assert_eq!(depth_for(432_000), 19);
    assert_eq!(depth_for(1 << 63), 63);
    assert_eq!(depth_for((1 << 63) + 1), 64);
    assert_eq!(depth_for(u64::MAX), 64);
}

#[test]
fn sane_huge_epoch_header_is_refused_not_a_panic() {
    let mut p = Params::small();
    p.slots_per_epoch = u64::MAX;
    assert!(params_sane(&p), "the genesis sanity check accepts these");
    // Scheme, block number, slot, prev, body hash, pool, iVRF value:
    // 1 + 8 + 8 + 32 * 4 bytes, then the iVRF path count. A 63-deep path
    // is one short of the exact 64, so the count itself is refused.
    let mut bytes = vec![0u8; 1 + 8 + 8 + 32 * 4];
    bytes.push(63);
    assert_eq!(
        wire::decode_header(&bytes, &p).unwrap_err(),
        WireError::BadLength {
            what: "ivrf path",
            got: 63,
            want: 64,
        }
    );
}

#[test]
fn standalone_ivrf_proof_at_huge_epoch_uses_depth_64() {
    let mut bytes = vec![7u8; 32];
    bytes.push(64);
    bytes.extend(std::iter::repeat_n(9u8, 64 * 32));
    let proof = wire::decode_ivrf_proof(&bytes, u64::MAX).unwrap();
    assert_eq!(proof.path.len(), 64);
    // One short is a wrong tree shape, refused before allocation.
    let mut short = vec![7u8; 32];
    short.push(63);
    assert!(matches!(
        wire::decode_ivrf_proof(&short, u64::MAX),
        Err(WireError::BadLength { want: 64, .. })
    ));
}

#[test]
fn hash_kes_verify_at_huge_period_refuses_wrong_depth() {
    // Hand-built shapes only: no key with 2^63+ slots a period can be
    // built, but the verifiers must refuse a wrong-depth path, not panic
    // sizing it. Top path is right for 4 periods so the bottom depth is
    // actually reached.
    let sig = HashKesSignature {
        period: 0,
        offset: 0,
        pub_seed: [0; 16],
        wots: Vec::new(),
        bottom_path: vec![[0; 16]; 63],
        top_wots: Vec::new(),
        top_path: vec![[0; 16]; 2],
    };
    assert!(!hashkes::verify(&[0; 32], 4, u64::MAX, 0, 0, b"msg", &sig));
    let anchor = PeriodAnchor {
        period: 0,
        pub_seed: [0; 16],
        bottom_root: [0; 16],
        top_wots: Vec::new(),
        top_path: vec![[0; 16]; 2],
    };
    let slot = SlotSig {
        wots: Vec::new(),
        bottom_path: vec![[0; 16]; 63],
    };
    assert!(!hashkes::verify_slot(
        &anchor,
        u64::MAX,
        0,
        0,
        b"msg",
        &slot
    ));
}
