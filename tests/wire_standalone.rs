//! Standalone wire forms: a hash-KES signature, a period anchor, a slot
//! half, an iVRF proof and an operational certificate, each decoded on its
//! own. The C ABI in `ffi/` carries these between a node and Tesseract.
//! Each decoder reads back exactly what the encoder wrote, and refuses
//! truncated input, trailing bytes, a wrong shape and out-of-range fields.

use tesseract::block::ColdKey;
use tesseract::hashkes::HashKesSecret;
use tesseract::ivrf::IvrfKey;
use tesseract::wire::{self, WireError};

const MP: u32 = 8;
const SPP: u64 = 50;

fn enc(f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut v = Vec::new();
    f(&mut v);
    v
}

/// Every proper prefix of `bytes` is refused, and so is `bytes` plus one
/// trailing byte.
fn refuses_prefixes_and_trailing<T: std::fmt::Debug>(
    bytes: &[u8],
    decode: impl Fn(&[u8]) -> Result<T, WireError>,
) {
    for n in 0..bytes.len() {
        assert!(decode(&bytes[..n]).is_err(), "prefix of {n} bytes accepted");
    }
    let mut longer = bytes.to_vec();
    longer.push(0);
    assert_eq!(decode(&longer).unwrap_err(), WireError::TrailingBytes);
}

#[test]
fn hash_kes_signature_round_trips() {
    let mut k = HashKesSecret::generate(&[3; 32], MP, SPP);
    k.evolve_to(5);
    let sig = k.sign(SPP - 1, b"msg").unwrap();
    let bytes = enc(|v| sig.encode(v).unwrap());
    let back = wire::decode_hash_kes_signature(&bytes, MP, SPP).unwrap();
    assert_eq!(back, sig);
    refuses_prefixes_and_trailing(&bytes, |b| wire::decode_hash_kes_signature(b, MP, SPP));
    // other parameters give other path depths: refused, not misread
    assert!(wire::decode_hash_kes_signature(&bytes, 2 * MP, SPP).is_err());
    assert!(wire::decode_hash_kes_signature(&bytes, MP, 2 * SPP).is_err());
    // a period the key does not have, and a slot outside the period
    assert_eq!(
        wire::decode_hash_kes_signature(&bytes, 5, SPP).unwrap_err(),
        WireError::OutOfRange("kes period")
    );
    let mut far = bytes.clone();
    far[4..8].copy_from_slice(&(SPP as u32).to_le_bytes());
    assert_eq!(
        wire::decode_hash_kes_signature(&far, MP, SPP).unwrap_err(),
        WireError::OutOfRange("kes slot offset")
    );
    assert_eq!(
        wire::decode_hash_kes_signature(&vec![0; wire::MAX_HEADER_BYTES + 1], MP, SPP).unwrap_err(),
        WireError::TooLarge
    );
}

#[test]
fn period_anchor_and_slot_half_round_trip() {
    let mut k = HashKesSecret::generate(&[4; 32], MP, SPP);
    k.evolve_to(2);
    let a = k.anchor();
    let bytes = enc(|v| a.encode(v).unwrap());
    assert_eq!(wire::decode_period_anchor(&bytes, MP).unwrap(), a);
    refuses_prefixes_and_trailing(&bytes, |b| wire::decode_period_anchor(b, MP));
    assert!(wire::decode_period_anchor(&bytes, 2).is_err());
    assert!(wire::decode_period_anchor(&bytes, 4 * MP).is_err());

    let slot = k.sign(7, b"m").unwrap().slot_part();
    let sb = enc(|v| slot.encode(v).unwrap());
    assert_eq!(wire::decode_slot_sig(&sb, SPP).unwrap(), slot);
    refuses_prefixes_and_trailing(&sb, |b| wire::decode_slot_sig(b, SPP));
    assert!(wire::decode_slot_sig(&sb, 4 * SPP).is_err());
}

#[test]
fn ivrf_proof_round_trips() {
    let slots = 300;
    let k = IvrfKey::generate(&[5; 32], 1, slots);
    let (_, p) = k.eval(123, &[6; 32]);
    let bytes = wire::encode_ivrf_proof(&p).unwrap();
    assert_eq!(bytes.len(), 33 + 32 * 9);
    assert_eq!(wire::decode_ivrf_proof(&bytes, slots).unwrap(), p);
    refuses_prefixes_and_trailing(&bytes, |b| wire::decode_ivrf_proof(b, slots));
    assert!(wire::decode_ivrf_proof(&bytes, 2 * slots).is_err());
    // the encoding is the one headers use: value, count, path
    assert_eq!(&bytes[..32], &p.value);
    assert_eq!(bytes[32] as usize, p.path.len());
}

#[test]
fn opcert_round_trips() {
    let cold = ColdKey::from_seed(&[7; 32]);
    for classical in [None, Some([8u8; 32])] {
        let oc = cold.issue_opcert(3, classical, [9; 32], 4, 5);
        let bytes = enc(|v| oc.encode(v).unwrap());
        let back = wire::decode_opcert(&bytes).unwrap();
        assert_eq!(back, oc);
        assert!(back.verify(&cold.vk));
        refuses_prefixes_and_trailing(&bytes, wire::decode_opcert);
    }
    // the classical-key flag must be 0 or 1
    let oc = cold.issue_opcert(3, None, [9; 32], 4, 5);
    let mut bytes = enc(|v| oc.encode(v).unwrap());
    bytes[1] = 2;
    assert!(matches!(
        wire::decode_opcert(&bytes),
        Err(WireError::BadTag { .. })
    ));
}
