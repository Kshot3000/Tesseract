//! Issue #447: the genesis envelope refuses registrations past
//! their fixed widths. `Genesis::encode` was already fallible for
//! its own counts and cold-key length (issue #310), but it wrote
//! each registration through the total `Registration::encode`: an
//! opcert cold signature at any length (no length prefix, so every
//! following field shifts)
//! and a period anchor whose node counts truncate to one byte (256
//! nodes wrote a count of 0). Success therefore did not mean the
//! bytes round-trip.
//!
//! Envelope only, as with the justification envelope (issue #439):
//! canonical depths, periods, scheme ids, signature validity and
//! pool matching stay the decoder's and ledger's checks, and
//! `Registration::encode` itself stays total and byte-identical —
//! its bytes are a body-hash input through `encode_body`, and the
//! standalone-registration, header and block paths remain open.

use tesseract::block::{OpCert, Registration, COLD_SIG_LEN, COLD_VK_LEN};
use tesseract::genesis::{Genesis, GenesisPool};
use tesseract::hashkes::PeriodAnchor;
use tesseract::merkle::depth;
use tesseract::params::Params;
use tesseract::wire;
use tesseract::wots::LEN;

fn opcert(classical_vk: Option<[u8; 32]>, cold_sig: Vec<u8>) -> Registration {
    Registration::OpCert {
        pool: [2; 32],
        opcert: OpCert {
            scheme_id: 200,
            classical_vk,
            kes_pk: [3; 32],
            counter: 7,
            start_period: 5,
            cold_sig,
        },
    }
}

/// The anchor shape `Params::small` decodes: a full WOTS+ signature
/// and a path over its period tree.
fn anchor() -> PeriodAnchor {
    PeriodAnchor {
        period: 0,
        pub_seed: [4; 16],
        bottom_root: [5; 16],
        top_wots: vec![[6; 16]; LEN],
        top_path: vec![[7; 16]; depth(u64::from(Params::small().max_kes_periods))],
    }
}

fn anchor_reg(anchor: PeriodAnchor) -> Registration {
    Registration::Anchor {
        pool: [2; 32],
        anchor,
    }
}

fn pool(cold: u8, registrations: Vec<Registration>) -> GenesisPool {
    GenesisPool {
        cold_vk: vec![cold; COLD_VK_LEN],
        stake: 1_000,
        registrations,
    }
}

fn genesis(pools: Vec<GenesisPool>) -> Genesis {
    Genesis {
        params: Params::small(),
        nonce: [1; 32],
        pools,
    }
}

fn one(registration: Registration) -> Genesis {
    genesis(vec![pool(9, vec![registration])])
}

#[test]
fn opcert_cold_signature_past_its_fixed_length_is_refused() {
    // Collected, so a failure names every case that still encodes.
    let mut encoded = Vec::new();
    for (label, classical_vk) in [("none", None), ("some", Some([8; 32]))] {
        for len in [0, COLD_SIG_LEN - 1, COLD_SIG_LEN + 1] {
            if one(opcert(classical_vk, vec![0xab; len]))
                .encode()
                .is_some()
            {
                encoded.push(format!("classical_vk {label}, cold_sig {len} bytes"));
            }
        }
    }
    // Any pool's registration, not only the first.
    let g = genesis(vec![
        pool(9, vec![]),
        pool(10, vec![opcert(None, vec![0xab; COLD_SIG_LEN - 1])]),
    ]);
    if g.encode().is_some() {
        encoded.push("second pool".to_string());
    }
    assert_eq!(encoded, Vec::<String>::new());
}

#[test]
fn anchor_counts_past_one_byte_are_refused() {
    let mut wide_wots = anchor();
    wide_wots.top_wots = vec![[6; 16]; 256];
    let mut wide_path = anchor();
    wide_path.top_path = vec![[7; 16]; 256];
    let encoded: Vec<_> = [("top_wots", wide_wots), ("top_path", wide_path)]
        .into_iter()
        .filter(|(_, a)| one(anchor_reg(a.clone())).encode().is_some())
        .map(|(label, _)| label)
        .collect();
    assert_eq!(encoded, Vec::<&str>::new());
}

#[test]
fn representable_registrations_still_encode() {
    // 255 nodes fit the count byte. That is representability only:
    // the decoder still refuses a non-canonical depth, which is not
    // this envelope's check.
    let mut wots = anchor();
    wots.top_wots = vec![[6; 16]; 255];
    assert!(one(anchor_reg(wots)).encode().is_some());
    let mut path = anchor();
    path.top_path = vec![[7; 16]; 255];
    assert!(one(anchor_reg(path)).encode().is_some());
}

#[test]
fn exact_width_registrations_round_trip() {
    // A garbage cold signature of exactly the right length and an
    // unscheduled scheme id: validity is the ledger's check, not
    // the envelope's.
    for classical_vk in [None, Some([8; 32])] {
        let g = one(opcert(classical_vk, vec![0xab; COLD_SIG_LEN]));
        let decoded = wire::decode_genesis(&g.encode().unwrap()).unwrap();
        assert_eq!(decoded.pools, g.pools);
        assert_eq!(decoded.nonce, g.nonce);
    }

    let g = genesis(vec![
        pool(
            9,
            vec![
                Registration::Commitment {
                    pool: [2; 32],
                    epoch: 3,
                    commitment: [11; 32],
                },
                anchor_reg(anchor()),
            ],
        ),
        pool(
            10,
            vec![Registration::Commitment {
                pool: [12; 32],
                epoch: u64::MAX,
                commitment: [13; 32],
            }],
        ),
    ]);
    let decoded = wire::decode_genesis(&g.encode().unwrap()).unwrap();
    assert_eq!(decoded.pools, g.pools);
    assert_eq!(decoded.nonce, g.nonce);
}

#[test]
fn registration_encode_itself_stays_total_and_byte_identical() {
    // The body-hash input does not move: a three-byte cold signature
    // is still written as given, with no prefix and no refusal.
    let mut out = Vec::new();
    opcert(None, vec![0xab; 3]).encode(&mut out);
    let mut expected = vec![1];
    expected.extend_from_slice(&[2; 32]);
    expected.extend_from_slice(&[200, 0]);
    expected.extend_from_slice(&[3; 32]);
    expected.extend_from_slice(&7u64.to_le_bytes());
    expected.extend_from_slice(&5u32.to_le_bytes());
    expected.extend_from_slice(&[0xab; 3]);
    assert_eq!(out, expected);

    // And a 256-node anchor still truncates its count byte to 0
    // there. That path is named open, not fixed by the envelope.
    let mut wide = anchor();
    wide.top_wots = vec![[6; 16]; 256];
    wide.top_path = vec![];
    let mut out = Vec::new();
    anchor_reg(wide).encode(&mut out);
    // Tag, pool, period, pub seed, bottom root, then the count.
    assert_eq!(out[1 + 32 + 4 + 16 + 16], 0);
    assert_eq!(out.len(), 1 + 32 + 4 + 16 + 16 + 1 + 256 * 16 + 1);
}
