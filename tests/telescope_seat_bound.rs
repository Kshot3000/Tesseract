//! Issue #372: the Telescope seat bound on the prover side. A chain
//! seat is a 2-byte wire reference, so
//! `verify_telescope_with` refuses seats past `u16::MAX` and
//! `wire::encode_telescope` returns `None` for them, but the search
//! and the prover used to emit them anyway. A committee past 65,536
//! seats is the reach: the oversized seat's vote is perfectly valid,
//! it just cannot be referenced by a Telescope chain.

use tesseract::hashkes::HashKesSecret;
use tesseract::peras::{cast_vote, PerasCommittee, PerasTelescopeCert, Point};
use tesseract::profile::demo_chain;
use tesseract::vote::{
    cast, prove_telescope, telescope_search, verify_telescope, verify_vote, Committee, ShortVote,
    TelescopeCert, TelescopeParams,
};
use tesseract::wire;

const BLOCK: [u8; 32] = [7; 32];
const ROUND: u64 = 2;

/// One bin, a one-seat chain and a final filter that (at this
/// threshold) passes: any seat the search admits certifies, so the
/// seat bound is the only thing being measured.
fn params() -> TelescopeParams {
    TelescopeParams {
        n_p: 1,
        n_f: 0,
        u: 1,
        starts: 1,
        threshold: u64::MAX,
    }
}

/// A committee of `n` seats where only the named seats hold real
/// keys; the rest are dummy hashes no vote is ever checked against,
/// so a 65,537-seat committee costs two key generations, not 65,537.
fn committee(n: usize, real: &[(u32, &HashKesSecret)]) -> Committee {
    let mut keys = vec![[0u8; 32]; n];
    for (seat, key) in real {
        keys[*seat as usize] = key.public_key();
    }
    Committee {
        keys,
        max_periods: 2,
        rounds_per_period: 8,
        scheme_id: 0x03,
    }
}

#[test]
fn an_oversized_seat_never_certifies() {
    let p = params();
    assert_eq!(
        telescope_search(&p, ROUND, &BLOCK, &[65_536]),
        (None, 0),
        "a seat past the 2-byte chain reference is not searched"
    );
    assert_eq!(telescope_search(&p, ROUND, &BLOCK, &[u32::MAX]), (None, 0));

    // The oversized seat's vote itself is valid — the committee
    // really has 65,537 seats — but no Telescope certificate can
    // reference it, in any of the prover forms.
    let mut key = HashKesSecret::generate(&[1; 32], 2, 8);
    let c = committee(65_537, &[(65_536, &key)]);
    let v = cast(&mut key, &c, 65_536, ROUND, &BLOCK).expect("the seat can vote");
    assert!(verify_vote(&c, ROUND, &BLOCK, &v));
    assert!(prove_telescope(&p, ROUND, &BLOCK, &[v]).is_none());

    let pc = PerasCommittee {
        chain: demo_chain("cardano"),
        committee: c,
        weights: vec![1; 65_537],
    };
    let point = Point {
        slot: 9,
        hash: BLOCK,
    };
    let mut key = HashKesSecret::generate(&[1; 32], 2, 8);
    let v = cast_vote(&mut key, &pc, 65_536, ROUND, &point).expect("the seat can vote");
    assert!(PerasTelescopeCert::prove(&pc, &p, ROUND, point, std::slice::from_ref(&v)).is_none());
    assert!(
        PerasTelescopeCert::prove_short(&pc, &p, ROUND, point, &[ShortVote::from(&v)]).is_none()
    );
}

#[test]
fn an_oversized_vote_does_not_poison_the_in_range_set() {
    // Filtered, not refused whole: one unreferenceable vote must not
    // cost a certificate the in-range votes can still make.
    let p = params();
    let mut k0 = HashKesSecret::generate(&[2; 32], 2, 8);
    let mut k1 = HashKesSecret::generate(&[3; 32], 2, 8);
    let c = committee(65_537, &[(0, &k0), (65_536, &k1)]);
    let votes = [
        cast(&mut k1, &c, 65_536, ROUND, &BLOCK).unwrap(),
        cast(&mut k0, &c, 0, ROUND, &BLOCK).unwrap(),
    ];
    let cert = prove_telescope(&p, ROUND, &BLOCK, &votes).expect("seat 0 certifies");
    assert_eq!(cert.chain, [0]);
    assert_eq!(cert.votes.len(), 1);
    assert!(verify_telescope(&c, &p, ROUND, &BLOCK, &cert));
    assert!(wire::encode_telescope(&cert).is_some());
}

#[test]
fn the_boundary_seat_and_hand_built_refusal_are_unchanged() {
    let p = params();
    // Seat 65,535, the last a 2-byte reference names, still
    // certifies, verifies, encodes and round-trips.
    let mut key = HashKesSecret::generate(&[4; 32], 2, 8);
    let c = committee(65_536, &[(65_535, &key)]);
    let v = cast(&mut key, &c, 65_535, ROUND, &BLOCK).unwrap();
    let cert = prove_telescope(&p, ROUND, &BLOCK, &[v]).expect("the boundary certifies");
    assert_eq!(cert.chain, [65_535]);
    assert!(verify_telescope(&c, &p, ROUND, &BLOCK, &cert));
    let bytes = wire::encode_telescope(&cert).expect("the boundary encodes");
    assert_eq!(
        wire::decode_telescope(&bytes, &p, &c).unwrap().chain,
        [65_535]
    );

    // A hand-built oversized certificate is still refused by the
    // verifier and the encoder exactly as before.
    let mut key = HashKesSecret::generate(&[5; 32], 2, 8);
    let c = committee(65_537, &[(65_536, &key)]);
    let v = cast(&mut key, &c, 65_536, ROUND, &BLOCK).unwrap();
    let hand = TelescopeCert {
        start: 0,
        chain: vec![65_536],
        votes: vec![v],
    };
    assert!(!verify_telescope(&c, &p, ROUND, &BLOCK, &hand));
    assert_eq!(wire::encode_telescope(&hand), None);
}
