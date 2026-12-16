//! Issue #435: the standalone compact encoders refuse values past
//! their fixed widths. On the base, a hash-KES offset of `1 << 32`
//! encoded byte-identically to offset 0 in the raw signature, a
//! standalone vote and a full AURA seal, and a 256-node count wrote
//! a count byte of 0 in the slot, short-vote, anchor, short-seal
//! and standalone iVRF forms. The header/block hash paths stay total
//! and are named open, not tested as fixed here; the justification
//! envelope, which is not a hash input, refuses in issue #439.

use tesseract::aura::{self, AuraConfig, AuraSeal, AURA_ENGINE_ID};
use tesseract::grandpa::{DigestItem, SubstrateHeader};
use tesseract::hashkes::{HashKesSecret, HashKesSignature, PeriodAnchor, SlotSig};
use tesseract::ivrf::IvrfProof;
use tesseract::profile::demo_chain;
use tesseract::vote::{Committee, ShortVote, Vote};
use tesseract::wire;
use tesseract::wots::LEN;

fn sig(offset: u64) -> HashKesSignature {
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

fn slot() -> SlotSig {
    SlotSig {
        wots: vec![[0; 16]; LEN],
        bottom_path: vec![],
    }
}

fn anchor() -> PeriodAnchor {
    PeriodAnchor {
        period: 0,
        pub_seed: [0; 16],
        bottom_root: [0; 16],
        top_wots: vec![[0; 16]; LEN],
        top_path: vec![],
    }
}

/// Refusal appends nothing, even to a non-empty buffer.
fn refuses(f: impl FnOnce(&mut Vec<u8>) -> Option<()>) {
    let mut out = vec![9, 9, 9];
    assert_eq!(f(&mut out), None);
    assert_eq!(out, vec![9, 9, 9]);
}

#[test]
fn offset_past_u32_is_refused_by_every_standalone_form() {
    for offset in [1u64 << 32, (1 << 32) + 7, u64::MAX] {
        refuses(|o| sig(offset).encode(o));
        refuses(|o| {
            Vote {
                seat: 0,
                sig: sig(offset),
            }
            .encode(o)
        });
        assert_eq!(AuraSeal::Full(sig(offset)).encode(), None);
    }
}

#[test]
fn counts_past_one_byte_are_refused_by_every_standalone_form() {
    // Each of the full signature's four counts.
    for field in 0..4 {
        let mut s = sig(0);
        match field {
            0 => s.wots = vec![[0; 16]; 256],
            1 => s.bottom_path = vec![[0; 16]; 256],
            2 => s.top_wots = vec![[0; 16]; 256],
            _ => s.top_path = vec![[0; 16]; 256],
        }
        refuses(|o| s.clone().encode(o));
        refuses(|o| Vote { seat: 0, sig: s }.encode(o));
    }
    for field in 0..2 {
        let mut s = slot();
        if field == 0 {
            s.wots = vec![[0; 16]; 256];
        } else {
            s.bottom_path = vec![[0; 16]; 256];
        }
        refuses(|o| s.clone().encode(o));
        refuses(|o| {
            ShortVote {
                seat: 0,
                sig: s.clone(),
            }
            .encode(o)
        });
        assert_eq!(AuraSeal::Short(s).encode(), None);

        let mut a = anchor();
        if field == 0 {
            a.top_wots = vec![[0; 16]; 256];
        } else {
            a.top_path = vec![[0; 16]; 256];
        }
        refuses(|o| a.encode(o));
    }
    assert_eq!(
        wire::encode_ivrf_proof(&IvrfProof {
            value: [0; 32],
            path: vec![[0; 32]; 256]
        }),
        None
    );
}

#[test]
fn boundaries_and_ordinary_forms_still_encode_and_round_trip() {
    // Exact widths still encode (decoding them is the range rule of
    // the parameters in play, not the encoder's).
    let mut out = Vec::new();
    assert!(sig(u64::from(u32::MAX)).encode(&mut out).is_some());
    let mut s = sig(0);
    s.wots = vec![[0; 16]; 255];
    assert!(s.encode(&mut Vec::new()).is_some());
    let mut sl = slot();
    sl.bottom_path = vec![[0; 16]; 255];
    assert!(sl.encode(&mut Vec::new()).is_some());
    let mut a = anchor();
    a.top_path = vec![[0; 16]; 255];
    assert!(a.encode(&mut Vec::new()).is_some());
    assert!(wire::encode_ivrf_proof(&IvrfProof {
        value: [0; 32],
        path: vec![[0; 32]; 255]
    })
    .is_some());
    assert!(AuraSeal::Full(sig(u64::from(u32::MAX))).encode().is_some());

    // Ordinary forms round-trip through the strict decoders, and
    // encoded_len still names the bytes written.
    let c = Committee {
        keys: vec![[1; 32]],
        max_periods: 1,
        rounds_per_period: 1,
        scheme_id: 0,
    };
    let v = Vote {
        seat: 0,
        sig: sig(0),
    };
    let mut bytes = Vec::new();
    v.encode(&mut bytes).unwrap();
    assert_eq!(bytes.len(), v.encoded_len());
    assert_eq!(wire::decode_vote(&bytes, &c).unwrap(), v);

    let short = ShortVote {
        seat: 0,
        sig: slot(),
    };
    let mut bytes = Vec::new();
    short.encode(&mut bytes).unwrap();
    assert_eq!(bytes.len(), short.encoded_len());
    assert_eq!(wire::decode_short_vote(&bytes, &c).unwrap(), short);

    let mut bytes = Vec::new();
    sig(0).encode(&mut bytes).unwrap();
    assert_eq!(
        wire::decode_hash_kes_signature(&bytes, 1, 1).unwrap(),
        sig(0)
    );
    let mut bytes = Vec::new();
    slot().encode(&mut bytes).unwrap();
    assert_eq!(bytes.len(), slot().encoded_len());
    assert_eq!(wire::decode_slot_sig(&bytes, 1).unwrap(), slot());
    let mut bytes = Vec::new();
    anchor().encode(&mut bytes).unwrap();
    assert_eq!(bytes.len(), anchor().encoded_len());
    assert_eq!(wire::decode_period_anchor(&bytes, 1).unwrap(), anchor());

    for seal in [AuraSeal::Full(sig(0)), AuraSeal::Short(slot())] {
        let bytes = seal.encode().unwrap();
        assert_eq!(wire::decode_aura_seal(&bytes, 1, 1).unwrap(), seal);
    }
    let proof = IvrfProof {
        value: [7; 32],
        path: vec![],
    };
    let bytes = wire::encode_ivrf_proof(&proof).unwrap();
    assert_eq!(wire::decode_ivrf_proof(&bytes, 1).unwrap(), proof);
}

#[test]
fn unencodable_full_seal_is_refused_before_the_key_is_touched() {
    // One authority whose single period reaches offset 1 << 32, one
    // past the full seal's 4-byte offset field. The bottom tree is
    // lazy, so the refusal must land before any signing work and
    // leave the forward-only key exactly where it was.
    let turns = (1u64 << 32) + 1;
    let mut key = HashKesSecret::generate(&[7; 32], 1, turns);
    let cfg = AuraConfig {
        chain: demo_chain("standalone-encoder-refusal"),
        authorities: vec![key.public_key()],
        first_slot: 0,
        turns_per_period: turns,
        max_periods: 1,
        allowed_drift: 0,
    };
    let slot = 1u64 << 32;
    assert_eq!(cfg.key_position(slot), Some((0, slot)));
    let header = SubstrateHeader {
        parent_hash: [0; 32],
        number: 1,
        state_root: [1; 32],
        extrinsics_root: [2; 32],
        digest: vec![DigestItem::PreRuntime(
            AURA_ENGINE_ID,
            slot.to_le_bytes().to_vec(),
        )],
    };
    let before = key.checkpoint();
    assert_eq!(aura::seal(&cfg, header, &mut key, false), None);
    assert_eq!(key.checkpoint(), before);
}
