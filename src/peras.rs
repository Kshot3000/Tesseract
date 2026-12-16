//! Cardano profile: post-quantum Ouroboros Peras certificates (SPEC §8a).
//!
//! Peras speeds up settlement on Cardano: in each round a stake-weighted
//! committee votes for a block on its preferred chain, and a quorum of votes
//! for one block forms a certificate that adds a weight boost to that
//! block's chain. A forged certificate boosts a chain no honest quorum voted
//! for, so the certificate's signatures need to be post-quantum too. Peras's
//! own design leaves the vote scheme open (BLS or ALBA-style aggregation);
//! both of today's candidates rest on discrete logs or pairings.
//!
//! Here a Peras vote is a hash-KES vote (`vote.rs`, one-time key per round)
//! over a point bound to Cardano's chain id and the Peras protocol tag
//! (`profile.rs`), so it can never be replayed as a Midnight precommit even
//! when the same stake pool operator votes on both chains. A certificate is
//! for one exact block: Peras votes for different blocks never combine, so,
//! unlike GRANDPA, no ancestry headers are needed.
//!
//! Two certificate forms:
//!
//! * [`PerasCert`]: the votes themselves, full or short, with Peras's quorum
//!   of 3/4 of committee weight checked exactly.
//! * [`PerasTelescopeCert`]: an ALBA Telescope certificate over
//!   equal-weight seats. It proves that *more than `n_f`* seats voted, which
//!   is weaker than "3/4 voted": the soundness gap between `n_p` (honest
//!   votes the prover needs) and `n_f` is the price of compression. Which
//!   `n_f` Peras's safety argument needs is a protocol decision recorded as a
//!   Gap in SPEC §12, not settled here. The 500-seat arithmetic of what
//!   `> n_f` guarantees against the exact quorum is mapped in
//!   `docs/vote-aggregation.md` (issue #145).
//!
//! PROTOTYPE: not audited, and not Cardano's code. Committee selection,
//! cooldown and the boost rule are modelled in `netsim peras=1`.

use crate::hash::Hash;
use crate::hashkes::HashKesSecret;
use crate::profile::{bind, ChainId, Protocol};
use crate::vote::{
    self, AnchorBook, Ballot, Committee, ShortVote, TelescopeCert, TelescopeParams, Vote,
};

/// A block point: slot and header hash, as Cardano names blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    pub slot: u64,
    pub hash: Hash,
}

/// One Peras committee (for a key epoch): seats, keys and weights.
#[derive(Clone, Debug)]
pub struct PerasCommittee {
    pub chain: ChainId,
    pub committee: Committee,
    pub weights: Vec<u64>,
}

impl PerasCommittee {
    /// Saturating sum, for reporting; verifiers use the checked total
    /// and refuse a malformed committee outright (issue #290).
    pub fn total_weight(&self) -> u64 {
        self.weights.iter().fold(0u64, |a, w| a.saturating_add(*w))
    }

    /// Peras's quorum: at least 3/4 of committee weight. A malformed
    /// committee (see `vote::checked_total_weight`) has no quorum.
    pub fn has_quorum(&self, weight: u64) -> bool {
        vote::checked_total_weight(&self.weights, self.committee.seats())
            .is_some_and(|t| u128::from(weight) * 4 >= u128::from(t) * 3)
    }
}

/// What a Peras vote signs (`vote::cast` adds the round and scheme id).
pub fn vote_point(chain: &ChainId, round: u64, p: &Point) -> Hash {
    bind(
        chain,
        Protocol::CardanoPeras,
        &[&round.to_le_bytes(), &p.slot.to_le_bytes(), &p.hash],
    )
}

/// Cast `seat`'s Peras vote for `point` in `round`. A malformed
/// committee (see `vote::checked_total_weight`) is refused before
/// the key is touched (issue #353): every certificate verifier
/// rejects it as `BadCommittee`, so signing under it would spend
/// the forward-only one-time key on a vote that can never certify.
pub fn cast_vote(
    key: &mut HashKesSecret,
    pc: &PerasCommittee,
    seat: u32,
    round: u64,
    point: &Point,
) -> Option<Vote> {
    vote::checked_total_weight(&pc.weights, pc.committee.seats())?;
    vote::cast(
        key,
        &pc.committee,
        seat,
        round,
        &vote_point(&pc.chain, round, point),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PerasError {
    /// Weights are not one per seat, total zero, or overflow `u64`.
    BadCommittee,
    UnknownSeat(u32),
    /// Votes must be in strictly increasing seat order (no duplicates).
    Unordered,
    BadSignature(u32),
    BelowQuorum {
        weight: u64,
        total: u64,
    },
    BadTelescope,
}

/// A Peras certificate carrying the quorum's votes.
#[derive(Clone, Debug)]
pub struct PerasCert<V = Vote> {
    pub round: u64,
    pub point: Point,
    pub votes: Vec<V>,
}

impl<V: Ballot> PerasCert<V> {
    /// round (8), slot (8), hash (32), a 2-byte count, then the votes.
    pub fn encoded_len(&self) -> usize {
        8 + 8 + 32 + 2 + self.votes.iter().map(Ballot::wire_len).sum::<usize>()
    }

    /// Check seats, order, every signature with `check(point, vote)`, and
    /// the 3/4 quorum.
    pub fn verify_with(
        &self,
        pc: &PerasCommittee,
        check: impl Fn(&Hash, &V) -> bool,
    ) -> Result<(), PerasError> {
        let total = vote::checked_total_weight(&pc.weights, pc.committee.seats())
            .ok_or(PerasError::BadCommittee)?;
        if !self.votes.windows(2).all(|w| w[0].seat() < w[1].seat()) {
            return Err(PerasError::Unordered);
        }
        let pt = vote_point(&pc.chain, self.round, &self.point);
        let mut weight = 0u64;
        for v in &self.votes {
            let Some(&w) = pc.weights.get(v.seat() as usize) else {
                return Err(PerasError::UnknownSeat(v.seat()));
            };
            if !check(&pt, v) {
                return Err(PerasError::BadSignature(v.seat()));
            }
            weight += w;
        }
        if !pc.has_quorum(weight) {
            return Err(PerasError::BelowQuorum { weight, total });
        }
        Ok(())
    }
}

impl PerasCert<Vote> {
    /// Collect valid votes into a certificate (sorted by seat, duplicates
    /// dropped). The caller has checked each vote. None when the distinct
    /// votes number past `u16::MAX` and cannot be carried by the wire form's 2-byte
    /// count (issue #377): the old infallible constructor emitted a
    /// certificate that verified in memory while
    /// `wire::encode_peras_cert` refused both its forms, so
    /// `encoded_len` booked bytes no node could ship. Checked after
    /// dedup, so a duplicate does not cost a certificate the distinct
    /// votes can still make; refused whole, never truncated to a
    /// quorum-looking subset the caller did not choose. A hand-assembled
    /// oversized value (the fields are public) is still the encoder's
    /// refusal, exactly as before.
    pub fn new(round: u64, point: Point, mut votes: Vec<Vote>) -> Option<Self> {
        votes.sort_by_key(|v| v.seat);
        votes.dedup_by_key(|v| v.seat);
        u16::try_from(votes.len()).ok()?;
        Some(PerasCert {
            round,
            point,
            votes,
        })
    }

    pub fn verify(&self, pc: &PerasCommittee) -> Result<(), PerasError> {
        self.verify_with(pc, |pt, v| {
            vote::verify_vote(&pc.committee, self.round, pt, v)
        })
    }

    pub fn to_short(&self) -> PerasCert<ShortVote> {
        PerasCert {
            round: self.round,
            point: self.point,
            votes: self.votes.iter().map(ShortVote::from).collect(),
        }
    }
}

impl PerasCert<ShortVote> {
    pub fn verify_short(&self, pc: &PerasCommittee, book: &AnchorBook) -> Result<(), PerasError> {
        self.verify_with(pc, |pt, v| {
            vote::verify_short_vote(&pc.committee, book, self.round, pt, v)
        })
    }
}

/// A compact Peras certificate: an ALBA Telescope proof that more than
/// `n_f` equal-weight seats voted for `point` in `round`.
#[derive(Clone, Debug)]
pub struct PerasTelescopeCert<V = Vote> {
    pub round: u64,
    pub point: Point,
    pub cert: TelescopeCert<V>,
}

impl<V: Ballot> PerasTelescopeCert<V> {
    pub fn encoded_len(&self) -> usize {
        8 + 8 + 32 + self.cert.encoded_len()
    }
}

/// The committee/params predicates a Peras Telescope certificate is
/// judged by before its proof is looked at: weights one per seat with
/// a checked nonzero total, equal weight per seat (the Telescope
/// counts seats), and `n_p` no wider than the committee. One gate for
/// provers and verifiers (issue #410): the provers used to check none
/// of it, so honest votes under a legitimate stake-weighted committee
/// — plain certificates are stake-weighted and `cast_vote` accepts
/// one — proved a certificate, search and `encoded_len` included,
/// that could never verify under the exact committee and params
/// handed to the prover.
fn telescope_gate(pc: &PerasCommittee, p: &TelescopeParams) -> Result<(), PerasError> {
    if vote::checked_total_weight(&pc.weights, pc.committee.seats()).is_none() {
        return Err(PerasError::BadCommittee);
    }
    if pc.weights.windows(2).any(|w| w[0] != w[1]) || p.n_p > pc.committee.seats() {
        return Err(PerasError::BadTelescope);
    }
    Ok(())
}

impl PerasTelescopeCert<Vote> {
    /// Prove from valid votes. None if the committee or params fail
    /// the gate the verifier applies first (malformed or unequal
    /// weights, `n_p` past the seat count, issue #410), or if the
    /// Telescope search fails (with probability at most 2^failure_bits
    /// for `n_p` votes a chain can reference, seats at most
    /// `u16::MAX`, issue #372).
    pub fn prove(
        pc: &PerasCommittee,
        p: &TelescopeParams,
        round: u64,
        point: Point,
        votes: &[Vote],
    ) -> Option<Self> {
        telescope_gate(pc, p).ok()?;
        let pt = vote_point(&pc.chain, round, &point);
        Some(PerasTelescopeCert {
            round,
            point,
            cert: vote::prove_telescope(p, round, &pt, votes)?,
        })
    }

    /// Verify; the committee's seats must carry equal weight, since the
    /// Telescope counts seats.
    pub fn verify(&self, pc: &PerasCommittee, p: &TelescopeParams) -> Result<(), PerasError> {
        telescope_gate(pc, p)?;
        let pt = vote_point(&pc.chain, self.round, &self.point);
        if vote::verify_telescope(&pc.committee, p, self.round, &pt, &self.cert) {
            Ok(())
        } else {
            Err(PerasError::BadTelescope)
        }
    }
}

impl PerasTelescopeCert<ShortVote> {
    /// Prove from short votes (each seat's anchor registered in the
    /// book the verifier will use). None on the same committee/params
    /// gate as [`PerasTelescopeCert::prove`] (issue #410), or if the
    /// search fails.
    pub fn prove_short(
        pc: &PerasCommittee,
        p: &TelescopeParams,
        round: u64,
        point: Point,
        votes: &[ShortVote],
    ) -> Option<Self> {
        telescope_gate(pc, p).ok()?;
        let pt = vote_point(&pc.chain, round, &point);
        Some(PerasTelescopeCert {
            round,
            point,
            cert: vote::prove_telescope(p, round, &pt, votes)?,
        })
    }

    pub fn verify_short(
        &self,
        pc: &PerasCommittee,
        book: &AnchorBook,
        p: &TelescopeParams,
    ) -> Result<(), PerasError> {
        telescope_gate(pc, p)?;
        let pt = vote_point(&pc.chain, self.round, &self.point);
        if vote::verify_telescope_short(&pc.committee, book, p, self.round, &pt, &self.cert) {
            Ok(())
        } else {
            Err(PerasError::BadTelescope)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{demo_chain, vote_key_seed};

    fn committee(n: usize) -> (PerasCommittee, Vec<HashKesSecret>) {
        let chain = demo_chain("cardano");
        let keys: Vec<HashKesSecret> = (0..n)
            .map(|i| {
                let master = [i as u8 + 1; 32];
                HashKesSecret::generate(
                    &vote_key_seed(&master, &chain, Protocol::CardanoPeras, 0),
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
            PerasCommittee {
                chain,
                committee,
                weights: vec![1; n],
            },
            keys,
        )
    }

    const B: Point = Point {
        slot: 4200,
        hash: [5; 32],
    };

    #[test]
    fn quorum_of_three_quarters_certifies() {
        let (pc, mut keys) = committee(8);
        let votes: Vec<Vote> = (0..6)
            .map(|i| cast_vote(&mut keys[i], &pc, i as u32, 2, &B).unwrap())
            .collect();
        let cert = PerasCert::new(2, B, votes.clone()).unwrap();
        assert_eq!(cert.verify(&pc), Ok(()));
        let few = PerasCert::new(2, B, votes[..5].to_vec()).unwrap();
        assert_eq!(
            few.verify(&pc),
            Err(PerasError::BelowQuorum {
                weight: 5,
                total: 8
            })
        );
        // Another block, round or chain: every signature fails.
        let other = PerasCert {
            point: Point { slot: 4201, ..B },
            ..cert.clone()
        };
        assert_eq!(other.verify(&pc), Err(PerasError::BadSignature(0)));
        let later = PerasCert {
            round: 3,
            ..cert.clone()
        };
        assert_eq!(later.verify(&pc), Err(PerasError::BadSignature(0)));
        let testnet = PerasCommittee {
            chain: demo_chain("cardano-preprod"),
            ..pc.clone()
        };
        assert_eq!(cert.verify(&testnet), Err(PerasError::BadSignature(0)));
        let mut dup = cert.clone();
        dup.votes.insert(1, dup.votes[0].clone());
        assert_eq!(dup.verify(&pc), Err(PerasError::Unordered));
    }

    #[test]
    fn short_votes_halve_the_certificate() {
        let (pc, mut keys) = committee(8);
        let mut book = AnchorBook::default();
        for (i, k) in keys.iter_mut().enumerate() {
            let a = vote::anchor_for(k, &pc.committee, 2).unwrap();
            book.register(&pc.committee, i as u32, a).unwrap();
        }
        let votes: Vec<Vote> = (0..6)
            .map(|i| cast_vote(&mut keys[i], &pc, i as u32, 2, &B).unwrap())
            .collect();
        let cert = PerasCert::new(2, B, votes).unwrap();
        let short = cert.to_short();
        assert_eq!(short.verify_short(&pc, &book), Ok(()));
        assert!(2 * short.encoded_len() < cert.encoded_len() + 200);
    }

    #[test]
    fn a_midnight_precommit_is_not_a_peras_vote() {
        // Same operator, same round, same block hash: the Peras committee
        // must reject the Midnight-bound vote, and the keys differ anyway.
        let (pc, mut keys) = committee(4);
        let mid = demo_chain("midnight");
        let mut mk = HashKesSecret::generate(
            &vote_key_seed(&[1; 32], &mid, Protocol::MidnightPrecommit, 0),
            2,
            8,
        );
        assert_ne!(mk.public_key(), keys[0].public_key());
        let pt = crate::profile::bind(&mid, Protocol::MidnightPrecommit, &[&B.hash]);
        // Cast under the foreign key's own committee (issue #349:
        // `cast` now refuses a key that is not the seat's), then
        // present it as Peras seat 0.
        let own = Committee {
            keys: vec![mk.public_key()],
            max_periods: 2,
            rounds_per_period: 8,
            scheme_id: pc.committee.scheme_id,
        };
        let foreign = vote::cast(&mut mk, &own, 0, 2, &pt).unwrap();
        let mut votes: Vec<Vote> = (1..4)
            .map(|i| cast_vote(&mut keys[i], &pc, i as u32, 2, &B).unwrap())
            .collect();
        votes.insert(0, foreign);
        assert_eq!(
            PerasCert::new(2, B, votes).unwrap().verify(&pc),
            Err(PerasError::BadSignature(0))
        );
    }

    #[test]
    fn telescope_certificate_proves_more_than_n_f_seats() {
        let (pc, mut keys) = committee(40);
        let p = vote::choose_telescope(30, 13, 64, 20, 1 << 16).unwrap();
        let votes: Vec<Vote> = (0..30)
            .map(|i| cast_vote(&mut keys[i], &pc, i as u32, 1, &B).unwrap())
            .collect();
        let tc = PerasTelescopeCert::prove(&pc, &p, 1, B, &votes).unwrap();
        assert_eq!(tc.verify(&pc, &p), Ok(()));
        assert!(tc.encoded_len() < PerasCert::new(1, B, votes).unwrap().encoded_len());
        let moved = PerasTelescopeCert {
            point: Point { slot: 1, ..B },
            ..tc.clone()
        };
        assert_eq!(moved.verify(&pc, &p), Err(PerasError::BadTelescope));
        // Equal weights are not enough: seats with no stake certify nothing.
        let zero = PerasCommittee {
            weights: vec![0; pc.committee.seats()],
            ..pc.clone()
        };
        assert_eq!(tc.verify(&zero, &p), Err(PerasError::BadCommittee));
    }

    #[test]
    fn malformed_weights_never_certify() {
        let (pc, mut keys) = committee(8);
        let v0 = cast_vote(&mut keys[0], &pc, 0, 2, &B).unwrap();
        let v1 = cast_vote(&mut keys[1], &pc, 1, 2, &B).unwrap();
        // No stake anywhere: not even an empty certificate.
        let zero = PerasCommittee {
            weights: vec![0; 8],
            ..pc.clone()
        };
        let zero =
            PerasCert::new(2, B, vec![]).unwrap().verify(&zero) == Err(PerasError::BadCommittee);
        // Seven seats missing from the denominator.
        let short = PerasCommittee {
            weights: vec![1],
            ..pc.clone()
        };
        let short =
            PerasCert::new(2, B, vec![v0]).unwrap().verify(&short) == Err(PerasError::BadCommittee);
        // A wrapping sum must not shrink the denominator to 1.
        let mut weights = vec![0; 8];
        weights[0] = u64::MAX;
        weights[1] = 2;
        let over = PerasCommittee { weights, ..pc };
        let over =
            PerasCert::new(2, B, vec![v1]).unwrap().verify(&over) == Err(PerasError::BadCommittee);
        assert_eq!(
            (zero, short, over),
            (true, true, true),
            "zero/truncated/overflow"
        );
    }
}
