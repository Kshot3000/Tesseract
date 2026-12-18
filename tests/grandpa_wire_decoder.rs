//! Issue #195: the strict wire decoder for GRANDPA justifications, the
//! one peer-message form SPEC §6a named as undecoded. The layout is the
//! one `GrandpaJustification::encoded_len` states (round, set id,
//! target, counted precommits, counted length-prefixed ancestry
//! headers); the model checkpoint is on the issue. A valid form
//! round-trips and verifies end to end from bytes; malformed fixtures
//! are refused at decode, or — for a padded ancestry, which is
//! structurally well-formed — at `verify_with`, as modelled.

use std::collections::HashMap;

use tesseract::grandpa::{
    sign_precommit, DigestItem, GrandpaJustification, JustificationError, Precommit,
    SignedPrecommit, SubstrateHeader, VoterSet,
};
use tesseract::hash::Hash;
use tesseract::hashkes::HashKesSecret;
use tesseract::profile::{demo_chain, vote_key_seed, Protocol};
use tesseract::vote::{anchor_for, AnchorBook, Ballot, Committee};
use tesseract::wire::{
    decode_grandpa_justification, decode_grandpa_justification_short, encode_grandpa_justification,
    WireError,
};

const CAP: usize = 1 << 20;

/// A Midnight-shaped chain: genesis then blocks 1..=n (the fixture
/// shape of `grandpa.rs`'s own tests).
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
            digest: vec![
                DigestItem::PreRuntime(*b"aura", (u64::from(i) * 2).to_le_bytes().to_vec()),
                DigestItem::Seal(*b"aura", vec![9; 64]),
            ],
        });
    }
    v
}

fn voters(n: usize, set_id: u64) -> (VoterSet, Vec<HashKesSecret>) {
    let chain = demo_chain("midnight");
    let keys: Vec<HashKesSecret> = (0..n)
        .map(|i| {
            let master = [i as u8 + 1; 32];
            HashKesSecret::generate(
                &vote_key_seed(&master, &chain, Protocol::MidnightPrecommit, set_id),
                2,
                8,
            )
        })
        .collect();
    let committee = Committee {
        keys: keys.iter().map(|k| k.public_key()).collect(),
        max_periods: 2,
        rounds_per_period: 8,
        scheme_id: 3,
    };
    (
        VoterSet {
            chain,
            set_id,
            committee,
            weights: vec![1; n],
        },
        keys,
    )
}

/// 7 voters (threshold 5), set 4, round 3. Voters 0..5 precommit to
/// blocks 2, 4, 4, 5, 5 with the commit targeting block 2 — the
/// `grandpa.rs` fixture, so the wire form carries blocks 3, 4, 5 as
/// ancestries.
fn setup() -> (
    VoterSet,
    Vec<HashKesSecret>,
    Vec<SubstrateHeader>,
    GrandpaJustification<SubstrateHeader>,
) {
    let (vs, mut keys) = voters(7, 4);
    let hs = chain(6);
    let at = |i: usize| Precommit {
        target_hash: hs[i].hash(),
        target_number: i as u64,
    };
    let pcs: Vec<SignedPrecommit> = [2usize, 4, 4, 5, 5]
        .iter()
        .enumerate()
        .map(|(a, &b)| sign_precommit(&mut keys[a], &vs, a as u32, 3, at(b)).unwrap())
        .collect();
    let by_hash: HashMap<Hash, SubstrateHeader> =
        hs.iter().map(|h| (h.hash(), h.clone())).collect();
    let j = GrandpaJustification::build(3, (hs[2].hash(), 2), pcs, |h| by_hash.get(h).cloned())
        .unwrap();
    (vs, keys, hs, j)
}

/// The byte offset of the ancestry section (its 4-byte count) in the
/// encoding of `j`, and each ancestry entry's total length there.
fn ancestry_layout(j: &GrandpaJustification<SubstrateHeader>) -> (usize, Vec<usize>) {
    let lens: Vec<usize> = j
        .votes_ancestries
        .iter()
        .map(|h| 4 + h.encode().len())
        .collect();
    let total: usize = 4 + lens.iter().sum::<usize>();
    (j.encoded_len() - total, lens)
}

#[test]
fn full_justification_round_trips_and_verifies_from_bytes() {
    let (vs, _, hs, j) = setup();
    let bytes = encode_grandpa_justification(&j, 4).expect("encodable");
    assert_eq!(bytes.len(), j.encoded_len());
    let (set_id, back) = decode_grandpa_justification(&bytes, &vs.committee, CAP).unwrap();
    assert_eq!(set_id, 4);
    assert_eq!(back.round, 3);
    assert_eq!(back.commit.target_hash, hs[2].hash());
    assert_eq!(back.commit.target_number, 2);
    assert_eq!(back.commit.precommits.len(), 5);
    assert_eq!(back.votes_ancestries.len(), 3);
    for (a, b) in j.commit.precommits.iter().zip(&back.commit.precommits) {
        assert_eq!(a.vote.seat(), b.vote.seat());
        assert_eq!(a.precommit.target_hash, b.precommit.target_hash);
        assert_eq!(a.precommit.target_number, b.precommit.target_number);
    }
    // Byte-identical re-encoding, and the decoded value verifies.
    assert_eq!(encode_grandpa_justification(&back, 4).unwrap(), bytes);
    assert_eq!(back.verify(&vs, 4, (hs[2].hash(), 2)), Ok(()));
}

#[test]
fn short_justification_round_trips_and_verifies_from_bytes() {
    let (vs, mut keys, hs, j) = setup();
    let mut book = AnchorBook::default();
    for (i, k) in keys.iter_mut().enumerate() {
        let a = anchor_for(k, &vs.committee, 3).unwrap();
        book.register(&vs.committee, i as u32, a).unwrap();
    }
    let s = j.to_short();
    let bytes = encode_grandpa_justification(&s, 4).expect("encodable");
    assert_eq!(bytes.len(), s.encoded_len());
    let (set_id, back) = decode_grandpa_justification_short(&bytes, &vs.committee, CAP).unwrap();
    assert_eq!(set_id, 4);
    assert_eq!(encode_grandpa_justification(&back, 4).unwrap(), bytes);
    assert_eq!(back.verify_short(&vs, &book, 4, (hs[2].hash(), 2)), Ok(()));
}

#[test]
fn truncations_trailing_bytes_and_the_caller_cap_are_refused() {
    let (vs, _, _, j) = setup();
    let bytes = encode_grandpa_justification(&j, 4).unwrap();
    for n in 0..bytes.len() {
        assert!(
            decode_grandpa_justification(&bytes[..n], &vs.committee, CAP).is_err(),
            "prefix {n} decoded"
        );
    }
    let mut padded = bytes.clone();
    padded.push(0);
    assert_eq!(
        decode_grandpa_justification(&padded, &vs.committee, CAP).unwrap_err(),
        WireError::TrailingBytes
    );
    assert_eq!(
        decode_grandpa_justification(&bytes, &vs.committee, bytes.len() - 1).unwrap_err(),
        WireError::TooLarge
    );
}

#[test]
fn counts_past_what_can_verify_or_is_present_are_refused() {
    let (vs, _, _, j) = setup();
    let bytes = encode_grandpa_justification(&j, 4).unwrap();
    // Precommit count is the u32 at offset 8 + 8 + 36; 8 precommits
    // from a 7-seat committee can never verify (one seat twice).
    let mut many = bytes.clone();
    many[52..56].copy_from_slice(&8u32.to_le_bytes());
    assert_eq!(
        decode_grandpa_justification(&many, &vs.committee, CAP).unwrap_err(),
        WireError::OutOfRange("grandpa precommit count")
    );
    // An ancestry count the bytes cannot carry.
    let (start, _) = ancestry_layout(&j);
    let mut many = bytes.clone();
    many[start..start + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(
        decode_grandpa_justification(&many, &vs.committee, CAP).unwrap_err(),
        WireError::Truncated
    );
    // An ancestry length past the bytes left.
    let mut long = bytes.clone();
    long[start + 4..start + 8].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(
        decode_grandpa_justification(&long, &vs.committee, CAP).unwrap_err(),
        WireError::Truncated
    );
}

#[test]
fn duplicate_voter_and_unordered_ancestries_are_refused_at_decode() {
    let (vs, _, _, j) = setup();
    let bytes = encode_grandpa_justification(&j, 4).unwrap();
    // Patch the second precommit's seat (after its 36-byte target
    // prefix) to the first precommit's seat.
    let vote_len = j.commit.precommits[0].vote.wire_len();
    let seat_at = 8 + 8 + 36 + 4 + (36 + vote_len) + 36;
    let mut dup = bytes.clone();
    dup[seat_at..seat_at + 4].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(
        decode_grandpa_justification(&dup, &vs.committee, CAP).unwrap_err(),
        WireError::NotCanonical("grandpa precommit voters")
    );
    // Swap the first two ancestry entries: heights 3 and 4 trade
    // places, out of the order `build` emits.
    let (start, lens) = ancestry_layout(&j);
    let mut swapped = bytes[..start + 4].to_vec();
    swapped.extend_from_slice(&bytes[start + 4 + lens[0]..start + 4 + lens[0] + lens[1]]);
    swapped.extend_from_slice(&bytes[start + 4..start + 4 + lens[0]]);
    swapped.extend_from_slice(&bytes[start + 4 + lens[0] + lens[1]..]);
    assert_eq!(
        decode_grandpa_justification(&swapped, &vs.committee, CAP).unwrap_err(),
        WireError::NotCanonical("grandpa ancestry headers")
    );
    // Repeat the first ancestry entry (count 3 -> 4).
    let mut repeated = bytes[..start].to_vec();
    repeated.extend_from_slice(&4u32.to_le_bytes());
    repeated.extend_from_slice(&bytes[start + 4..start + 4 + lens[0]]);
    repeated.extend_from_slice(&bytes[start + 4..]);
    assert_eq!(
        decode_grandpa_justification(&repeated, &vs.committee, CAP).unwrap_err(),
        WireError::NotCanonical("grandpa ancestry headers")
    );
}

#[test]
fn padded_ancestry_decodes_and_is_refused_by_the_verifier() {
    let (vs, _, hs, j) = setup();
    let bytes = encode_grandpa_justification(&j, 4).unwrap();
    // Block 6's header appended in order: structurally well-formed,
    // but no precommit's walk uses it.
    let (start, _) = ancestry_layout(&j);
    let extra = hs[6].encode();
    let mut padded = bytes[..start].to_vec();
    padded.extend_from_slice(&4u32.to_le_bytes());
    padded.extend_from_slice(&bytes[start + 4..]);
    padded.extend_from_slice(&(extra.len() as u32).to_le_bytes());
    padded.extend_from_slice(&extra);
    let (_, back) = decode_grandpa_justification(&padded, &vs.committee, CAP).unwrap();
    assert_eq!(
        back.verify(&vs, 4, (hs[2].hash(), 2)),
        Err(JustificationError::UnusedHeaders)
    );
}

/// Issue #511: every byte of both wire forms under masks
/// `0x01`/`0x80`/`0xff`, through the real decoders and verifiers. A
/// mutation counts as accepted only if it decodes, re-encodes to
/// exactly its own mutated bytes, and verifies under the wire's set
/// id against the caller's expected target. The model (every field
/// bound; predicted accepted = 0) is checkpointed on the issue.
#[test]
fn no_mutated_grandpa_justification_is_accepted() {
    const MASKS: [u8; 3] = [0x01, 0x80, 0xff];
    let (vs, mut keys, hs, j) = setup();
    let target = (hs[2].hash(), 2);
    let full = encode_grandpa_justification(&j, 4).unwrap();
    let (mut mutations, mut decoded) = (0usize, 0usize);
    for pos in 0..full.len() {
        for mask in MASKS {
            let mut m = full.clone();
            m[pos] ^= mask;
            mutations += 1;
            if let Ok((set_id, back)) = decode_grandpa_justification(&m, &vs.committee, CAP) {
                decoded += 1;
                assert_eq!(
                    encode_grandpa_justification(&back, set_id).unwrap(),
                    m,
                    "full form decoded non-canonically at byte {pos} mask {mask:#04x}"
                );
                assert!(
                    back.verify(&vs, set_id, target).is_err(),
                    "full form mutation accepted at byte {pos} mask {mask:#04x}"
                );
            }
        }
    }
    // The fixture and counts SPEC §6a quotes for issue #511, pinned so
    // a fixture change cannot leave the claim describing a different
    // sweep. `mutations` counts every byte x mask call, `decoded`
    // those that reached the verifier.
    assert_eq!(full.len(), 6_881);
    assert_eq!((mutations, decoded), (20_643, 20_295));
    // The short form of the same justification, against the period
    // anchors registered from the same keys.
    let mut book = AnchorBook::default();
    for (i, k) in keys.iter_mut().enumerate() {
        let a = anchor_for(k, &vs.committee, 3).unwrap();
        book.register(&vs.committee, i as u32, a).unwrap();
    }
    let short = encode_grandpa_justification(&j.to_short(), 4).unwrap();
    let (mut s_mutations, mut s_decoded) = (0usize, 0usize);
    for pos in 0..short.len() {
        for mask in MASKS {
            let mut m = short.clone();
            m[pos] ^= mask;
            s_mutations += 1;
            if let Ok((set_id, back)) = decode_grandpa_justification_short(&m, &vs.committee, CAP) {
                s_decoded += 1;
                assert_eq!(
                    encode_grandpa_justification(&back, set_id).unwrap(),
                    m,
                    "short form decoded non-canonically at byte {pos} mask {mask:#04x}"
                );
                assert!(
                    back.verify_short(&vs, &book, set_id, target).is_err(),
                    "short form mutation accepted at byte {pos} mask {mask:#04x}"
                );
            }
        }
    }
    assert_eq!(short.len(), 3_871);
    assert_eq!((s_mutations, s_decoded), (11_613, 11_405));
}

#[test]
fn encoder_refuses_what_the_layout_cannot_carry() {
    let (_, _, _, j) = setup();
    // A commit target number past the 4-byte field.
    let mut wide = j.clone();
    wide.commit.target_number = u64::from(u32::MAX) + 1;
    assert_eq!(encode_grandpa_justification(&wide, 4), None);
    // One seat twice.
    let mut dup = j.clone();
    dup.commit.precommits.push(dup.commit.precommits[0].clone());
    assert_eq!(encode_grandpa_justification(&dup, 4), None);
    // Ancestries out of `build`'s order.
    let mut unsorted = j.clone();
    unsorted.votes_ancestries.reverse();
    assert_eq!(encode_grandpa_justification(&unsorted, 4), None);
}
