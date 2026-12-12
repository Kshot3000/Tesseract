//! Issue #341: casting for a seat the committee does not have must
//! refuse before touching the key. `vote::cast` used to evolve the
//! forward-only hash-KES key and sign anyway, returning a vote every
//! verifier refuses — so a stale committee or an off-by-one seat
//! irreversibly spent the honest key's one-time key for the round,
//! and a round in a later period erased every earlier period too.
//! The same non-destructive-refusal contract issue #329 established
//! for `evolve_to`, one layer up; Peras and GRANDPA forward the
//! seat/authority through `cast`, so they are pinned here too.

use tesseract::grandpa::{sign_precommit, Precommit, VoterSet};
use tesseract::hashkes::HashKesSecret;
use tesseract::peras::{cast_vote, PerasCommittee, Point};
use tesseract::profile::demo_chain;
use tesseract::vote::{cast, verify_vote, Committee};

const B: [u8; 32] = [7; 32];

fn committee(n: usize) -> (Committee, Vec<HashKesSecret>) {
    let keys: Vec<HashKesSecret> = (0..n)
        .map(|i| {
            let mut seed = [0u8; 32];
            seed[..8].copy_from_slice(&(i as u64).to_le_bytes());
            HashKesSecret::generate(&seed, 4, 8)
        })
        .collect();
    let c = Committee {
        keys: keys.iter().map(HashKesSecret::public_key).collect(),
        max_periods: 4,
        rounds_per_period: 8,
        scheme_id: 0x03,
    };
    (c, keys)
}

#[test]
fn unknown_seat_refusal_keeps_the_round_and_the_period() {
    let (c, mut ks) = committee(2);
    // Exactly one past the last seat, and far past it: both refused.
    assert!(cast(&mut ks[0], &c, 2, 3, &B).is_none());
    assert!(cast(&mut ks[0], &c, u32::MAX, 3, &B).is_none());
    // An unknown seat in a later period must not evolve the key
    // either: period 0 is still there afterwards.
    assert!(cast(&mut ks[0], &c, 2, 20, &B).is_none());
    assert_eq!(ks[0].period(), 0);
    // The round the refusals named still casts and verifies, and the
    // last real seat is unaffected.
    let v = cast(&mut ks[0], &c, 0, 3, &B).unwrap();
    assert!(verify_vote(&c, 3, &B, &v));
    let last = cast(&mut ks[1], &c, 1, 3, &B).unwrap();
    assert!(verify_vote(&c, 3, &B, &last));
}

#[test]
fn peras_unknown_seat_refusal_keeps_the_key() {
    let (c, mut ks) = committee(2);
    let pc = PerasCommittee {
        chain: demo_chain("cardano"),
        committee: c,
        weights: vec![1, 1],
    };
    let p = Point { slot: 10, hash: B };
    assert!(cast_vote(&mut ks[0], &pc, 2, 20, &p).is_none());
    assert_eq!(ks[0].period(), 0);
    let v = cast_vote(&mut ks[0], &pc, 0, 3, &p).unwrap();
    assert!(verify_vote(
        &pc.committee,
        3,
        &tesseract::peras::vote_point(&pc.chain, 3, &p),
        &v
    ));
}

#[test]
fn grandpa_unknown_authority_refusal_keeps_the_key() {
    let (c, mut ks) = committee(2);
    let voters = VoterSet {
        chain: demo_chain("midnight"),
        set_id: 1,
        committee: c,
        weights: vec![1, 1],
    };
    let p = Precommit {
        target_hash: B,
        target_number: 5,
    };
    assert!(sign_precommit(&mut ks[0], &voters, 2, 20, p).is_none());
    assert_eq!(ks[0].period(), 0);
    let signed = sign_precommit(&mut ks[0], &voters, 0, 3, p).unwrap();
    assert!(verify_vote(
        &voters.committee,
        3,
        &tesseract::grandpa::precommit_point(&voters.chain, voters.set_id, &p),
        &signed.vote
    ));
}
