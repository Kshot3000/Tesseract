//! Issue #439: the justification envelope refuses headers whose
//! params-independent
//! fixed widths cannot be written exactly. On the base, a hash-KES
//! offset of `1 << 32` shipped byte-identically to offset 0, a single
//! 256-node field wrote a count byte of 0, and moving one byte across
//! the ML-DSA vk/sig boundary produced the same header bytes — all
//! under the per-header size cap. `Header::encode`/`Header::hash` and
//! the block path stay total (hash semantics are their own decision);
//! this only stops one already-fallible envelope shipping a header it
//! cannot represent.

use tesseract::block::{Header, HeaderBody};
use tesseract::hashkes::{HashKesSignature, SlotSig};
use tesseract::ivrf::IvrfProof;
use tesseract::justification::Justification;
use tesseract::kes::{self, KesSig, KesSignature};
use tesseract::params::Params;
use tesseract::wire;
use tesseract::wots::LEN;

fn header(kes_sig: Option<KesSig>) -> Header {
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
        kes_sig,
        classical_sig: None,
    }
}

fn one(h: Header) -> Justification {
    Justification { headers: vec![h] }
}

fn hash_sig(offset: u64) -> HashKesSignature {
    HashKesSignature {
        period: 0,
        offset,
        pub_seed: [0; 16],
        wots: vec![[0; 16]; LEN],
        bottom_path: vec![],
        top_wots: vec![[0; 16]; LEN],
        top_path: vec![],
    }
}

fn ml_dsa(vk_len: usize, sig_len: usize) -> KesSig {
    KesSig::MlDsa(KesSignature {
        period: 0,
        vk: vec![7; vk_len],
        sig: vec![7; sig_len],
        path: vec![],
    })
}

#[test]
fn unrepresentable_headers_are_refused() {
    // The alias itself: offset 1 << 32 truncates to offset 0's bytes
    // in the total header encoding, so the envelope must refuse it.
    let zero = header(Some(KesSig::Hash(hash_sig(0))));
    let past = header(Some(KesSig::Hash(hash_sig(1 << 32))));
    assert_eq!(zero.encode(), past.encode());
    assert!(wire::encode_justification(&one(zero)).is_some());
    assert_eq!(wire::encode_justification(&one(past)), None);
    assert_eq!(
        wire::encode_justification(&one(header(Some(KesSig::Hash(hash_sig(u64::MAX)))))),
        None
    );

    // Each hash-KES count, the others empty so the header stays under
    // the size cap and only the width check can refuse it.
    for field in 0..4 {
        let mut s = hash_sig(0);
        s.wots = vec![];
        s.top_wots = vec![];
        match field {
            0 => s.wots = vec![[0; 16]; 256],
            1 => s.bottom_path = vec![[0; 16]; 256],
            2 => s.top_wots = vec![[0; 16]; 256],
            _ => s.top_path = vec![[0; 16]; 256],
        }
        let h = header(Some(KesSig::Hash(s)));
        assert!(h.size() <= wire::MAX_HEADER_BYTES, "field {field}");
        assert_eq!(wire::encode_justification(&one(h)), None, "field {field}");
    }
    for field in 0..2 {
        let mut s = SlotSig {
            wots: vec![],
            bottom_path: vec![],
        };
        if field == 0 {
            s.wots = vec![[0; 16]; 256];
        } else {
            s.bottom_path = vec![[0; 16]; 256];
        }
        let h = header(Some(KesSig::Slot(s)));
        assert!(h.size() <= wire::MAX_HEADER_BYTES, "slot field {field}");
        assert_eq!(wire::encode_justification(&one(h)), None);
    }

    // ML-DSA: the boundary-shift alias (same concatenation, same total
    // header bytes) and each length wrong on its own.
    let exact = header(Some(ml_dsa(kes::VK_LEN, kes::SIG_LEN)));
    let shifted = header(Some(ml_dsa(kes::VK_LEN + 1, kes::SIG_LEN - 1)));
    assert_eq!(exact.encode(), shifted.encode());
    assert_eq!(wire::encode_justification(&one(shifted)), None);
    for (vk, sig) in [
        (kes::VK_LEN - 1, kes::SIG_LEN),
        (kes::VK_LEN, kes::SIG_LEN - 1),
        (0, 0),
    ] {
        assert_eq!(
            wire::encode_justification(&one(header(Some(ml_dsa(vk, sig))))),
            None,
            "vk {vk} sig {sig}"
        );
    }

    // One unrepresentable header refuses the whole justification,
    // even behind a representable one.
    let mut bad = header(Some(KesSig::Hash(hash_sig(1 << 32))));
    bad.body.block_no = 2;
    assert_eq!(
        wire::encode_justification(&Justification {
            headers: vec![header(None), bad]
        }),
        None
    );
}

#[test]
fn representable_headers_still_encode_and_round_trip() {
    // Exact widths still encode: offset u32::MAX and a 255-node field
    // (decoding them is the parameters' exact-count and range rules,
    // not the encoder's).
    assert!(
        wire::encode_justification(&one(header(Some(KesSig::Hash(hash_sig(u64::from(
            u32::MAX
        )))))))
        .is_some()
    );
    let mut s = hash_sig(0);
    s.wots = vec![[0; 16]; 255];
    s.top_wots = vec![];
    assert!(wire::encode_justification(&one(header(Some(KesSig::Hash(s))))).is_some());
    assert!(wire::encode_justification(&one(header(None))).is_some());

    // Decoder-shaped forms of every KES kind still round-trip (the
    // decoder does not check scheme shape). Representable bytes are
    // unchanged by construction: the fix only adds an early refusal.
    let mut p = Params::small();
    p.slots_per_epoch = 1;
    p.slots_per_kes_period = 1;
    p.max_kes_periods = 1;
    for kes_sig in [
        None,
        Some(KesSig::Hash(hash_sig(0))),
        Some(KesSig::Slot(SlotSig {
            wots: vec![[0; 16]; LEN],
            bottom_path: vec![],
        })),
        Some(ml_dsa(kes::VK_LEN, kes::SIG_LEN)),
    ] {
        let j = one(header(kes_sig));
        let bytes = wire::encode_justification(&j).unwrap();
        assert_eq!(bytes.len(), j.encoded_len());
        assert_eq!(
            wire::decode_justification(&bytes, &p).unwrap().headers,
            j.headers
        );
    }
}
