//! Issue #443: the public ML-DSA KES and operational-certificate
//! encoders refuse values past their fixed widths. On the base, a
//! byte moved across the unlength-prefixed ML-DSA vk/sig boundary
//! encoded byte-identically to the exact split, a 256-node path
//! wrote a count byte of 0, and an opcert whose cold signature was
//! one byte either way encoded to bytes its own decoder refuses.
//! Params-independent widths only: canonical depths, periods, scheme
//! shape and validity stay the decoders'/verifiers' checks. The
//! header and registration/body hash paths stay total and are pinned
//! byte-for-byte here, not tested as fixed.

use tesseract::block::{
    encode_body, ColdKey, Header, HeaderBody, OpCert, Registration, COLD_SIG_LEN,
};
use tesseract::ivrf::IvrfProof;
use tesseract::kes::{KesSig, KesSignature, SIG_LEN, VK_LEN};
use tesseract::params::Params;
use tesseract::wire;

fn ml_dsa(vk: Vec<u8>, sig: Vec<u8>, path_len: usize) -> KesSignature {
    KesSignature {
        period: 3,
        vk,
        sig,
        path: (0..path_len).map(|i| [i as u8; 32]).collect(),
    }
}

fn exact(path_len: usize) -> KesSignature {
    ml_dsa(vec![1; VK_LEN], vec![2; SIG_LEN], path_len)
}

fn opcert(classical_vk: Option<[u8; 32]>, cold_sig_len: usize) -> OpCert {
    OpCert {
        scheme_id: 3,
        classical_vk,
        kes_pk: [9; 32],
        counter: 4,
        start_period: 5,
        cold_sig: vec![5; cold_sig_len],
    }
}

/// Refusal appends nothing, even to a non-empty buffer.
fn refuses(f: impl FnOnce(&mut Vec<u8>) -> Option<()>) {
    let mut out = vec![9, 9, 9];
    assert_eq!(f(&mut out), None);
    assert_eq!(out, vec![9, 9, 9]);
}

/// The pre-#443 total ML-DSA form, built independently: period, vk
/// and signature with no lengths, truncating count byte, path.
fn total_ml_dsa(s: &KesSignature) -> Vec<u8> {
    let mut b = s.period.to_le_bytes().to_vec();
    b.extend_from_slice(&s.vk);
    b.extend_from_slice(&s.sig);
    b.push(s.path.len() as u8);
    for p in &s.path {
        b.extend_from_slice(p);
    }
    b
}

/// The pre-#443 total opcert form, built independently: the signed
/// fields, then the cold signature at whatever length it has.
fn total_opcert(oc: &OpCert) -> Vec<u8> {
    let mut b = vec![oc.scheme_id];
    match &oc.classical_vk {
        Some(vk) => {
            b.push(1);
            b.extend_from_slice(vk);
        }
        None => b.push(0),
    }
    b.extend_from_slice(&oc.kes_pk);
    b.extend_from_slice(&oc.counter.to_le_bytes());
    b.extend_from_slice(&oc.start_period.to_le_bytes());
    b.extend_from_slice(&oc.cold_sig);
    b
}

fn header(s: KesSignature) -> Header {
    Header {
        body: HeaderBody {
            scheme_id: 0,
            block_no: 1,
            slot: 1,
            prev: [0; 32],
            body_hash: [1; 32],
            pool_id: [2; 32],
            leader_proof: IvrfProof {
                value: [3; 32],
                path: vec![],
            },
            opcert_counter: 0,
        },
        kes_sig: Some(KesSig::MlDsa(s)),
        classical_sig: None,
    }
}

#[test]
fn ml_dsa_past_its_fixed_widths_is_refused() {
    // Each length wrong on its own, both ways, and empty.
    for (vk, sig) in [
        (VK_LEN - 1, SIG_LEN),
        (VK_LEN + 1, SIG_LEN),
        (VK_LEN, SIG_LEN - 1),
        (VK_LEN, SIG_LEN + 1),
        (0, 0),
    ] {
        refuses(|o| ml_dsa(vec![1; vk], vec![2; sig], 2).encode(o));
    }
    // The boundary-shift aliases themselves: one distinct byte
    // stream split a byte either side of the exact boundary is the
    // same total bytes, so the direct encoder must refuse both.
    let stream: Vec<u8> = (0..VK_LEN + SIG_LEN).map(|i| (i % 251) as u8).collect();
    let exact_split = ml_dsa(stream[..VK_LEN].to_vec(), stream[VK_LEN..].to_vec(), 2);
    for cut in [VK_LEN - 1, VK_LEN + 1] {
        let shifted = ml_dsa(stream[..cut].to_vec(), stream[cut..].to_vec(), 2);
        assert_ne!(exact_split, shifted);
        assert_eq!(total_ml_dsa(&exact_split), total_ml_dsa(&shifted));
        refuses(|o| shifted.encode(o));
    }
    // Path count past one byte.
    for path_len in [256, 512] {
        refuses(|o| exact(path_len).encode(o));
    }
}

#[test]
fn opcert_cold_signature_off_exact_length_is_refused() {
    for classical in [None, Some([8; 32])] {
        for len in [0, COLD_SIG_LEN - 1, COLD_SIG_LEN + 1] {
            refuses(|o| opcert(classical, len).encode(o));
        }
    }
}

#[test]
fn boundaries_and_honest_forms_still_encode_and_round_trip() {
    // A 255-node path is representable (decoding it is the
    // parameters' exact-depth rule, not the encoder's), and exact
    // forms are byte-identical to the independently built form.
    let mut bytes = Vec::new();
    exact(255).encode(&mut bytes).unwrap();
    assert_eq!(bytes, total_ml_dsa(&exact(255)));
    assert_eq!(bytes[4 + VK_LEN + SIG_LEN], 255);

    // A decoder-shaped ML-DSA header still round-trips.
    let mut p = Params::small();
    p.slots_per_epoch = 1;
    p.slots_per_kes_period = 1;
    p.max_kes_periods = 1;
    let mut s = exact(0);
    s.period = 0;
    let h = header(s);
    assert_eq!(wire::decode_header(&h.encode(), &p).unwrap(), h);

    // Exact-length opcerts, with and without a classical key, are
    // byte-identical and round-trip; an honest cold-key certificate
    // still verifies after the round trip.
    for classical in [None, Some([8; 32])] {
        let oc = opcert(classical, COLD_SIG_LEN);
        let mut bytes = Vec::new();
        oc.encode(&mut bytes).unwrap();
        assert_eq!(bytes, total_opcert(&oc));
        assert_eq!(wire::decode_opcert(&bytes).unwrap(), oc);
    }
    let cold = ColdKey::from_seed(&[7; 32]);
    let oc = cold.issue_opcert(3, None, [9; 32], 4, 5);
    let mut bytes = Vec::new();
    oc.encode(&mut bytes).unwrap();
    assert_eq!(bytes, total_opcert(&oc));
    let back = wire::decode_opcert(&bytes).unwrap();
    assert_eq!(back, oc);
    assert!(back.verify(&cold.vk));
}

#[test]
fn hash_input_paths_keep_todays_total_bytes() {
    // KesSig/Header: a shifted ML-DSA signature and a 256-node path
    // still write the pre-#443 total bytes, count byte 0 included,
    // so header hashes do not move. The alias stays an alias here;
    // refusing it is the hash-semantics decision #443 leaves open.
    let stream: Vec<u8> = (0..VK_LEN + SIG_LEN).map(|i| (i % 251) as u8).collect();
    let exact_split = ml_dsa(stream[..VK_LEN].to_vec(), stream[VK_LEN..].to_vec(), 2);
    let shifted = ml_dsa(
        stream[..VK_LEN + 1].to_vec(),
        stream[VK_LEN + 1..].to_vec(),
        2,
    );
    for s in [shifted.clone(), exact(256), ml_dsa(vec![], vec![], 0)] {
        let mut bytes = Vec::new();
        KesSig::MlDsa(s.clone()).encode(&mut bytes);
        let mut want = vec![0];
        want.extend_from_slice(&total_ml_dsa(&s));
        assert_eq!(bytes, want);

        let h = header(s);
        let mut want = h.body.encode();
        want.extend_from_slice(&bytes);
        want.push(0); // no classical signature
        assert_eq!(h.encode(), want);
    }
    assert_eq!(
        header(exact_split).encode(),
        header(shifted.clone()).encode()
    );
    assert_eq!(
        header(exact(256)).encode()
            [header(exact(0)).body.encode().len() + 1 + 4 + VK_LEN + SIG_LEN],
        0
    );

    // Registration/encode_body: a wrong-length cold signature still
    // writes the pre-#443 total bytes into the body hash input.
    for len in [0, COLD_SIG_LEN - 1, COLD_SIG_LEN + 1] {
        let oc = opcert(Some([8; 32]), len);
        let reg = Registration::OpCert {
            pool: [4; 32],
            opcert: oc.clone(),
        };
        let mut bytes = Vec::new();
        reg.encode(&mut bytes);
        let mut want = vec![1];
        want.extend_from_slice(&[4; 32]);
        want.extend_from_slice(&total_opcert(&oc));
        assert_eq!(bytes, want);

        let mut body_want = 3u64.to_le_bytes().to_vec();
        body_want.extend_from_slice(b"pay");
        body_want.extend_from_slice(&want);
        assert_eq!(encode_body(&[reg], b"pay"), body_want);
    }
}
