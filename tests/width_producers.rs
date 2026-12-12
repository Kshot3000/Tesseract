//! Issue #377: the 2-byte vote count on the Peras producer side.
//! `wire::encode_peras_cert` already refused more than `u16::MAX`
//! votes, but `PerasCert::new` was infallible, so a 65,536-vote
//! certificate verified in memory while neither form could be
//! shipped and `encoded_len` booked a 2-byte count for it. The
//! justification half lives in `src/justification.rs`, where a
//! skeleton store can hold the boundary chain.

use tesseract::hashkes::HashKesSecret;
use tesseract::peras::{PerasCert, Point};
use tesseract::vote::{cast, Committee, Vote};
use tesseract::wire;

const POINT: Point = Point {
    slot: 9,
    hash: [7; 32],
};

/// One real vote, cloned per seat: the constructor and the encoder
/// check seats and counts, not signatures (the caller has checked
/// each vote), so 65,536 seats cost one key generation.
fn votes(n: u32) -> Vec<Vote> {
    let mut key = HashKesSecret::generate(&[1; 32], 2, 8);
    let mut keys = vec![[0u8; 32]; 1];
    keys[0] = key.public_key();
    let c = Committee {
        keys,
        max_periods: 2,
        rounds_per_period: 8,
        scheme_id: 0x03,
    };
    let v0 = cast(&mut key, &c, 0, 2, &[7; 32]).unwrap();
    (0..n).map(|seat| Vote { seat, ..v0.clone() }).collect()
}

#[test]
fn peras_new_refuses_past_the_two_byte_count() {
    // 65,536 distinct votes: refused whole, never truncated to a
    // quorum-looking subset the caller did not choose.
    assert!(PerasCert::new(2, POINT, votes(65_536)).is_none());
}

#[test]
fn the_boundary_and_duplicates_are_unchanged() {
    // 65,535 distinct votes still construct and encode in both forms.
    let cert = PerasCert::new(2, POINT, votes(65_535)).expect("the boundary constructs");
    assert_eq!(cert.votes.len(), 65_535);
    assert!(wire::encode_peras_cert(&cert).is_some());
    assert!(wire::encode_peras_cert(&cert.to_short()).is_some());
    // Checked after dedup: 65,536 ballots with one duplicate seat are
    // the 65,535 distinct votes, not a refusal.
    let mut vs = votes(65_535);
    vs.push(vs[0].clone());
    let cert = PerasCert::new(2, POINT, vs).expect("a duplicate costs nothing");
    assert_eq!(cert.votes.len(), 65_535);
    // Empty and ordinary certificates are untouched.
    assert_eq!(PerasCert::new(2, POINT, vec![]).unwrap().votes.len(), 0);
}

#[test]
fn a_hand_assembled_oversized_certificate_is_still_the_encoders_refusal() {
    // The fields are public, so the constructor is not an invariant:
    // a hand-built oversized value is refused by the encoder exactly
    // as before, in both forms.
    let hand = PerasCert {
        round: 2,
        point: POINT,
        votes: votes(65_536),
    };
    assert_eq!(wire::encode_peras_cert(&hand), None);
    assert_eq!(wire::encode_peras_cert(&hand.to_short()), None);
}
