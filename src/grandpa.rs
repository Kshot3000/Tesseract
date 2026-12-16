//! Midnight profile: post-quantum GRANDPA justifications (SPEC §9).
//!
//! Midnight finalizes with GRANDPA. A block's finality proof is a
//! *justification*: the round, a commit (target block and the authorities'
//! signed precommits), and `votes_ancestries`, the headers that let a
//! verifier without the chain check that each precommit's block descends
//! from the target. Today the precommits are Ed25519 signatures, which a
//! quantum computer can forge, and forged precommits finalize anything.
//!
//! [`GrandpaJustification`] keeps GRANDPA's structure and verification rules
//! and swaps the signatures for hash-KES votes (`vote.rs`), full or short.
//! Each precommit is bound to Midnight's chain id, the authority set id and
//! the round (`profile.rs`), as GRANDPA's signed message is.
//! [`GrandpaJustification::verify_with`] follows Substrate's
//! `GrandpaJustification::verify_with_voter_set` (sc-consensus-grandpa) and
//! finality-grandpa's `validate_commit`:
//!
//! 1. the authority set id matches, and the commit target is the block being
//!    finalized;
//! 2. every precommit is from a voter in the set, at most once, and its
//!    signature verifies;
//! 3. every precommit's block is the target or descends from it through the
//!    shipped headers, whose heights must step down by one and match the
//!    precommit's claimed height;
//! 4. the precommits' weight reaches the supermajority threshold,
//!    `total - (total - 1) / 3`;
//! 5. every shipped header is used, and none twice: Substrate rejects
//!    "unused headers" so a justification cannot be padded.
//!
//! Two deliberate differences from Substrate: a voter appearing twice is
//! rejected (Substrate counts an equivocator's weight; here the hash-KES
//! one-time key already refuses a second precommit in a round, so a
//! second distinct precommit means a cloned key — the identical
//! precommit twice may only be duplicate collection — and the
//! producer can drop either; the builder refuses a list that still
//! carries one, issue #425), and the
//! ancestry walk starts from the commit target rather than the lowest
//! precommit (they coincide for the commits GRANDPA produces).
//!
//! [`SubstrateHeader`] is Substrate's header layout (parent hash, compact
//! block number, state root, extrinsics root, digest), SCALE-encoded and
//! hashed with BLAKE2b-256 as Substrate does, so ancestries are Midnight-shaped
//! headers. It has not been checked against headers from a running Midnight
//! node.
//!
//! PROTOTYPE: not audited, and not Midnight's code. Prevotes, catch-up and
//! authority-set changes are outside this module.

use std::collections::{HashMap, HashSet};

use blake2::digest::consts::U32;
use blake2::{Blake2b, Digest};

use crate::hash::Hash;
use crate::justification::AncestryHeader;
use crate::profile::{bind, ChainId, Protocol};
use crate::vote::{self, AnchorBook, Ballot, Committee, ShortVote, Vote};

// ------------------------------------------------------- Substrate header

/// A Substrate digest item. Only the variants a Midnight header carries in
/// practice are modelled (AURA pre-runtime slot, consensus logs, the seal).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DigestItem {
    PreRuntime([u8; 4], Vec<u8>),
    Consensus([u8; 4], Vec<u8>),
    Seal([u8; 4], Vec<u8>),
    Other(Vec<u8>),
}

/// Substrate's header: what GRANDPA's `votes_ancestries` carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubstrateHeader {
    pub parent_hash: Hash,
    pub number: u32,
    pub state_root: Hash,
    pub extrinsics_root: Hash,
    pub digest: Vec<DigestItem>,
}

/// SCALE compact encoding of an unsigned integer.
pub fn scale_compact(n: u64, out: &mut Vec<u8>) {
    if n < 1 << 6 {
        out.push((n as u8) << 2);
    } else if n < 1 << 14 {
        out.extend_from_slice(&(((n as u16) << 2) | 1).to_le_bytes());
    } else if n < 1 << 30 {
        out.extend_from_slice(&(((n as u32) << 2) | 2).to_le_bytes());
    } else {
        let bytes = n.to_le_bytes();
        let len = 8 - (n.leading_zeros() / 8) as usize;
        out.push((((len - 4) as u8) << 2) | 3);
        out.extend_from_slice(&bytes[..len]);
    }
}

fn scale_bytes(b: &[u8], out: &mut Vec<u8>) {
    scale_compact(b.len() as u64, out);
    out.extend_from_slice(b);
}

impl DigestItem {
    fn encode(&self, out: &mut Vec<u8>) {
        match self {
            DigestItem::Other(b) => {
                out.push(0);
                scale_bytes(b, out);
            }
            DigestItem::Consensus(id, b)
            | DigestItem::Seal(id, b)
            | DigestItem::PreRuntime(id, b) => {
                out.push(match self {
                    DigestItem::Consensus(..) => 4,
                    DigestItem::Seal(..) => 5,
                    _ => 6,
                });
                out.extend_from_slice(id);
                scale_bytes(b, out);
            }
        }
    }
}

/// Substrate's `blake2_256`.
pub fn blake2_256(data: &[u8]) -> Hash {
    Blake2b::<U32>::digest(data).into()
}

impl SubstrateHeader {
    /// SCALE encoding, field order as in `sp_runtime::generic::Header`.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(128);
        out.extend_from_slice(&self.parent_hash);
        scale_compact(u64::from(self.number), &mut out);
        out.extend_from_slice(&self.state_root);
        out.extend_from_slice(&self.extrinsics_root);
        scale_compact(self.digest.len() as u64, &mut out);
        for d in &self.digest {
            d.encode(&mut out);
        }
        out
    }

    /// The block hash: BLAKE2b-256 of the encoded header, seal included.
    pub fn hash(&self) -> Hash {
        blake2_256(&self.encode())
    }
}

impl AncestryHeader for SubstrateHeader {
    fn id(&self) -> Hash {
        self.hash()
    }
    fn parent(&self) -> Hash {
        self.parent_hash
    }
    fn number(&self) -> u64 {
        u64::from(self.number)
    }
    fn wire_len(&self) -> usize {
        self.encode().len()
    }
}

// ------------------------------------------------------------ justification

/// What a precommit votes for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Precommit {
    pub target_hash: Hash,
    pub target_number: u64,
}

/// A precommit and its post-quantum signature. The ballot's seat is the
/// authority's index in the voter set.
#[derive(Clone, Debug)]
pub struct SignedPrecommit<V = Vote> {
    pub precommit: Precommit,
    pub vote: V,
}

#[derive(Clone, Debug)]
pub struct Commit<V = Vote> {
    pub target_hash: Hash,
    pub target_number: u64,
    pub precommits: Vec<SignedPrecommit<V>>,
}

#[derive(Clone, Debug)]
pub struct GrandpaJustification<H, V = Vote> {
    pub round: u64,
    pub commit: Commit<V>,
    pub votes_ancestries: Vec<H>,
}

/// One authority set: hash-KES vote keys (one seat per authority, keyed per
/// set id, `profile::vote_key_seed`) and their voting weights.
#[derive(Clone, Debug)]
pub struct VoterSet {
    pub chain: ChainId,
    pub set_id: u64,
    pub committee: Committee,
    pub weights: Vec<u64>,
}

impl VoterSet {
    /// Saturating sum, for reporting; the verifier uses the checked
    /// total and refuses a malformed set outright (issue #290).
    pub fn total_weight(&self) -> u64 {
        self.weights.iter().fold(0u64, |a, w| a.saturating_add(*w))
    }

    /// finality-grandpa's supermajority threshold.
    pub fn threshold(&self) -> u64 {
        let t = self.total_weight();
        t - t.saturating_sub(1) / 3
    }
}

/// What a precommit's hash-KES vote signs (`vote::cast` adds the round).
pub fn precommit_point(chain: &ChainId, set_id: u64, p: &Precommit) -> Hash {
    bind(
        chain,
        Protocol::MidnightPrecommit,
        &[
            &set_id.to_le_bytes(),
            &p.target_hash,
            &p.target_number.to_le_bytes(),
        ],
    )
}

/// Sign a precommit with the authority's precommit key for this set.
/// A malformed voter set (see `vote::checked_total_weight`) is
/// refused before the key is touched (issue #353): the justification
/// verifier rejects it as `BadCommittee`, so signing under it would
/// spend the forward-only one-time key on a precommit that can never
/// justify.
pub fn sign_precommit(
    key: &mut crate::hashkes::HashKesSecret,
    voters: &VoterSet,
    authority: u32,
    round: u64,
    p: Precommit,
) -> Option<SignedPrecommit> {
    vote::checked_total_weight(&voters.weights, voters.committee.seats())?;
    let point = precommit_point(&voters.chain, voters.set_id, &p);
    Some(SignedPrecommit {
        precommit: p,
        vote: vote::cast(key, &voters.committee, authority, round, &point)?,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JustificationError {
    /// Weights are not one per seat, total zero, or overflow `u64`.
    BadCommittee,
    WrongSet,
    WrongTarget,
    UnknownVoter(u32),
    DuplicateVoter(u32),
    BadSignature(u32),
    /// The precommit's block does not descend from the target through the
    /// shipped headers.
    BadAncestry(u32),
    /// A shipped header's height disagrees with the precommit or the chain.
    BadNumber(u32),
    DuplicateHeader,
    UnusedHeaders,
    BelowThreshold {
        weight: u64,
        threshold: u64,
    },
}

impl<H: AncestryHeader, V: Ballot> GrandpaJustification<H, V> {
    /// Build a justification from precommits the caller has verified,
    /// fetching the headers between each precommit's block and the target
    /// with `header`. None if one ballot seat appears twice (issue
    /// #425): `verify_with` can never return `Ok` for such a list
    /// under any voter set — unless an earlier committee, set,
    /// target, header or ballot error returns first, an unknown
    /// repeated seat is `UnknownVoter` at its first occurrence and a
    /// known one `DuplicateVoter` at its second. The list is refused
    /// whole rather than deduplicated: dropping a duplicate is the
    /// producer's call (module doc), this builder is no vote
    /// collector, and since issue #369 it refuses a structurally
    /// invalid list rather than selecting a subset of it — silently
    /// keeping one of a cloned key's precommits would hide that the
    /// list was invalid. None, too, if some precommit's block is not
    /// reached, or if the ancestry would not verify (issue #369): a
    /// fetched header
    /// that is not the block requested, a header whose number disagrees
    /// with the precommit's claimed height, or a walk that does not land
    /// exactly on the target height — the `BadNumber`/`BadAncestry`
    /// grounds `verify_with` rejects, checked here so the builder never
    /// emits a justification refused on ancestry or height. The builder
    /// takes no voter set, so quorum, voter identity and signatures
    /// stay the verifier's call.
    pub fn build(
        round: u64,
        target: (Hash, u64),
        precommits: Vec<SignedPrecommit<V>>,
        header: impl Fn(&Hash) -> Option<H>,
    ) -> Option<Self> {
        let mut voted = HashSet::new();
        if precommits.iter().any(|sp| !voted.insert(sp.vote.seat())) {
            return None;
        }
        let mut seen = HashSet::new();
        let mut ancestries = Vec::new();
        for sp in &precommits {
            let mut cur = sp.precommit.target_hash;
            let mut n = sp.precommit.target_number;
            while cur != target.0 {
                if n <= target.1 {
                    return None;
                }
                let hd = if seen.insert(cur) {
                    let hd = header(&cur)?;
                    // The verifier keys headers by their own hash, so a
                    // different header than the one requested — a
                    // sibling with the same number and parent, say —
                    // leaves the precommit's block unshipped.
                    if hd.id() != cur {
                        return None;
                    }
                    ancestries.push(hd);
                    ancestries.last().unwrap()
                } else {
                    ancestries.iter().find(|h| h.id() == cur)?
                };
                if hd.number() != n {
                    return None;
                }
                cur = hd.parent();
                n -= 1;
            }
            // The target itself at the wrong height walks no headers,
            // and a header number can jump over the target height
            // while agreeing with the claim; both land elsewhere.
            if n != target.1 {
                return None;
            }
        }
        ancestries.sort_by_key(|h| (h.number(), h.id()));
        Some(GrandpaJustification {
            round,
            commit: Commit {
                target_hash: target.0,
                target_number: target.1,
                precommits,
            },
            votes_ancestries: ancestries,
        })
    }

    /// Wire size: round (8), set id (8), target (32 + 4), a 4-byte count and
    /// each precommit (target 32 + 4, then the ballot), a 4-byte count and
    /// each ancestry header with a 4-byte length.
    pub fn encoded_len(&self) -> usize {
        8 + 8
            + 36
            + 4
            + self
                .commit
                .precommits
                .iter()
                .map(|p| 36 + p.vote.wire_len())
                .sum::<usize>()
            + 4
            + self
                .votes_ancestries
                .iter()
                .map(|h| 4 + h.wire_len())
                .sum::<usize>()
    }

    /// Verify against `voters`, as the proof that `expected` (hash, height)
    /// is final in set `set_id`. `check(point, ballot)` verifies one
    /// signature over a precommit point in this round.
    pub fn verify_with(
        &self,
        voters: &VoterSet,
        set_id: u64,
        expected: (Hash, u64),
        check: impl Fn(&Hash, &V) -> bool,
    ) -> Result<(), JustificationError> {
        use JustificationError as E;
        if vote::checked_total_weight(&voters.weights, voters.committee.seats()).is_none() {
            return Err(E::BadCommittee);
        }
        if set_id != voters.set_id {
            return Err(E::WrongSet);
        }
        let c = &self.commit;
        if (c.target_hash, c.target_number) != expected {
            return Err(E::WrongTarget);
        }
        // Rule 5, first half: each header once.
        let mut headers: HashMap<Hash, (Hash, u64)> = HashMap::new();
        for hd in &self.votes_ancestries {
            if headers
                .insert(hd.id(), (hd.parent(), hd.number()))
                .is_some()
            {
                return Err(E::DuplicateHeader);
            }
        }
        let mut voted = HashSet::new();
        let mut visited: HashSet<Hash> = HashSet::new();
        let mut weight = 0u64;
        for sp in &c.precommits {
            let seat = sp.vote.seat();
            let Some(&w) = voters.weights.get(seat as usize) else {
                return Err(E::UnknownVoter(seat));
            };
            if !voted.insert(seat) {
                return Err(E::DuplicateVoter(seat));
            }
            let point = precommit_point(&voters.chain, voters.set_id, &sp.precommit);
            if !check(&point, &sp.vote) {
                return Err(E::BadSignature(seat));
            }
            // Rule 3: walk from the precommit's block to the target.
            let mut cur = sp.precommit.target_hash;
            let mut n = sp.precommit.target_number;
            while cur != c.target_hash {
                if n <= c.target_number {
                    return Err(E::BadAncestry(seat));
                }
                let Some(&(parent, num)) = headers.get(&cur) else {
                    return Err(E::BadAncestry(seat));
                };
                if num != n {
                    return Err(E::BadNumber(seat));
                }
                visited.insert(cur);
                cur = parent;
                n -= 1;
            }
            if n != c.target_number {
                return Err(E::BadNumber(seat));
            }
            weight += w;
        }
        // Rule 5, second half: no unused header.
        if visited.len() != headers.len() {
            return Err(E::UnusedHeaders);
        }
        let threshold = voters.threshold();
        if weight < threshold {
            return Err(E::BelowThreshold { weight, threshold });
        }
        Ok(())
    }
}

impl<H: AncestryHeader> GrandpaJustification<H, Vote> {
    /// Verify a justification of full hash-KES precommits.
    pub fn verify(
        &self,
        voters: &VoterSet,
        set_id: u64,
        expected: (Hash, u64),
    ) -> Result<(), JustificationError> {
        self.verify_with(voters, set_id, expected, |pt, v| {
            vote::verify_vote(&voters.committee, self.round, pt, v)
        })
    }

    /// The same justification with short precommits (half the size), to be
    /// checked against the authorities' registered period anchors.
    pub fn to_short(&self) -> GrandpaJustification<H, ShortVote> {
        GrandpaJustification {
            round: self.round,
            commit: Commit {
                target_hash: self.commit.target_hash,
                target_number: self.commit.target_number,
                precommits: self
                    .commit
                    .precommits
                    .iter()
                    .map(|p| SignedPrecommit {
                        precommit: p.precommit,
                        vote: ShortVote::from(&p.vote),
                    })
                    .collect(),
            },
            votes_ancestries: self.votes_ancestries.clone(),
        }
    }
}

impl<H: AncestryHeader> GrandpaJustification<H, ShortVote> {
    /// Verify a justification of short precommits against period anchors.
    pub fn verify_short(
        &self,
        voters: &VoterSet,
        book: &AnchorBook,
        set_id: u64,
        expected: (Hash, u64),
    ) -> Result<(), JustificationError> {
        self.verify_with(voters, set_id, expected, |pt, v| {
            vote::verify_short_vote(&voters.committee, book, self.round, pt, v)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hashkes::HashKesSecret;
    use crate::profile::{demo_chain, vote_key_seed};

    #[test]
    fn scale_and_blake2_match_substrate_vectors() {
        // parity-scale-codec's compact test vectors.
        for (n, hex) in [
            (0u64, "00"),
            (1, "04"),
            (42, "a8"),
            (69, "1501"),
            (65535, "feff0300"),
            ((1 << 30) - 1, "feffffff"),
            (1 << 30, "0300000040"),
            (u64::from(u32::MAX), "03ffffffff"),
        ] {
            let mut out = vec![];
            scale_compact(n, &mut out);
            let got: String = out.iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(got, hex, "compact {n}");
        }
        // BLAKE2b-256 of the empty string.
        let e: String = blake2_256(b"").iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            e,
            "0e5751c026e543b2e8ab2eb06099daa1d1e5df47778f7787faab45cdf12fe3a8"
        );
    }

    /// A Midnight-shaped chain: genesis then blocks 1..=n.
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

    /// 7 voters (threshold 5). Voters 0..5 precommit to blocks 2, 4, 4, 5, 5
    /// with the commit targeting block 2.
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

    #[test]
    fn justification_finalizes_with_descendant_precommits() {
        let (vs, _, hs, j) = setup();
        // Blocks 3, 4, 5 ship; block 2 (the target) does not.
        assert_eq!(j.votes_ancestries.len(), 3);
        assert_eq!(j.verify(&vs, 4, (hs[2].hash(), 2)), Ok(()));
        assert_eq!(
            j.verify(&vs, 5, (hs[2].hash(), 2)),
            Err(JustificationError::WrongSet)
        );
        assert_eq!(
            j.verify(&vs, 4, (hs[3].hash(), 3)),
            Err(JustificationError::WrongTarget)
        );
    }

    #[test]
    fn justification_rejects_padding_gaps_and_lies_about_heights() {
        let (vs, _, hs, j) = setup();
        let t = (hs[2].hash(), 2);
        let mut pad = j.clone();
        pad.votes_ancestries.push(hs[6].clone());
        assert_eq!(
            pad.verify(&vs, 4, t),
            Err(JustificationError::UnusedHeaders)
        );
        let mut dup = j.clone();
        dup.votes_ancestries.push(hs[3].clone());
        assert_eq!(
            dup.verify(&vs, 4, t),
            Err(JustificationError::DuplicateHeader)
        );
        let mut gap = j.clone();
        gap.votes_ancestries.retain(|h| h.number != 4);
        assert!(matches!(
            gap.verify(&vs, 4, t),
            Err(JustificationError::BadAncestry(_))
        ));
        // Editing a precommit's height breaks its signature: the height is
        // signed.
        let mut lie = j.clone();
        lie.commit.precommits[1].precommit.target_number = 5;
        assert_eq!(
            lie.verify(&vs, 4, t),
            Err(JustificationError::BadSignature(1))
        );
    }

    #[test]
    fn justification_rejects_forks_replays_and_short_quorums() {
        let (vs, mut keys, hs, j) = setup();
        let t = (hs[2].hash(), 2);
        // Four precommits: below the threshold of 5.
        let mut few = j.clone();
        few.commit.precommits.pop();
        assert_eq!(
            few.verify(&vs, 4, t),
            Err(JustificationError::BelowThreshold {
                weight: 4,
                threshold: 5
            })
        );
        // A valid precommit for a block on a rival branch (a sibling of the
        // target and its child), with the rival headers shipped: the walk
        // passes the target's height without meeting it.
        let mut sib = hs[2].clone();
        sib.state_root = [0xee; 32];
        let rival = SubstrateHeader {
            parent_hash: sib.hash(),
            number: 3,
            ..hs[3].clone()
        };
        let mut fork = j.clone();
        let p = Precommit {
            target_hash: rival.hash(),
            target_number: 3,
        };
        fork.commit.precommits[0] = sign_precommit(&mut keys[5], &vs, 5, 3, p).unwrap();
        fork.votes_ancestries.extend([sib, rival]);
        assert_eq!(
            fork.verify(&vs, 4, t),
            Err(JustificationError::BadAncestry(5))
        );
        // A signed precommit that lies about its block's height.
        let mut lie = j.clone();
        let p = Precommit {
            target_hash: hs[4].hash(),
            target_number: 5,
        };
        lie.commit.precommits[0] = sign_precommit(&mut keys[6], &vs, 6, 3, p).unwrap();
        assert_eq!(lie.verify(&vs, 4, t), Err(JustificationError::BadNumber(6)));
        // The same voter twice.
        let mut twice = j.clone();
        twice
            .commit
            .precommits
            .push(twice.commit.precommits[0].clone());
        assert_eq!(
            twice.verify(&vs, 4, t),
            Err(JustificationError::DuplicateVoter(0))
        );
        // A precommit replayed from a set with the same keys but another id.
        let (vs9, _) = voters(7, 4);
        let other = VoterSet { set_id: 9, ..vs9 };
        assert_eq!(
            j.verify(&other, 9, t),
            Err(JustificationError::BadSignature(0))
        );
    }

    #[test]
    fn short_precommits_verify_against_anchors() {
        let (vs, mut keys, hs, j) = setup();
        let mut book = AnchorBook::default();
        for (i, k) in keys.iter_mut().enumerate() {
            let a = vote::anchor_for(k, &vs.committee, 3).unwrap();
            book.register(&vs.committee, i as u32, a).unwrap();
        }
        let s = j.to_short();
        assert!(s.encoded_len() < j.encoded_len());
        assert_eq!(s.verify_short(&vs, &book, 4, (hs[2].hash(), 2)), Ok(()));
        assert_eq!(
            s.verify_short(&vs, &AnchorBook::default(), 4, (hs[2].hash(), 2)),
            Err(JustificationError::BadSignature(0))
        );
    }
    #[test]
    fn malformed_weights_never_finalize() {
        let (vs, _, hs, j) = setup();
        let t = (hs[2].hash(), 2);
        let mut empty = j.clone();
        empty.commit.precommits.clear();
        empty.votes_ancestries.clear();
        let zero = VoterSet {
            weights: vec![0; 7],
            ..vs.clone()
        };
        let zero = empty.verify(&zero, 4, t) == Err(JustificationError::BadCommittee);
        // One real precommit for the target itself.
        let mut one = j;
        one.commit.precommits.truncate(1);
        one.votes_ancestries.clear();
        let short = VoterSet {
            weights: vec![1],
            ..vs.clone()
        };
        let short = one.verify(&short, 4, t) == Err(JustificationError::BadCommittee);
        let mut weights = vec![0; 7];
        weights[0] = 2;
        weights[1] = u64::MAX;
        let over = VoterSet { weights, ..vs };
        let over = one.verify(&over, 4, t) == Err(JustificationError::BadCommittee);
        assert_eq!(
            (zero, short, over),
            (true, true, true),
            "zero/truncated/overflow"
        );
    }
}
