//! Issue #369: `GrandpaJustification::build` must not emit a justification its
//! own verifier deterministically rejects on structural
//! height/number/ancestry grounds. The builder walked parent links
//! by the precommit's *claimed* number without ever comparing a
//! fetched header's own number (or identity) to the walk, and
//! without checking where the walk landed, so a signed height lie
//! built `Some(...)` that `verify_with` rejects as `BadNumber`.
//! Builder/verifier consistency only: the verifier already refused
//! every one of these, so no forgery or safety break is claimed.
//! Distinct from issue #195 (the strict wire *decoder*, untouched)
//! and issue #353 (signing preflight under malformed weights).

use std::collections::HashMap;

use tesseract::grandpa::{
    sign_precommit, Commit, GrandpaJustification, JustificationError, Precommit, SignedPrecommit,
    SubstrateHeader, VoterSet,
};
use tesseract::hash::Hash;
use tesseract::hashkes::HashKesSecret;
use tesseract::profile::demo_chain;
use tesseract::vote::Committee;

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

/// Four voters of weight 1 (threshold 3), fresh keys per call so a
/// case never re-signs a round with a spent one-time key.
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
fn signed_height_lies_do_not_build() {
    let hs = chain(5);
    let map = by_hash(&hs);
    let target = (hs[2].hash(), 2);

    // A descendant precommit that lies about its block's height:
    // block 4 claimed as 5. The header's own number disagrees with
    // the walk (`BadNumber` in the verifier).
    let (vs, mut ks) = voters();
    let lie = signed(&vs, &mut ks, 0, hs[4].hash(), 5);
    assert!(
        GrandpaJustification::build(3, target, vec![lie], |h| map.get(h).cloned()).is_none(),
        "descendant height lie"
    );

    // The same block precommitted honestly first, then with a lie:
    // the second walk reuses the shipped headers and must still be
    // refused.
    let (vs, mut ks) = voters();
    let honest = signed(&vs, &mut ks, 0, hs[4].hash(), 4);
    let lie = signed(&vs, &mut ks, 1, hs[4].hash(), 5);
    assert!(
        GrandpaJustification::build(3, target, vec![honest, lie], |h| map.get(h).cloned())
            .is_none(),
        "height lie over already-shipped headers"
    );

    // A precommit for the target block itself at the wrong height:
    // no headers walk at all, so only the landing height can catch
    // it.
    let (vs, mut ks) = voters();
    let lie = signed(&vs, &mut ks, 0, hs[2].hash(), 3);
    assert!(
        GrandpaJustification::build(3, target, vec![lie], |h| map.get(h).cloned()).is_none(),
        "target at the wrong height"
    );
}

#[test]
fn jumping_or_wrong_headers_do_not_build() {
    let hs = chain(5);
    let target = (hs[2].hash(), 2);

    // A header whose number matches the claim but jumps: number 10
    // whose parent is the target at 2. Every header number agrees
    // with the walk; the walk just lands at 9, not 2.
    let jump = SubstrateHeader {
        parent_hash: hs[2].hash(),
        number: 10,
        state_root: [0xaa; 32],
        extrinsics_root: [3; 32],
        digest: vec![],
    };
    let mut map = by_hash(&hs);
    map.insert(jump.hash(), jump.clone());
    let (vs, mut ks) = voters();
    let pc = signed(&vs, &mut ks, 0, jump.hash(), 10);
    assert!(
        GrandpaJustification::build(3, target, vec![pc], |h| map.get(h).cloned()).is_none(),
        "header number jumps over the target height"
    );

    // The fetcher answers a sibling of the requested block: same
    // number, same parent, different hash. Number and landing
    // height both look right, but the shipped header is not the
    // block the precommit names (`BadAncestry` in the verifier,
    // which keys headers by their own hash).
    let mut sibling = hs[4].clone();
    sibling.state_root = [0xee; 32];
    let map = by_hash(&hs);
    let (vs, mut ks) = voters();
    let pc = signed(&vs, &mut ks, 0, hs[4].hash(), 4);
    let fetch = |h: &Hash| {
        if *h == hs[4].hash() {
            Some(sibling.clone())
        } else {
            map.get(h).cloned()
        }
    };
    assert!(
        GrandpaJustification::build(3, target, vec![pc], fetch).is_none(),
        "fetcher returned a different header than requested"
    );
}

#[test]
fn honest_justifications_still_build_and_verify() {
    let hs = chain(5);
    let map = by_hash(&hs);
    let target = (hs[2].hash(), 2);
    let (vs, mut ks) = voters();
    // Target itself, a descendant, and a further descendant sharing
    // headers: the ordinary shape, unchanged.
    let pcs = vec![
        signed(&vs, &mut ks, 0, hs[2].hash(), 2),
        signed(&vs, &mut ks, 1, hs[4].hash(), 4),
        signed(&vs, &mut ks, 2, hs[5].hash(), 5),
    ];
    let j = GrandpaJustification::build(3, target, pcs, |h| map.get(h).cloned()).unwrap();
    let numbers: Vec<u32> = j.votes_ancestries.iter().map(|h| h.number).collect();
    assert_eq!(numbers, vec![3, 4, 5]);
    assert_eq!(j.verify(&vs, 4, target), Ok(()));

    // The builder takes no voter set, so quorum stays the verifier's
    // call: one honest precommit still builds, and the verifier —
    // not the builder — refuses it below threshold.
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

    // The verifier itself is not weakened: a height lie assembled
    // by hand, around the builder, is still `BadNumber`.
    let (vs, mut ks) = voters();
    let hand = GrandpaJustification {
        round: 3,
        commit: Commit {
            target_hash: target.0,
            target_number: target.1,
            precommits: vec![signed(&vs, &mut ks, 0, hs[4].hash(), 5)],
        },
        votes_ancestries: vec![hs[3].clone(), hs[4].clone()],
    };
    assert_eq!(
        hand.verify(&vs, 4, target),
        Err(JustificationError::BadNumber(0))
    );
}
