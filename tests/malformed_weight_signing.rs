//! Issue #353: a weighted-committee signing wrapper must refuse a
//! malformed committee before touching the forward-only hash-KES
//! key. Issue #290 made the Peras and GRANDPA verifiers fail closed
//! on weights that are not one per seat, total zero, or overflow
//! `u64`, but `peras::cast_vote` and `grandpa::sign_precommit` still
//! forwarded straight to `vote::cast`: a later-period call returned
//! a vote no certificate verifier would accept while evolving away
//! every earlier period. The same non-destructive-refusal contract
//! issues #341 and #349 established for the seat and the key, one
//! field over.

use tesseract::grandpa::{sign_precommit, Precommit, VoterSet};
use tesseract::hashkes::HashKesSecret;
use tesseract::peras::{cast_vote, PerasCommittee, Point};
use tesseract::profile::demo_chain;
use tesseract::vote::{verify_vote, Committee};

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

/// Every shape `checked_total_weight` refuses for two seats:
/// truncated, extra, zero total, and an overflowing sum.
fn malformed() -> Vec<Vec<u64>> {
    vec![vec![1], vec![1, 1, 1], vec![0, 0], vec![u64::MAX, 1]]
}

#[test]
fn peras_malformed_weights_keep_the_key() {
    let (c, mut ks) = committee(2);
    let p = Point { slot: 10, hash: B };
    for weights in malformed() {
        let pc = PerasCommittee {
            chain: demo_chain("cardano"),
            committee: c.clone(),
            weights,
        };
        // Round 20 is period 2: pre-fix this returned Some and
        // erased periods 0-1.
        assert!(cast_vote(&mut ks[0], &pc, 0, 20, &p).is_none());
        assert_eq!(ks[0].period(), 0);
    }
    // An individual zero weight is well-formed (a seat can hold no
    // stake), and the earlier round the refusals skipped still
    // casts and verifies.
    let pc = PerasCommittee {
        chain: demo_chain("cardano"),
        committee: c,
        weights: vec![0, 1],
    };
    let v = cast_vote(&mut ks[0], &pc, 0, 3, &p).unwrap();
    assert!(verify_vote(
        &pc.committee,
        3,
        &tesseract::peras::vote_point(&pc.chain, 3, &p),
        &v
    ));
}

#[test]
fn grandpa_malformed_weights_keep_the_key() {
    let (c, mut ks) = committee(2);
    let p = Precommit {
        target_hash: B,
        target_number: 5,
    };
    for weights in malformed() {
        let voters = VoterSet {
            chain: demo_chain("midnight"),
            set_id: 1,
            committee: c.clone(),
            weights,
        };
        assert!(sign_precommit(&mut ks[0], &voters, 0, 20, p).is_none());
        assert_eq!(ks[0].period(), 0);
    }
    let voters = VoterSet {
        chain: demo_chain("midnight"),
        set_id: 1,
        committee: c,
        weights: vec![0, 1],
    };
    let signed = sign_precommit(&mut ks[0], &voters, 0, 3, p).unwrap();
    assert!(verify_vote(
        &voters.committee,
        3,
        &tesseract::grandpa::precommit_point(&voters.chain, voters.set_id, &p),
        &signed.vote
    ));
}
