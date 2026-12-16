//! Issue #425: `GrandpaJustification::build` must not emit a justification carrying
//! one ballot seat twice. The builder checks ancestry and height
//! (issue #369) but took the precommit list as handed to it, so an
//! identical duplicate, or two valid precommits from a cloned key for
//! different descendants, built `Some(...)` that `verify_with` can
//! never accept under any voter set (an earlier error may return
//! first; otherwise a known repeated seat is `DuplicateVoter` at
//! its second occurrence, an unknown one `UnknownVoter` at its
//! first). Builder/verifier consistency only: the
//! verifier already refused every one of these, so no forgery or
//! safety break is claimed.
//!
//! Refused whole, not deduplicated — a contract choice, not a
//! technical necessity. Other producers do dedupe: the same-point
//! ones (`PerasCert::new`, ALBA, plain Telescope), whose ballots are
//! interchangeable, and generic `prove_telescope` even for
//! descendant `Support` ballots, keeping the earliest input ballot
//! for a seat. GRANDPA's module doc instead puts dropping a
//! duplicate on the producer, this builder is no vote collector,
//! and since issue #369 it refuses a structurally invalid list
//! whole rather than selecting a subset; silently keeping one of a
//! cloned key's precommits would hide that the list was invalid.

use std::collections::HashMap;

use tesseract::grandpa::{
    sign_precommit, Commit, GrandpaJustification, JustificationError, Precommit, SignedPrecommit,
    SubstrateHeader, VoterSet,
};
use tesseract::hash::Hash;
use tesseract::hashkes::HashKesSecret;
use tesseract::profile::demo_chain;
use tesseract::vote::{Committee, ShortVote};

fn chain(n: u32) -> Vec<SubstrateHeader> {
    let mut v = vec![SubstrateHeader {
        parent_hash: [0; 32],
        number: 0,
        state_root: [1; 32],
        extrinsics_root: [2; 32],
        digest: vec![],
    }];
    for i in 1..=n {
        let parent = v.last().unwrap().hash();
        v.push(SubstrateHeader {
            parent_hash: parent,
            number: i,
            state_root: [i as u8; 32],
            extrinsics_root: [3; 32],
            digest: vec![],
        });
    }
    v
}

/// Four voters of weight 1 (threshold 3). The seeds are fixed, so a
/// second call hands back the same keys again — the cloned key a
/// distinct duplicate means here, since a held one-time key refuses a
/// second precommit in a round.
fn voters() -> (VoterSet, Vec<HashKesSecret>) {
    let keys: Vec<HashKesSecret> = (0..4)
        .map(|i| {
            let mut seed = [0u8; 32];
            seed[..8].copy_from_slice(&(i as u64).to_le_bytes());
            HashKesSecret::generate(&seed, 2, 8)
        })
        .collect();
    let vs = VoterSet {
        chain: demo_chain("midnight"),
        set_id: 4,
        committee: Committee {
            keys: keys.iter().map(HashKesSecret::public_key).collect(),
            max_periods: 2,
            rounds_per_period: 8,
            scheme_id: 0x03,
        },
        weights: vec![1; 4],
    };
    (vs, keys)
}

fn signed(
    vs: &VoterSet,
    keys: &mut [HashKesSecret],
    seat: usize,
    hash: Hash,
    number: u64,
) -> SignedPrecommit {
    sign_precommit(
        &mut keys[seat],
        vs,
        seat as u32,
        3,
        Precommit {
            target_hash: hash,
            target_number: number,
        },
    )
    .unwrap()
}

fn by_hash(hs: &[SubstrateHeader]) -> HashMap<Hash, SubstrateHeader> {
    hs.iter().map(|h| (h.hash(), h.clone())).collect()
}

#[test]
fn duplicate_seats_do_not_build() {
    let hs = chain(5);
    let map = by_hash(&hs);
    let target = (hs[2].hash(), 2);

    // The identical precommit twice, beside enough honest seats that
    // quorum is not what refuses it.
    let (vs, mut ks) = voters();
    let pc = signed(&vs, &mut ks, 0, hs[4].hash(), 4);
    let pcs = vec![
        pc.clone(),
        signed(&vs, &mut ks, 1, hs[4].hash(), 4),
        signed(&vs, &mut ks, 2, hs[5].hash(), 5),
        pc,
    ];
    let identical = GrandpaJustification::build(3, target, pcs, |h| map.get(h).cloned()).is_none();

    // A cloned key precommitting two different descendants in the
    // same round. Both signatures are valid and both blocks descend
    // from the target, so ancestry and height have nothing to say;
    // only the repeated seat does.
    let (vs, mut ks) = voters();
    let (_, mut cloned) = voters();
    let pcs = vec![
        signed(&vs, &mut ks, 0, hs[4].hash(), 4),
        signed(&vs, &mut ks, 1, hs[4].hash(), 4),
        signed(&vs, &mut ks, 2, hs[5].hash(), 5),
        signed(&vs, &mut cloned, 0, hs[5].hash(), 5),
    ];
    let equivocating =
        GrandpaJustification::build(3, target, pcs, |h| map.get(h).cloned()).is_none();

    // The generic builder's short form: `Ballot::seat` is the same
    // seat, so a duplicate short precommit is refused the same way.
    let (vs, mut ks) = voters();
    let short = |p: &SignedPrecommit| SignedPrecommit {
        precommit: p.precommit,
        vote: ShortVote::from(&p.vote),
    };
    let pc = signed(&vs, &mut ks, 0, hs[4].hash(), 4);
    let pcs = vec![
        short(&pc),
        short(&signed(&vs, &mut ks, 1, hs[4].hash(), 4)),
        short(&pc),
    ];
    let short = GrandpaJustification::build(3, target, pcs, |h| map.get(h).cloned()).is_none();
    assert_eq!(
        (identical, equivocating, short),
        (true, true, true),
        "identical / same seat, different valid descendants / short precommits"
    );
}

#[test]
fn distinct_seats_and_quorum_semantics_are_unchanged() {
    let hs = chain(5);
    let map = by_hash(&hs);
    let target = (hs[2].hash(), 2);

    // Distinct seats, two of them for the same block: the ordinary
    // shape, unchanged.
    let (vs, mut ks) = voters();
    let pcs = vec![
        signed(&vs, &mut ks, 0, hs[4].hash(), 4),
        signed(&vs, &mut ks, 1, hs[4].hash(), 4),
        signed(&vs, &mut ks, 2, hs[5].hash(), 5),
    ];
    let j = GrandpaJustification::build(3, target, pcs, |h| map.get(h).cloned()).unwrap();
    assert_eq!(j.verify(&vs, 4, target), Ok(()));

    // The builder takes no voter set, so quorum stays the verifier's
    // call: one honest precommit, and none at all, still build, and
    // the verifier — not the builder — refuses both below threshold.
    let (vs, mut ks) = voters();
    let one = signed(&vs, &mut ks, 0, hs[4].hash(), 4);
    let j = GrandpaJustification::build(3, target, vec![one], |h| map.get(h).cloned()).unwrap();
    assert_eq!(
        j.verify(&vs, 4, target),
        Err(JustificationError::BelowThreshold {
            weight: 1,
            threshold: 3
        })
    );
    let j =
        GrandpaJustification::<SubstrateHeader>::build(3, target, vec![], |h| map.get(h).cloned())
            .unwrap();
    assert_eq!(
        j.verify(&vs, 4, target),
        Err(JustificationError::BelowThreshold {
            weight: 0,
            threshold: 3
        })
    );

    // The verifier itself is not weakened: a duplicate seat assembled
    // by hand, around the builder (the fields are public, and
    // `to_short` carries a hand-assembled value as held), is still
    // `DuplicateVoter`.
    let (vs, mut ks) = voters();
    let pc = signed(&vs, &mut ks, 0, hs[4].hash(), 4);
    let hand = GrandpaJustification {
        round: 3,
        commit: Commit {
            target_hash: target.0,
            target_number: target.1,
            precommits: vec![pc.clone(), pc],
        },
        votes_ancestries: vec![hs[3].clone(), hs[4].clone()],
    };
    assert_eq!(
        hand.verify(&vs, 4, target),
        Err(JustificationError::DuplicateVoter(0))
    );
}
