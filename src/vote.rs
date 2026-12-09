//! Post-quantum committee votes and compact certificates (SPEC §9, §12;
//! `docs/vote-aggregation.md`).
//!
//! A [`Vote`] is a hash-KES signature (`hashkes.rs`) over
//! `domain || scheme id || round || block`. One consensus round uses one KES
//! slot, so a seat can sign at most one vote per round: the one-time-key
//! guard in the KES doubles as equivocation protection.
//!
//! Two certificate forms are provided:
//!
//! * [`FullCert`]: every vote of a quorum (the unaggregated baseline).
//! * [`AlbaCert`]: a *lottery* certificate in the ALBA family
//!   (Approximate Lower Bound Arguments, ePrint 2023/1655). A prover who
//!   holds many valid votes reveals only the few that win a hash lottery
//!   keyed by a retry counter. A set of at most `n_f` valid votes wins `u`
//!   lotteries only with negligible probability, so the verifier learns that
//!   more than `n_f` valid votes existed while reading `u` of them.
//!
//! This is the *simple lottery with retries*, the plainest member of the ALBA
//! family. It is not the paper's Telescope construction, which reveals fewer
//! votes for the same security. Sizes here are therefore an upper bound on
//! what route B in `docs/vote-aggregation.md` can reach.
//!
//! What a certificate proves: the verifier accepts only if the committee's
//! valid votes number more than `n_f`, up to the soundness error. To assure
//! `h` honest votes against an adversary holding `a` seats, set
//! `n_f = h + a - 1`.
//!
//! PROTOTYPE: not audited; the soundness and completeness arithmetic is
//! checked by exact binomial tails and by tests, not by a formal proof.

use crate::hash::{h, Hash};
use crate::hashkes::{self, HashKesSecret, HashKesSignature};

const VOTE_DOMAIN: &str = "tesseract/vote/v1";

/// The committee's vote-signing keys: one hash-KES public key per seat.
#[derive(Clone, Debug)]
pub struct Committee {
    pub keys: Vec<Hash>,
    /// KES periods the vote keys last for.
    pub max_periods: u32,
    /// Rounds per KES period (one KES slot per round).
    pub rounds_per_period: u64,
    /// Registry id of the signing scheme, bound into every vote.
    pub scheme_id: u8,
}

impl Committee {
    pub fn seats(&self) -> usize {
        self.keys.len()
    }
}

/// What a vote signs: domain, scheme id, round, block point.
pub fn vote_message(scheme_id: u8, round: u64, block: &Hash) -> Vec<u8> {
    let mut m = Vec::with_capacity(VOTE_DOMAIN.len() + 1 + 8 + 32);
    m.extend_from_slice(VOTE_DOMAIN.as_bytes());
    m.push(scheme_id);
    m.extend_from_slice(&round.to_le_bytes());
    m.extend_from_slice(block);
    m
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vote {
    pub seat: u32,
    pub sig: HashKesSignature,
}

impl Vote {
    /// Wire form: seat (4 bytes) then the KES signature.
    pub fn encode(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.seat.to_le_bytes());
        self.sig.encode(out);
    }

    pub fn encoded_len(&self) -> usize {
        let mut v = Vec::new();
        self.encode(&mut v);
        v.len()
    }
}

/// Cast `seat`'s vote for `block` in `round`. Returns None if the key already
/// signed this round or a later one (a one-time key is never reused), or if
/// the round is past the key's last period.
pub fn cast(
    key: &mut HashKesSecret,
    c: &Committee,
    seat: u32,
    round: u64,
    block: &Hash,
) -> Option<Vote> {
    let period = u32::try_from(round / c.rounds_per_period).ok()?;
    if period >= c.max_periods {
        return None;
    }
    if !key.evolve_to(period) {
        return None;
    }
    let offset = round % c.rounds_per_period;
    let sig = key.sign(offset, &vote_message(c.scheme_id, round, block))?;
    Some(Vote { seat, sig })
}

/// Check one vote against the committee.
pub fn verify_vote(c: &Committee, round: u64, block: &Hash, v: &Vote) -> bool {
    let Some(pk) = c.keys.get(v.seat as usize) else {
        return false;
    };
    let Ok(period) = u32::try_from(round / c.rounds_per_period) else {
        return false;
    };
    hashkes::verify(
        pk,
        c.max_periods,
        c.rounds_per_period,
        period,
        round % c.rounds_per_period,
        &vote_message(c.scheme_id, round, block),
        &v.sig,
    )
}

// ------------------------------------------------------------ full cert

/// The unaggregated baseline: a quorum of individual votes.
#[derive(Clone, Debug)]
pub struct FullCert {
    pub votes: Vec<Vote>,
}

impl FullCert {
    pub fn encoded_len(&self) -> usize {
        self.votes.iter().map(Vote::encoded_len).sum()
    }
}

/// Valid iff `quorum` votes from distinct seats, in increasing seat order,
/// all verify.
pub fn verify_full(
    c: &Committee,
    round: u64,
    block: &Hash,
    quorum: usize,
    cert: &FullCert,
) -> bool {
    cert.votes.len() >= quorum
        && cert.votes.windows(2).all(|w| w[0].seat < w[1].seat)
        && cert.votes.iter().all(|v| verify_vote(c, round, block, v))
}

// ------------------------------------------------------------ ALBA lottery

/// Parameters of the lottery certificate. All integers, so verification is
/// deterministic; the floats below are used only to *choose* them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlbaParams {
    /// Valid votes an honest prover is expected to hold (completeness).
    pub n_p: usize,
    /// A set of at most this many valid votes must not produce a certificate (soundness).
    pub n_f: usize,
    /// Votes revealed in a certificate.
    pub u: usize,
    /// Number of lottery rounds a prover may try.
    pub r_max: u32,
    /// A vote wins when the first 8 bytes of its lottery hash are below this.
    pub threshold: u64,
}

impl AlbaParams {
    /// Selection probability implied by the threshold.
    pub fn p(&self) -> f64 {
        self.threshold as f64 / 18_446_744_073_709_551_616.0
    }

    /// log2 of the soundness error bound `r_max * P[Bin(n_f, p) >= u]`.
    pub fn soundness_bits(&self) -> f64 {
        (f64::from(self.r_max).ln() + ln_tail(self.n_f, self.p(), self.u)) / std::f64::consts::LN_2
    }

    /// log2 of the probability that no round yields `u` winners for a prover
    /// holding `n_p` valid votes.
    pub fn failure_bits(&self) -> f64 {
        let t = ln_tail(self.n_p, self.p(), self.u).exp();
        f64::from(self.r_max) * (-t).ln_1p() / std::f64::consts::LN_2
    }
}

fn ln_factorials(n: usize) -> Vec<f64> {
    let mut f = vec![0.0; n + 1];
    for i in 1..=n {
        f[i] = f[i - 1] + (i as f64).ln();
    }
    f
}

/// ln P[Bin(n, p) >= u], summed in log space so 2^-128 is representable.
fn ln_tail(n: usize, p: f64, u: usize) -> f64 {
    if u == 0 {
        return 0.0;
    }
    if u > n {
        return f64::NEG_INFINITY;
    }
    let lf = ln_factorials(n);
    let (lp, lq) = (p.ln(), (-p).ln_1p());
    let terms: Vec<f64> = (u..=n)
        .map(|k| lf[n] - lf[k] - lf[n - k] + k as f64 * lp + (n - k) as f64 * lq)
        .collect();
    let m = terms.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    m + terms.iter().map(|t| (t - m).exp()).sum::<f64>().ln()
}

/// Choose the smallest `u` (then the fewest lottery rounds) such that, for
/// `n_p` honest votes and an adversary with at most `n_f` valid votes,
/// soundness error <= 2^-`sec_bits` and an honest prover fails with
/// probability <= 2^-`rel_bits`. `r_cap` bounds the rounds a prover may try.
pub fn choose_params(
    n_p: usize,
    n_f: usize,
    sec_bits: u32,
    rel_bits: u32,
    r_cap: u32,
) -> Option<AlbaParams> {
    if n_f == 0 || n_f >= n_p {
        return None;
    }
    let ln_sec = -f64::from(sec_bits) * std::f64::consts::LN_2;
    for u in 1..=n_f {
        let mut r = 1u32;
        while r <= r_cap {
            // Largest p whose soundness bound still holds: bisect on p.
            let ln_r = f64::from(r).ln();
            let (mut lo, mut hi) = (0.0f64, 1.0f64);
            for _ in 0..80 {
                let mid = (lo + hi) / 2.0;
                if mid > 0.0 && ln_r + ln_tail(n_f, mid, u) <= ln_sec {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            if lo > 0.0 {
                let threshold = (lo * 18_446_744_073_709_551_616.0).min(u64::MAX as f64) as u64;
                let cand = AlbaParams {
                    n_p,
                    n_f,
                    u,
                    r_max: r,
                    threshold,
                };
                // Re-check on the rounded integer threshold, both properties.
                if cand.soundness_bits() <= -f64::from(sec_bits)
                    && cand.failure_bits() <= -f64::from(rel_bits)
                {
                    return Some(cand);
                }
            }
            r = r.saturating_mul(2);
        }
    }
    None
}

/// Lottery value of a vote in round-attempt `attempt`.
fn lottery(round: u64, block: &Hash, attempt: u32, v: &Vote) -> u64 {
    let mut enc = Vec::new();
    v.encode(&mut enc);
    let d = h(
        "tesseract/vote/alba-lottery",
        &[&round.to_le_bytes(), block, &attempt.to_le_bytes(), &enc],
    );
    u64::from_le_bytes(d[..8].try_into().unwrap())
}

#[derive(Clone, Debug)]
pub struct AlbaCert {
    /// Which lottery attempt the revealed votes won.
    pub attempt: u32,
    pub votes: Vec<Vote>,
}

impl AlbaCert {
    /// attempt (4 bytes) plus the revealed votes.
    pub fn encoded_len(&self) -> usize {
        4 + self.votes.iter().map(Vote::encoded_len).sum::<usize>()
    }
}

/// Build a certificate from valid votes (the caller has already verified
/// them). Returns None if no attempt yields `u` winners from distinct seats,
/// which for an honest set of `n_p` votes happens with probability at most
/// `2^-failure_bits`.
pub fn prove(p: &AlbaParams, round: u64, block: &Hash, votes: &[Vote]) -> Option<AlbaCert> {
    for attempt in 0..p.r_max {
        let mut win: Vec<&Vote> = votes
            .iter()
            .filter(|v| lottery(round, block, attempt, v) < p.threshold)
            .collect();
        win.sort_by_key(|v| v.seat);
        win.dedup_by_key(|v| v.seat);
        if win.len() >= p.u {
            return Some(AlbaCert {
                attempt,
                votes: win.into_iter().take(p.u).cloned().collect(),
            });
        }
    }
    None
}

/// Valid iff the attempt is in range, exactly `u` votes from distinct seats
/// (increasing order), each wins the lottery for that attempt, and each
/// verifies.
pub fn verify_alba(
    c: &Committee,
    p: &AlbaParams,
    round: u64,
    block: &Hash,
    cert: &AlbaCert,
) -> bool {
    cert.attempt < p.r_max
        && cert.votes.len() == p.u
        && cert.votes.windows(2).all(|w| w[0].seat < w[1].seat)
        && cert
            .votes
            .iter()
            .all(|v| lottery(round, block, cert.attempt, v) < p.threshold)
        && cert.votes.iter().all(|v| verify_vote(c, round, block, v))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn committee(n: usize, rounds: u64) -> (Committee, Vec<HashKesSecret>) {
        let keys: Vec<HashKesSecret> = (0..n)
            .map(|i| {
                let mut seed = [0u8; 32];
                seed[..8].copy_from_slice(&(i as u64).to_le_bytes());
                HashKesSecret::generate(&seed, 2, rounds)
            })
            .collect();
        let c = Committee {
            keys: keys.iter().map(HashKesSecret::public_key).collect(),
            max_periods: 2,
            rounds_per_period: rounds,
            scheme_id: 0x03,
        };
        (c, keys)
    }

    #[test]
    fn vote_roundtrip_and_binding() {
        let (c, mut ks) = committee(3, 8);
        let b = [7u8; 32];
        let v = cast(&mut ks[1], &c, 1, 5, &b).unwrap();
        assert!(verify_vote(&c, 5, &b, &v));
        assert!(!verify_vote(&c, 6, &b, &v), "round is bound");
        assert!(!verify_vote(&c, 5, &[8u8; 32], &v), "block is bound");
        let mut other_seat = v.clone();
        other_seat.seat = 2;
        assert!(!verify_vote(&c, 5, &b, &other_seat), "seat key is bound");
        let mut other_scheme = c.clone();
        other_scheme.scheme_id = 0x05;
        assert!(!verify_vote(&other_scheme, 5, &b, &v), "scheme id is bound");
    }

    #[test]
    fn one_vote_per_round_per_key() {
        let (c, mut ks) = committee(1, 8);
        let b = [1u8; 32];
        assert!(cast(&mut ks[0], &c, 0, 3, &b).is_some());
        assert!(
            cast(&mut ks[0], &c, 0, 3, &[2u8; 32]).is_none(),
            "second vote in the same round refused"
        );
        assert!(cast(&mut ks[0], &c, 0, 2, &b).is_none(), "no going back");
        assert!(cast(&mut ks[0], &c, 0, 4, &b).is_some());
        // across a period boundary
        assert!(cast(&mut ks[0], &c, 0, 9, &b).is_some());
        assert!(
            cast(&mut ks[0], &c, 0, 16, &b).is_none(),
            "past last period"
        );
    }

    #[test]
    fn full_cert_needs_quorum_and_distinct_seats() {
        let (c, mut ks) = committee(6, 8);
        let b = [3u8; 32];
        let votes: Vec<Vote> = (0..6)
            .map(|i| cast(&mut ks[i], &c, i as u32, 1, &b).unwrap())
            .collect();
        let ok = FullCert {
            votes: votes[..4].to_vec(),
        };
        assert!(verify_full(&c, 1, &b, 4, &ok));
        assert!(!verify_full(&c, 1, &b, 5, &ok), "below quorum");
        let mut dup = votes[..3].to_vec();
        dup.push(votes[2].clone());
        assert!(!verify_full(&c, 1, &b, 4, &FullCert { votes: dup }));
    }

    #[test]
    fn tail_matches_closed_form() {
        // P[Bin(4, 1/2) >= 3] = (4 + 1) / 16
        let t = ln_tail(4, 0.5, 3).exp();
        assert!((t - 5.0 / 16.0).abs() < 1e-12);
        assert_eq!(ln_tail(4, 0.5, 0), 0.0);
        assert_eq!(ln_tail(4, 0.5, 5), f64::NEG_INFINITY);
    }

    #[test]
    fn chosen_params_meet_both_bounds() {
        for (n_p, n_f) in [(450, 350), (450, 300), (375, 125), (900, 500)] {
            let p = choose_params(n_p, n_f, 128, 40, 1 << 16).expect("feasible");
            assert!(p.soundness_bits() <= -128.0, "{p:?}");
            assert!(p.failure_bits() <= -40.0, "{p:?}");
            assert!(p.u <= n_f);
        }
        assert!(choose_params(100, 100, 128, 40, 1 << 10).is_none());
        assert!(choose_params(100, 0, 128, 40, 1 << 10).is_none());
    }

    /// Looser security (16 bits) keeps the committee small enough to build
    /// real hash-KES keys in a unit test.
    fn small_setup() -> (Committee, Vec<HashKesSecret>, AlbaParams) {
        let (c, ks) = committee(60, 8);
        let p = choose_params(54, 20, 16, 8, 64).expect("feasible");
        (c, ks, p)
    }

    #[test]
    fn alba_cert_proves_and_verifies() {
        let (c, mut ks, p) = small_setup();
        let b = [9u8; 32];
        let votes: Vec<Vote> = (0..54)
            .map(|i| cast(&mut ks[i], &c, i as u32, 2, &b).unwrap())
            .collect();
        let cert = prove(&p, 2, &b, &votes).expect("honest set certifies");
        assert_eq!(cert.votes.len(), p.u);
        assert!(verify_alba(&c, &p, 2, &b, &cert));
        assert!(
            cert.encoded_len()
                < FullCert {
                    votes: votes.clone()
                }
                .encoded_len(),
            "certificate is smaller than all votes"
        );
        // bound to round and block
        assert!(!verify_alba(&c, &p, 3, &b, &cert));
        assert!(!verify_alba(&c, &p, 2, &[1u8; 32], &cert));
    }

    #[test]
    fn alba_rejects_tampering() {
        let (c, mut ks, p) = small_setup();
        let b = [9u8; 32];
        let votes: Vec<Vote> = (0..54)
            .map(|i| cast(&mut ks[i], &c, i as u32, 2, &b).unwrap())
            .collect();
        let cert = prove(&p, 2, &b, &votes).unwrap();
        // wrong attempt: votes won a different lottery
        let mut c1 = cert.clone();
        c1.attempt = (cert.attempt + 1) % p.r_max;
        if p.r_max > 1 {
            assert!(!verify_alba(&c, &p, 2, &b, &c1));
        }
        // too few votes
        let mut c2 = cert.clone();
        c2.votes.pop();
        assert!(!verify_alba(&c, &p, 2, &b, &c2));
        // duplicated seat
        let mut c3 = cert.clone();
        c3.votes[1] = c3.votes[0].clone();
        assert!(!verify_alba(&c, &p, 2, &b, &c3));
        // forged signature bytes
        let mut c4 = cert.clone();
        c4.votes[0].sig.wots[0][0] ^= 1;
        assert!(!verify_alba(&c, &p, 2, &b, &c4));
        // attempt out of range
        let mut c5 = cert.clone();
        c5.attempt = p.r_max;
        assert!(!verify_alba(&c, &p, 2, &b, &c5));
    }

    #[test]
    fn adversary_below_nf_cannot_certify() {
        // With only n_f valid votes, the lottery almost never yields u
        // winners in any of the r_max attempts. 16-bit soundness, so a
        // handful of trials must not succeed.
        let (c, mut ks, p) = small_setup();
        let mut fails = 0;
        for round in 0..4u64 {
            let b = [round as u8; 32];
            let votes: Vec<Vote> = (0..p.n_f)
                .map(|i| cast(&mut ks[i], &c, i as u32, round, &b).unwrap())
                .collect();
            if prove(&p, round, &b, &votes).is_none() {
                fails += 1;
            }
        }
        assert_eq!(fails, 4);
    }
}
