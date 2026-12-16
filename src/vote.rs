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

    /// The (period, offset) of `round`'s one-time key, or `None`
    /// when the period does not fit `u32`, `rounds_per_period` is
    /// zero (issue #312), or the period is at or past this
    /// committee's declared lifetime (issue #325). The one copy:
    /// cast, both verifiers and `anchor_for` each divided by the
    /// public field unchecked, so a hand-built zero-round committee
    /// panicked every vote path instead of using the refusal
    /// channel each already carries. Bounding the lifetime here
    /// too matters for the short verifier: an `AnchorBook` does not
    /// record the lifetime an anchor was registered under, and
    /// `hashkes::verify_slot` takes none, so a book carried across
    /// a committee change otherwise verified expired short votes
    /// the full path refused (issue #317's missed site).
    fn position(&self, round: u64) -> Option<(u32, u64)> {
        let period = u32::try_from(round.checked_div(self.rounds_per_period)?).ok()?;
        (period < self.max_periods).then(|| (period, round % self.rounds_per_period))
    }
}

/// Total weight of a well-formed weighted committee: exactly one weight
/// per seat, a nonzero total, and a sum that fits `u64`. `None` for
/// anything else — a truncated vector would drop seats from the quorum
/// denominator, a wrapping sum would shrink it, and a zero total makes
/// every quorum inequality true for an empty certificate (issue #290).
/// Individual zero weights are fine: a seat can hold no stake.
pub(crate) fn checked_total_weight(weights: &[u64], seats: usize) -> Option<u64> {
    if weights.len() != seats {
        return None;
    }
    let total = weights.iter().try_fold(0u64, |a, w| a.checked_add(*w))?;
    (total > 0).then_some(total)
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

/// Cast `seat`'s vote for `block` in `round`. Returns None if the committee
/// has no such seat (issue #341: checked before the key is touched, so a
/// stale committee or an off-by-one seat cannot spend the one-time key —
/// or, for a round in a later period, evolve away every earlier period —
/// on a vote every verifier refuses), if the key is not that seat's
/// key or its tree shape is not one this committee can verify
/// (issue #349: the in-range wrong seat and the wider declared
/// period spent the key the same way), if the key already signed
/// this round or a later one (a one-time key is never reused), or
/// if the round is past the key's last period.
pub fn cast(
    key: &mut HashKesSecret,
    c: &Committee,
    seat: u32,
    round: u64,
    block: &Hash,
) -> Option<Vote> {
    let pk = c.keys.get(seat as usize)?;
    let (period, offset) = c.position(round)?;
    if !key.matches_declared(pk, c.max_periods, c.rounds_per_period, offset) {
        return None;
    }
    if !key.evolve_to(period) {
        return None;
    }
    let sig = key.sign(offset, &vote_message(c.scheme_id, round, block))?;
    Some(Vote { seat, sig })
}

/// Check one vote against the committee.
pub fn verify_vote(c: &Committee, round: u64, block: &Hash, v: &Vote) -> bool {
    let Some(pk) = c.keys.get(v.seat as usize) else {
        return false;
    };
    let Some((period, offset)) = c.position(round) else {
        return false;
    };
    hashkes::verify(
        pk,
        c.max_periods,
        c.rounds_per_period,
        period,
        offset,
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
    quorum > 0
        && cert.votes.len() >= quorum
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
    /// A certificate must reveal at least one vote (issue #304): at
    /// `u = 0` every check on an empty certificate is vacuously true.
    /// The chooser never emits it; the fields are public, so prove,
    /// verify and the wire decoder all refuse it here.
    pub(crate) fn well_formed(&self) -> bool {
        self.u > 0
    }

    /// Selection probability implied by the threshold.
    pub fn p(&self) -> f64 {
        self.threshold as f64 / 18_446_744_073_709_551_616.0
    }

    /// log2 of the soundness error bound `r_max * P[Bin(n_f, p) >= u]`.
    pub fn soundness_bits(&self) -> f64 {
        if self.r_max == 0 {
            return f64::NEG_INFINITY; // no rounds, no soundness error
        }
        (f64::from(self.r_max).ln() + ln_tail(self.n_f, self.p(), self.u)) / std::f64::consts::LN_2
    }

    /// log2 of the probability that no round yields `u` winners for a prover
    /// holding `n_p` valid votes. Computed from the lower tail directly
    /// (issue #379): `1 - exp(ln_tail)` is NaN whenever rounding puts the
    /// exponential a hair above 1, which already happened at p = 1/2,
    /// u = 1, n = 50, and the NaN made the chooser refuse feasible
    /// parameters.
    pub fn failure_bits(&self) -> f64 {
        if self.r_max == 0 {
            return 0.0; // no rounds, failure is certain
        }
        f64::from(self.r_max) * ln_lower(self.n_p, self.p(), self.u) / std::f64::consts::LN_2
    }
}

/// ln P[Bin(n, p) = k] for `0 < p < 1`, allocation-free (issue #379).
/// A small side (`min(k, n-k) <= 32`) sums the binomial coefficient as a
/// product of ratios, so a huge `n` with a small `k` keeps full `f64`
/// accuracy where a log-gamma difference would cancel catastrophically.
/// Otherwise the Stirling series in Kullback-Leibler form,
/// `-n*D(k/n || p) - ln(2*pi*n*a*(1-a))/2` plus the `1/(12m)` corrections
/// through `m^-7` for `m` in `n, k, n-k`: the divergence is taken with
/// `ln_1p`, so a `k` near the mode does not cancel either, and at a side
/// of 33 the first omitted series term is under `1e-13`.
fn ln_pmf(n: usize, p: f64, k: usize) -> f64 {
    if k == 0 {
        return n as f64 * (-p).ln_1p();
    }
    if k == n {
        return n as f64 * p.ln();
    }
    let m = k.min(n - k);
    if m <= 32 {
        let ln_c: f64 = (1..=m).map(|i| ((n - m + i) as f64 / i as f64).ln()).sum();
        return ln_c + k as f64 * p.ln() + (n - k) as f64 * (-p).ln_1p();
    }
    let corr = |m: f64| {
        1.0 / (12.0 * m) - 1.0 / (360.0 * m.powi(3)) + 1.0 / (1260.0 * m.powi(5))
            - 1.0 / (1680.0 * m.powi(7))
    };
    let (nf, kf) = (n as f64, k as f64);
    let a = kf / nf;
    let d = a * ((a - p) / p).ln_1p() + (1.0 - a) * ((p - a) / (1.0 - p)).ln_1p();
    -nf * d - 0.5 * (2.0 * std::f64::consts::PI * nf * a * (1.0 - a)).ln() + corr(nf)
        - corr(kf)
        - corr(nf - kf)
}

/// ln P[Bin(n, p) >= u] summed outward from `u` by the term recurrence.
/// The ratios shrink as `k` grows, so once the next ratio is below 1 the
/// rest of the tail is at most a geometric series in it; the sum stops
/// when that bound is under `1e-15` of what is already summed. Nothing
/// is allocated and nothing is sized by `n`, but this is not a work
/// bound: a `u` near the mode of a huge `n` still sums on the order of
/// the standard deviation in terms.
fn ln_upper(n: usize, p: f64, u: usize) -> f64 {
    let seed = ln_pmf(n, p, u);
    let ratio = |k: usize| (n - k) as f64 / (k + 1) as f64 * (p / (1.0 - p));
    let (mut sum, mut term, mut k) = (1.0f64, 1.0f64, u);
    while k < n {
        term *= ratio(k);
        sum += term;
        k += 1;
        if k < n {
            let r = ratio(k);
            if r < 1.0 && term * r / (1.0 - r) < sum * 1e-15 {
                break;
            }
        }
    }
    seed + sum.ln()
}

/// ln P[Bin(n, p) < u] for `u >= 1`, the mirror of [`ln_upper`]: summed
/// downward from `u - 1`, with the same geometric stopping bound and
/// the same near-mode work limit.
fn ln_below(n: usize, p: f64, u: usize) -> f64 {
    let mut k = u - 1;
    let seed = ln_pmf(n, p, k);
    let ratio = |k: usize| k as f64 / (n - k + 1) as f64 * ((1.0 - p) / p);
    let (mut sum, mut term) = (1.0f64, 1.0f64);
    while k > 0 {
        term *= ratio(k);
        sum += term;
        k -= 1;
        if k > 0 {
            let r = ratio(k);
            if r < 1.0 && term * r / (1.0 - r) < sum * 1e-15 {
                break;
            }
        }
    }
    seed + sum.ln()
}

/// ln P[Bin(n, p) >= u], in log space so 2^-128 is representable.
/// Allocation-free (issue #379): the old form built a factorial table
/// of `n + 1` floats, so a caller-sized huge `n` panicked on capacity
/// overflow (and `n = usize::MAX` wrapped the length to 0), and p = 0
/// or 1 made every term NaN. The smaller side of the mode is summed
/// directly and the other taken as its complement, so neither side is
/// ever `1 - exp(...)` of a value near 1.
fn ln_tail(n: usize, p: f64, u: usize) -> f64 {
    if u == 0 {
        return 0.0;
    }
    if u > n || p <= 0.0 {
        return f64::NEG_INFINITY;
    }
    if p >= 1.0 {
        return 0.0;
    }
    if u as f64 > n as f64 * p {
        ln_upper(n, p, u).min(0.0)
    } else {
        (-ln_below(n, p, u).exp()).ln_1p().min(0.0)
    }
}

/// ln P[Bin(n, p) < u], the complement of [`ln_tail`] computed the same
/// small-side way, so a failure probability of 2^-1000 is a number, not
/// the NaN `1 - exp(ln_tail)` used to give (issue #379).
fn ln_lower(n: usize, p: f64, u: usize) -> f64 {
    if u == 0 {
        return f64::NEG_INFINITY;
    }
    if u > n || p <= 0.0 {
        return 0.0;
    }
    if p >= 1.0 {
        return f64::NEG_INFINITY;
    }
    if u as f64 > n as f64 * p + 1.0 {
        (-ln_upper(n, p, u).exp()).ln_1p().min(0.0)
    } else {
        ln_below(n, p, u).min(0.0)
    }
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
                let mut threshold = (lo * 18_446_744_073_709_551_616.0).min(u64::MAX as f64) as u64;
                // `threshold as f64` can round up past the bisected p
                // (the f64 grid near 2^64 is 2048 wide), which would
                // hand the re-check a p the bisection never admitted.
                while threshold > 0 && threshold as f64 / 18_446_744_073_709_551_616.0 > lo {
                    threshold = threshold.saturating_sub(2048);
                }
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
            // Saturation must end the search, not pin it (issue #306):
            // at r_cap = u32::MAX the saturated value still satisfies
            // `r <= r_cap`, so an infeasible request looped forever.
            // The cap itself is still tried once, as before.
            let next = r.saturating_mul(2);
            if next == r {
                break;
            }
            r = next;
        }
    }
    None
}

/// Lottery value of a vote in round-attempt `attempt`.
///
/// The lottery hashes the *seat*, never the signature bytes. A malicious seat
/// owner can reuse its own one-time keys to make many distinct valid votes
/// for one round; if the signature were hashed, it could keep whichever
/// variant wins and so buy extra tickets, breaking the `n_f` bound. Keyed by
/// seat, each seat has exactly one ticket per (round, block, attempt).
fn lottery(round: u64, block: &Hash, attempt: u32, v: &Vote) -> u64 {
    let d = h(
        "tesseract/vote/alba-lottery",
        &[
            &round.to_le_bytes(),
            block,
            &attempt.to_le_bytes(),
            &v.seat.to_le_bytes(),
        ],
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
    if !p.well_formed() {
        return None;
    }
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
    p.well_formed()
        && cert.attempt < p.r_max
        && cert.votes.len() == p.u
        && cert.votes.windows(2).all(|w| w[0].seat < w[1].seat)
        && cert
            .votes
            .iter()
            .all(|v| lottery(round, block, cert.attempt, v) < p.threshold)
        && cert.votes.iter().all(|v| verify_vote(c, round, block, v))
}

// ------------------------------------------------------------ ALBA Telescope

/// Parameters of the Telescope certificate (ALBA, ePrint 2023/1655, §3).
///
/// Every seat is hashed into one of `n_p` bins. A proof is a start index and
/// a chain of `u` seats: the first seat's bin must equal a hash of the start,
/// each next seat's bin must equal a hash of the chain so far, and the hash
/// of the whole chain must pass a final filter of probability `q`. Seats may
/// repeat; a repeated seat's vote is sent once.
///
/// Soundness (random-oracle model): a fixed sequence of `u` seats satisfies
/// all `u` bin constraints with probability `n_p^-u`, because every
/// constraint is on a fresh hash, and the filter with probability `q`. An
/// adversary with `n_f` valid seats has `n_f^u` sequences, so by a union
/// bound over starts the soundness error is at most
/// `starts * q * (n_f / n_p)^u`. The bound is per (round, block): an
/// adversary that tries `B` candidate blocks gets at most `B` times it.
///
/// Completeness: with `n_p` honest seats in `n_p` bins, the chains from one
/// start form a branching process whose offspring count is the size of a
/// random bin, Binomial(`n_p`, 1/`n_p`). The chance that a start yields a
/// proof is `1 - f^u(1 - q)`, with `f` that distribution's generating
/// function, and starts are independent. `tests::telescope_model_matches`
/// checks the model against the real search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TelescopeParams {
    pub n_p: usize,
    pub n_f: usize,
    /// Chain length: seat references in a proof.
    pub u: usize,
    /// Starting points a prover may try.
    pub starts: u32,
    /// Final filter: the chain hash's first 8 bytes must be below this.
    pub threshold: u64,
}

impl TelescopeParams {
    /// A chain of at least one seat over at least one bin (issue
    /// #304): at `u = 0` an empty certificate can pass the final
    /// filter, and at `n_p = 0` the bin modulo panics. The chooser
    /// never emits either; the fields are public, so search, verify
    /// and the wire decoder all refuse them here.
    pub(crate) fn well_formed(&self) -> bool {
        self.u > 0 && self.n_p > 0
    }

    pub fn q(&self) -> f64 {
        self.threshold as f64 / 18_446_744_073_709_551_616.0
    }

    /// log2 of `starts * q * (n_f / n_p)^u`.
    ///
    /// Hand-built degenerate fields keep the formula's meaning
    /// instead of NaN (issue #381, as `AlbaParams` does since #379;
    /// search, verify and the wire decoder already refuse `u = 0`
    /// and `n_p = 0`, so this is the model helper only). A zero
    /// factor decides the product first: no starts or a filter that
    /// never passes is no soundness error, however the ratio would
    /// have come out. At `u = 0` the ratio term is `(n_f / n_p)^0 =
    /// 1`, even where the ratio itself is 0, infinite or 0/0. With a
    /// positive chain, no adversarial seats make no sequence
    /// (-inf), and no bins against positive seats leave the union
    /// bound vacuous (+inf) rather than a number.
    pub fn soundness_bits(&self) -> f64 {
        if self.starts == 0 || self.threshold == 0 {
            return f64::NEG_INFINITY; // no starts, or no chain passes
        }
        let base = f64::from(self.starts).log2() + self.q().log2();
        if self.u == 0 {
            return base;
        }
        if self.n_f == 0 {
            return f64::NEG_INFINITY; // no adversarial seats, no sequence
        }
        if self.n_p == 0 {
            return f64::INFINITY; // no bins: the bound says nothing
        }
        base + self.u as f64 * (self.n_f as f64 / self.n_p as f64).log2()
    }

    /// Model probability that one start yields a proof.
    pub fn start_success(&self) -> f64 {
        telescope_success(self.n_p, self.u, self.q())
    }

    /// log2 of the probability that no start yields a proof.
    pub fn failure_bits(&self) -> f64 {
        if self.starts == 0 {
            return 0.0; // no starts, failure is certain (issue #381)
        }
        f64::from(self.starts) * (-self.start_success()).ln_1p() / std::f64::consts::LN_2
    }
}

/// `1 - f^u(1 - q)` for offspring Binomial(n, 1/n), iterated on the
/// complement `y = 1 - s` so small probabilities keep their precision.
/// The map is `f(y) = 1 - (1 - y/n)^n`; callers give `q` in `[0, 1]`
/// (the threshold, or the chooser's `2^-40..=1`).
///
/// A huge `u` must not hang the model (issue #367): the plain loop
/// ran `u` times, so `u = usize::MAX` never returned in practice.
/// At most 100,000 steps this is still that exact direct `f64`
/// iteration, bit for bit (the chains chosen in this repo's controls
/// are 14–228; the public fields, and an extreme chooser request,
/// can ask for longer). Past it, iterate directly only until `y` is
/// small and jump the rest in a Fatou coordinate. With
/// `a = (n-1)/(2n)`, `x = a*y` and `z = 1/x`, the map is
/// `x -> x - x^2 + B*x^3 - C*x^4 + D*x^5 - E*x^6 + ...` (the
/// coefficients below are the binomial ones, rescaled), and
/// `Phi(z) = z - (1-B)*ln z + c1/z + c2/z^2 + c3/z^3`, with the
/// `c`s chosen to cancel the `z^-2`, `z^-3` and `z^-4` terms of
/// `Phi(f(z)) - Phi(z)`, advances by `1 + O(z^-5)` a step. The
/// omitted coefficient is at most about 1.89 (worst at `n = 2`;
/// 0.15 at `n = 3`, about 0.01 for large `n`), so jumping only from
/// `z >= 16,384` leaves a summable series-truncation error in `z`
/// of order `1.89/(4*z^4)`, about `1e-17` — far below `f64`
/// resolution in `y`, so ordinary `f64` rounding dominates the
/// total. The regression test checks the jump against direct
/// iteration at feasible large `u`. No cap or truncation of `u`: a
/// huge chain's small probability is computed, not clamped.
fn telescope_success(n: usize, u: usize, q: f64) -> f64 {
    let nf = n as f64;
    let step = |y: f64| -(nf * (-y / nf).ln_1p()).exp_m1();
    if u == 0 {
        return q;
    }
    if n == 0 || q == 0.0 {
        // A positive-length chain over no bins (no honest seats)
        // never succeeds, and neither does a filter that never
        // passes (issue #381). The plain loop gave NaN at n = 0
        // (0 * ln_1p(-inf)); 0 is what the model means. The empty
        // chain above still keeps q, bins or not.
        return 0.0;
    }
    if u <= 100_000 {
        let mut y = q;
        for _ in 0..u {
            y = step(y);
        }
        return y;
    }
    if n == 1 {
        return q; // f(y) = y: one bin, the chain never dies
    }
    let a = (nf - 1.0) / (2.0 * nf);
    // Direct steps until z = 1/(a*y) is large enough for the bound
    // above. From q = 1 this is about 16,384 steps; a smaller q
    // needs fewer, and u > 100,000 always leaves steps to jump.
    let mut y = q;
    let mut done = 0usize;
    while 1.0 / (a * y) < 16_384.0 {
        y = step(y);
        done += 1;
    }
    // |coefficient of y^k| in f is prod_{i<k} (1 - i/n) / k!; B..E
    // are those of x = a*y, so each is divided by a^(k-1).
    let coeff = |k: usize| {
        (0..k).map(|i| 1.0 - i as f64 / nf).product::<f64>()
            / (1..=k).map(|i| i as f64).product::<f64>()
    };
    let (b, c, d, e) = (
        coeff(3) / a.powi(2),
        coeff(4) / a.powi(3),
        coeff(5) / a.powi(4),
        coeff(6) / a.powi(5),
    );
    let p = 1.0 - b;
    let c1 = -b * b - b / 2.0 + c + 0.5;
    let c2 =
        -b.powi(3) / 2.0 - b * b / 4.0 + b * c - 7.0 * b / 12.0 + c / 2.0 - d / 2.0 + 1.0 / 3.0;
    let c3 = -b.powi(4) / 3.0 - b.powi(3) / 6.0 + b * b * c + b * b / 36.0 + b * c / 2.0
        - 2.0 * b * d / 3.0
        - 8.0 * b / 9.0
        - c * c / 3.0
        + 2.0 * c / 3.0
        - d / 2.0
        + e / 3.0
        + 13.0 / 36.0;
    let phi = |z: f64| z - p * z.ln() + c1 / z + c2 / z.powi(2) + c3 / z.powi(3);
    let z0 = 1.0 / (a * y);
    let rest = (u - done) as f64;
    let target = phi(z0) + rest;
    // Phi is z plus a slowly varying correction, so Newton from
    // z0 + rest lands in a few steps; at huge z the correction is
    // under one ulp and the first step is already the answer.
    let mut z = z0 + rest;
    for _ in 0..8 {
        let slope = 1.0 - p / z - c1 / z.powi(2) - 2.0 * c2 / z.powi(3) - 3.0 * c3 / z.powi(4);
        let dz = (target - phi(z)) / slope;
        z += dz;
        if dz == 0.0 {
            break;
        }
    }
    1.0 / (a * z)
}

/// Choose the shortest chain `u` (then the fewest starts) meeting 2^-`sec_bits`
/// soundness and 2^-`rel_bits` honest failure, with at most `start_cap` starts.
pub fn choose_telescope(
    n_p: usize,
    n_f: usize,
    sec_bits: u32,
    rel_bits: u32,
    start_cap: u32,
) -> Option<TelescopeParams> {
    if n_f == 0 || n_f >= n_p || start_cap == 0 {
        // A zero cap admits no starts (issue #375): before this,
        // `rel_bits = 0` needed 0 starts, passed the cap check, and
        // the later `max(1.0)` returned a one-start `Some`.
        return None;
    }
    let rel = f64::from(rel_bits) * std::f64::consts::LN_2;
    let ratio = (n_f as f64 / n_p as f64).log2();
    // Saturating, not `8 * n_p` (issue #306): a large public `n_p`
    // panicked in debug and wrapped the bound in release, even when
    // a short chain was feasible.
    let bound = n_p.saturating_mul(8);
    // Jump to the first chain length the soundness skip admits
    // (issue #375), instead of `continue`-ing over the skipped
    // prefix one `u` at a time: at a narrow ratio that prefix is
    // most of the scan, and when `n_f / n_p` rounds to 1 in `f64`
    // (ratio 0, past 64 security bits) it is the whole saturated
    // bound. At most 64 security bits nothing is skipped
    // (`u * ratio <= 0 <= -sec_bits + 64`). Past that the skipped
    // set is a prefix — `u as f64` is non-decreasing and the ratio
    // is negative — so the division lands within `f64` rounding of
    // its end, and re-checking the existing predicate either way
    // from there makes the landing exact: no candidate the old
    // scan tried is dropped, even where `u as f64` plateaus.
    let skipped = |u: usize| (u as f64) * ratio > -f64::from(sec_bits) + 64.0;
    let mut first = 1usize;
    if sec_bits > 64 {
        if ratio >= 0.0 {
            return None; // every u is skipped
        }
        let est = (-f64::from(sec_bits) + 64.0) / ratio;
        // Compare in f64 before casting: a huge estimate clamps to
        // the bound, and the predicate walks below settle it (a
        // skipped bound means the whole scan was skipped).
        first = if est >= bound as f64 {
            bound
        } else {
            (est.ceil() as usize).max(1)
        };
        while first > 1 && !skipped(first - 1) {
            first -= 1;
        }
        while skipped(first) {
            if first == bound {
                return None;
            }
            first += 1;
        }
    }
    for u in first..=bound {
        let mut best: Option<TelescopeParams> = None;
        // q from 1 down to 2^-40 in quarter-powers of two.
        for k in 0..=160 {
            let q = 2f64.powf(-(k as f64) / 4.0);
            let threshold = (q * 18_446_744_073_709_551_616.0).min(u64::MAX as f64) as u64;
            let y = telescope_success(n_p, u, q);
            if y <= 0.0 {
                if k == 0 {
                    return None; // longer chains succeed no oftener, below
                }
                break;
            }
            let starts = (rel / -(-y).ln_1p()).ceil();
            if starts > f64::from(start_cap) {
                if k == 0 {
                    // Even q = 1 needs more starts than the cap, and
                    // no larger u can fit either (issue #375): a
                    // chain's success does not increase with its
                    // length. Here n_p >= 2 (0 < n_f < n_p), each
                    // direct step 1 - (1 - y/n)^n is at most y, and
                    // past 100,000 steps the Fatou jump computes the
                    // same decreasing probability — the f64 values
                    // across that boundary, at plateaus and at huge
                    // u, are pinned non-increasing in
                    // tests/telescope_chooser_scan.rs, and the
                    // smaller-q break just below already rests on
                    // the same model monotonicity. This is the same
                    // exact-q gate the old scan broke the inner loop
                    // on, before any rounded-threshold candidate,
                    // so no candidate it could accept is dropped.
                    // rel_bits = 0 needs 0 starts and never exits
                    // here. Not a work bound: a request that stays
                    // feasible at the cap for very many chain
                    // lengths still scans them.
                    return None;
                }
                break; // smaller q only needs more starts
            }
            let cand = TelescopeParams {
                n_p,
                n_f,
                u,
                starts: starts.max(1.0) as u32,
                threshold,
            };
            if cand.soundness_bits() <= -f64::from(sec_bits)
                && cand.failure_bits() <= -f64::from(rel_bits)
                && best.is_none_or(|b| cand.starts < b.starts)
            {
                best = Some(cand);
            }
        }
        if best.is_some() {
            return best;
        }
    }
    None
}

fn tele_bin(n_p: usize, round: u64, block: &Hash, seat: u32) -> usize {
    let d = h(
        "tesseract/vote/telescope-bin",
        &[&round.to_le_bytes(), block, &seat.to_le_bytes()],
    );
    (u128::from_le_bytes(d[..16].try_into().unwrap()) % n_p as u128) as usize
}

fn tele_target(n_p: usize, c: &Hash) -> usize {
    (u128::from_le_bytes(c[..16].try_into().unwrap()) % n_p as u128) as usize
}

fn tele_start(round: u64, block: &Hash, start: u32) -> Hash {
    h(
        "tesseract/vote/telescope-start",
        &[&round.to_le_bytes(), block, &start.to_le_bytes()],
    )
}

fn tele_step(c: &Hash, seat: u32) -> Hash {
    h("tesseract/vote/telescope-step", &[c, &seat.to_le_bytes()])
}

fn tele_final(c: &Hash) -> u64 {
    let d = h("tesseract/vote/telescope-final", &[c]);
    u64::from_le_bytes(d[..8].try_into().unwrap())
}

/// Search for a Telescope chain over `seats` (distinct, all holding valid
/// votes). Returns the start and the chain, plus the number of chain hashes
/// computed (the prover's work). Seats past `u16::MAX` are not searched
/// (issue #372): a chain seat is a 2-byte wire reference, so the verifier
/// refuses them and the encoder returns `None` — a committee past 65,536
/// seats otherwise got `Some` certificates that could never verify or be
/// encoded. Filtered, not refused whole, as the prover already drops
/// duplicate seats: one unreferenceable vote must not cost a certificate
/// the in-range votes can still make, and a set with nothing in range is
/// the `None` every caller already handles. In-range seats keep their
/// order, so an ordinary search's chain and work count are unchanged.
pub fn telescope_search(
    p: &TelescopeParams,
    round: u64,
    block: &Hash,
    seats: &[u32],
) -> (Option<(u32, Vec<u32>)>, u64) {
    if !p.well_formed() {
        return (None, 0);
    }
    // Sparse bins, keyed only by the bins seats actually occupy, and
    // no path preallocation (issue #357): the dense
    // `vec![Vec::new(); p.n_p]` and `Vec::with_capacity(p.u)` panicked
    // on capacity overflow for hand-built huge dimensions before any
    // work, even with a handful of seats. Seats keep input order
    // within a bin, so the search order, chain and work count are the
    // dense search's exactly. Not a work bound: a chain that actually
    // survives many steps still costs that work.
    let mut bins: std::collections::HashMap<usize, Vec<u32>> = std::collections::HashMap::new();
    for &s in seats.iter().filter(|&&s| s <= u32::from(u16::MAX)) {
        bins.entry(tele_bin(p.n_p, round, block, s))
            .or_default()
            .push(s);
    }
    let mut work = 0u64;
    let mut path = Vec::new();
    for start in 0..p.starts {
        let c = tele_start(round, block, start);
        if dfs(p, &bins, &c, &mut path, &mut work) {
            return (Some((start, path)), work);
        }
    }
    (None, work)
}

/// Depth-first search from one start, on an explicit stack (issue
/// #363): the recursive form spent one call frame per chain step, so
/// a hand-built chain that actually survived many steps — one bin,
/// one seat, `u = 100_000` — aborted the process on stack overflow
/// before the final filter was ever checked. The traversal is the
/// recursive one's exactly: seats in input order within a bin, the
/// same backtracking and work count, and the threshold checked only
/// at `path.len() == p.u`. Not a work bound: a surviving chain still
/// costs its hashes, and branching can still be exponential in `u`.
fn dfs(
    p: &TelescopeParams,
    bins: &std::collections::HashMap<usize, Vec<u32>>,
    c: &Hash,
    path: &mut Vec<u32>,
    work: &mut u64,
) -> bool {
    if path.len() == p.u {
        return tele_final(c) < p.threshold;
    }
    let Some(seats) = bins.get(&tele_target(p.n_p, c)) else {
        return false;
    };
    // One frame per chain step being tried: the hash before the step,
    // the bin it targets, and the next seat in that bin to try. The
    // root frame has no seat in `path`; every deeper frame has one.
    let mut stack: Vec<(Hash, &[u32], usize)> = vec![(*c, seats, 0)];
    while !stack.is_empty() {
        let step = {
            let (c, seats, next) = stack.last_mut().unwrap();
            match seats.get(*next) {
                Some(&s) => {
                    *next += 1;
                    Some((*c, s))
                }
                None => None,
            }
        };
        let Some((c, s)) = step else {
            // Bin exhausted: backtrack, dropping the seat that led
            // here (the root frame led from no seat).
            let root = stack.len() == 1;
            stack.pop();
            if !root {
                path.pop();
            }
            continue;
        };
        *work += 1;
        let next = tele_step(&c, s);
        path.push(s);
        if path.len() == p.u {
            if tele_final(&next) < p.threshold {
                return true;
            }
            path.pop();
        } else if let Some(seats) = bins.get(&tele_target(p.n_p, &next)) {
            stack.push((next, seats, 0));
        } else {
            path.pop();
        }
    }
    false
}

/// A vote as a certificate carries it: full ([`Vote`]) or short
/// ([`ShortVote`], checked against a registered period anchor).
pub trait Ballot: Clone {
    fn seat(&self) -> u32;
    fn wire_len(&self) -> usize;
    /// Append the wire form (`wire_len` bytes). None, appending
    /// nothing, when a fixed-width field cannot carry the value
    /// (issue #433: a full vote's hash-KES offset past `u32` used to
    /// truncate to the low offset's bytes, which the strict decoder
    /// accepts as that other vote).
    fn encode_to(&self, out: &mut Vec<u8>) -> Option<()>;
}

impl Ballot for Vote {
    fn seat(&self) -> u32 {
        self.seat
    }
    fn wire_len(&self) -> usize {
        self.encoded_len()
    }
    fn encode_to(&self, out: &mut Vec<u8>) -> Option<()> {
        u32::try_from(self.sig.offset).ok()?;
        // The four node counts are one byte each: past 255 the count
        // wraps while every node is still written, so the bytes no
        // longer name this vote either.
        for part in [
            &self.sig.wots,
            &self.sig.bottom_path,
            &self.sig.top_wots,
            &self.sig.top_path,
        ] {
            u8::try_from(part.len()).ok()?;
        }
        self.encode(out);
        Some(())
    }
}

#[derive(Clone, Debug)]
pub struct TelescopeCert<V = Vote> {
    pub start: u32,
    /// The chain: `u` seat references, repeats allowed.
    pub chain: Vec<u32>,
    /// One vote per distinct seat in the chain, in increasing seat order.
    pub votes: Vec<V>,
}

impl<V: Ballot> TelescopeCert<V> {
    /// start (4 bytes), 2-byte seat references (committees of at most
    /// 65,536 seats), then the distinct votes.
    pub fn encoded_len(&self) -> usize {
        4 + 2 * self.chain.len() + self.votes.iter().map(Ballot::wire_len).sum::<usize>()
    }
}

/// Build a Telescope certificate from valid votes (already verified by the
/// caller). None with probability at most `2^failure_bits` for `n_p`
/// votes a chain can reference (seats at most `u16::MAX`, issue #372).
pub fn prove_telescope<V: Ballot>(
    p: &TelescopeParams,
    round: u64,
    block: &Hash,
    votes: &[V],
) -> Option<TelescopeCert<V>> {
    let mut by_seat: Vec<&V> = votes.iter().collect();
    by_seat.sort_by_key(|v| v.seat());
    by_seat.dedup_by_key(|v| v.seat());
    let seats: Vec<u32> = by_seat.iter().map(|v| v.seat()).collect();
    let (Some((start, chain)), _) = telescope_search(p, round, block, &seats) else {
        return None;
    };
    let mut used = chain.clone();
    used.sort_unstable();
    used.dedup();
    let votes = used
        .iter()
        .map(|s| (*by_seat[seats.binary_search(s).unwrap()]).clone())
        .collect();
    Some(TelescopeCert {
        start,
        chain,
        votes,
    })
}

/// The structural and hash checks of a Telescope certificate: start in
/// range, exactly `u` references, distinct increasing votes all referenced,
/// every bin constraint and the final filter. Each vote's signature is then
/// checked with `check`.
pub fn verify_telescope_with<V: Ballot>(
    p: &TelescopeParams,
    round: u64,
    block: &Hash,
    cert: &TelescopeCert<V>,
    check: impl Fn(&V) -> bool,
) -> bool {
    if !p.well_formed()
        || cert.start >= p.starts
        || cert.chain.len() != p.u
        || !cert.votes.windows(2).all(|w| w[0].seat() < w[1].seat())
        || cert.votes.iter().any(|v| v.seat() > u32::from(u16::MAX))
    {
        return false;
    }
    let seats: Vec<u32> = cert.votes.iter().map(|v| v.seat()).collect();
    let mut referenced = vec![false; seats.len()];
    let mut ch = tele_start(round, block, cert.start);
    for &s in &cert.chain {
        let Ok(i) = seats.binary_search(&s) else {
            return false;
        };
        referenced[i] = true;
        if tele_bin(p.n_p, round, block, s) != tele_target(p.n_p, &ch) {
            return false;
        }
        ch = tele_step(&ch, s);
    }
    tele_final(&ch) < p.threshold && referenced.iter().all(|&r| r) && cert.votes.iter().all(check)
}

/// Verify a Telescope certificate of full votes.
pub fn verify_telescope(
    c: &Committee,
    p: &TelescopeParams,
    round: u64,
    block: &Hash,
    cert: &TelescopeCert,
) -> bool {
    verify_telescope_with(p, round, block, cert, |v| verify_vote(c, round, block, v))
}

// ------------------------------------------------------------ short votes

/// Period anchors the verifier has accepted, one per (public key, KES
/// period).
///
/// In a deployment this is ledger state: each seat registers its anchor once
/// per period, like an iVRF commitment, and every node holds the same book.
/// The first valid anchor for a (key, period) wins. A seat that reuses its
/// top one-time key to certify a second bottom root cannot replace it, so all
/// verifiers check a seat's votes against the same root. Keyed by the public
/// key, not the seat (issue #319, as the ledger's header anchors are): a
/// book that outlives a committee rotation must neither verify a retired
/// seat-holder's short votes under the new committee nor refuse the
/// successor's anchor as a conflict.
#[derive(Clone, Debug, Default)]
pub struct AnchorBook {
    anchors: std::collections::HashMap<(Hash, u32), hashkes::PeriodAnchor>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorError {
    UnknownSeat,
    Invalid,
    /// A different anchor is already registered for this key and period.
    Conflict,
}

impl AnchorBook {
    pub fn register(
        &mut self,
        c: &Committee,
        seat: u32,
        a: hashkes::PeriodAnchor,
    ) -> Result<(), AnchorError> {
        let pk = c.keys.get(seat as usize).ok_or(AnchorError::UnknownSeat)?;
        if !hashkes::verify_anchor(pk, c.max_periods, &a) {
            return Err(AnchorError::Invalid);
        }
        match self.anchors.get(&(*pk, a.period)) {
            Some(old) if *old == a => Ok(()),
            Some(_) => Err(AnchorError::Conflict),
            None => {
                self.anchors.insert((*pk, a.period), a);
                Ok(())
            }
        }
    }

    pub fn get(&self, pk: &Hash, period: u32) -> Option<&hashkes::PeriodAnchor> {
        self.anchors.get(&(*pk, period))
    }
}

/// The anchor `key` publishes for the period containing `round`,
/// without evolving the key (issue #345): a seat registers a later
/// period's anchor ahead of time, and evolution is irreversible, so
/// evolving here destroyed every earlier period's voting key.
/// `None` for a period already past or beyond the key's lifetime.
pub fn anchor_for(
    key: &mut HashKesSecret,
    c: &Committee,
    round: u64,
) -> Option<hashkes::PeriodAnchor> {
    let (period, _) = c.position(round)?;
    if period == key.period() {
        // The current period's anchor comes from the bottom tree the
        // key signs with, built once (mirrors `KesKey::anchor_at`).
        Some(key.anchor())
    } else {
        key.anchor_at(period)
    }
}

/// A vote without its per-period half: seat plus the slot signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortVote {
    pub seat: u32,
    pub sig: hashkes::SlotSig,
}

impl ShortVote {
    pub fn encode(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.seat.to_le_bytes());
        self.sig.encode(out);
    }

    pub fn encoded_len(&self) -> usize {
        4 + self.sig.encoded_len()
    }
}

impl Ballot for ShortVote {
    fn seat(&self) -> u32 {
        self.seat
    }
    fn wire_len(&self) -> usize {
        self.encoded_len()
    }
    fn encode_to(&self, out: &mut Vec<u8>) -> Option<()> {
        // No offset is sent; the two node counts are one byte each,
        // refused past 255 as the full vote's are.
        for part in [&self.sig.wots, &self.sig.bottom_path] {
            u8::try_from(part.len()).ok()?;
        }
        self.encode(out);
        Some(())
    }
}

impl From<&Vote> for ShortVote {
    fn from(v: &Vote) -> Self {
        ShortVote {
            seat: v.seat,
            sig: v.sig.slot_part(),
        }
    }
}

/// Check a short vote against the seat's registered anchor for the round's
/// period. Fails if no anchor is registered.
pub fn verify_short_vote(
    c: &Committee,
    book: &AnchorBook,
    round: u64,
    block: &Hash,
    v: &ShortVote,
) -> bool {
    let Some((period, offset)) = c.position(round) else {
        return false;
    };
    let Some(pk) = c.keys.get(v.seat as usize) else {
        return false;
    };
    let Some(a) = book.get(pk, period) else {
        return false;
    };
    hashkes::verify_slot(
        a,
        c.rounds_per_period,
        period,
        offset,
        &vote_message(c.scheme_id, round, block),
        &v.sig,
    )
}

/// Verify a Telescope certificate of short votes against registered anchors.
pub fn verify_telescope_short(
    c: &Committee,
    book: &AnchorBook,
    p: &TelescopeParams,
    round: u64,
    block: &Hash,
    cert: &TelescopeCert<ShortVote>,
) -> bool {
    verify_telescope_with(p, round, block, cert, |v| {
        verify_short_vote(c, book, round, block, v)
    })
}

// ------------------------------------------------------ descendant support

/// A ballot that supports the certified block through a descendant: the
/// vote signs `block`, which must be the certified block or descend from
/// it. GRANDPA's rule — a vote for a block counts for all its ancestors —
/// carried into a certificate. `descends` decides descent: from the
/// verifier's own block store, or from the headers shipped with the
/// certificate (`justification::Justification::oracle`), as GRANDPA's
/// justifications ship them.
#[derive(Clone, Debug)]
pub struct Support<V = Vote> {
    pub block: Hash,
    pub vote: V,
}

impl<V: Ballot> Ballot for Support<V> {
    fn seat(&self) -> u32 {
        self.vote.seat()
    }
    fn wire_len(&self) -> usize {
        32 + self.vote.wire_len()
    }
    fn encode_to(&self, out: &mut Vec<u8>) -> Option<()> {
        let mut inner = Vec::new();
        self.vote.encode_to(&mut inner)?;
        out.extend_from_slice(&self.block);
        out.extend_from_slice(&inner);
        Some(())
    }
}

/// Verify a descendant-support certificate of full votes for `target`.
/// `descends(target, b)` must say whether `b` is `target` or a descendant.
/// The Telescope hashes are keyed by `target`, never by the voted blocks,
/// so a seat cannot grind its choice of descendant for extra tickets.
pub fn verify_telescope_support(
    c: &Committee,
    p: &TelescopeParams,
    round: u64,
    target: &Hash,
    cert: &TelescopeCert<Support>,
    descends: impl Fn(&Hash, &Hash) -> bool,
) -> bool {
    verify_telescope_with(p, round, target, cert, |s| {
        descends(target, &s.block) && verify_vote(c, round, &s.block, &s.vote)
    })
}

/// The short-vote form of [`verify_telescope_support`].
pub fn verify_telescope_support_short(
    c: &Committee,
    book: &AnchorBook,
    p: &TelescopeParams,
    round: u64,
    target: &Hash,
    cert: &TelescopeCert<Support<ShortVote>>,
    descends: impl Fn(&Hash, &Hash) -> bool,
) -> bool {
    verify_telescope_with(p, round, target, cert, |s| {
        descends(target, &s.block) && verify_short_vote(c, book, round, &s.block, &s.vote)
    })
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

    #[test]
    fn lottery_ignores_signature_bytes() {
        let (c, mut ks) = committee(2, 8);
        let b = [4u8; 32];
        let v = cast(&mut ks[0], &c, 0, 1, &b).unwrap();
        let mut w = v.clone();
        w.sig.wots[0][0] ^= 1;
        assert_eq!(lottery(1, &b, 0, &v), lottery(1, &b, 0, &w));
    }

    #[test]
    fn telescope_params_meet_both_bounds() {
        for (n_p, n_f) in [(450, 350), (450, 300), (375, 125), (900, 500)] {
            let p = choose_telescope(n_p, n_f, 128, 40, 1 << 16).expect("feasible");
            assert!(p.soundness_bits() <= -128.0, "{p:?}");
            assert!(p.failure_bits() <= -40.0, "{p:?}");
            if n_p - n_f >= n_p / 3 {
                // Wide gaps: shorter chain than the lottery's reveal count.
                // At narrow gaps the chain can be longer, but seats repeat in
                // it, so bytes are compared by measurement (examples/certs.rs).
                let l = choose_params(n_p, n_f, 128, 40, 1 << 16).unwrap();
                assert!(p.u < l.u, "{p:?} {l:?}");
            }
        }
        assert!(choose_telescope(100, 100, 128, 40, 1 << 10).is_none());
    }

    #[test]
    fn pruned_chooser_matches_the_old_scan() {
        // Issue #375: the pre-fix scan, verbatim, as the reference
        // the skip jump and the infeasible-at-cap exit must agree
        // with. A zero cap is the one deliberate difference (the
        // old scan returned a one-start Some at rel_bits = 0), so
        // the grid keeps caps positive. It crosses the skip
        // boundary (65 and 128 bits, a ratio of exactly -1, narrow
        // and wide ratios), rel_bits = 0, and caps that admit,
        // starve and saturate the scan.
        fn old(
            n_p: usize,
            n_f: usize,
            sec_bits: u32,
            rel_bits: u32,
            start_cap: u32,
        ) -> Option<TelescopeParams> {
            if n_f == 0 || n_f >= n_p {
                return None;
            }
            let rel = f64::from(rel_bits) * std::f64::consts::LN_2;
            let ratio = (n_f as f64 / n_p as f64).log2();
            for u in 1..=n_p.saturating_mul(8) {
                if (u as f64) * ratio > -f64::from(sec_bits) + 64.0 {
                    continue;
                }
                let mut best: Option<TelescopeParams> = None;
                for k in 0..=160 {
                    let q = 2f64.powf(-(k as f64) / 4.0);
                    let threshold = (q * 18_446_744_073_709_551_616.0).min(u64::MAX as f64) as u64;
                    let y = telescope_success(n_p, u, q);
                    if y <= 0.0 {
                        break;
                    }
                    let starts = (rel / -(-y).ln_1p()).ceil();
                    if starts > f64::from(start_cap) {
                        break;
                    }
                    let cand = TelescopeParams {
                        n_p,
                        n_f,
                        u,
                        starts: starts.max(1.0) as u32,
                        threshold,
                    };
                    if cand.soundness_bits() <= -f64::from(sec_bits)
                        && cand.failure_bits() <= -f64::from(rel_bits)
                        && best.is_none_or(|b| cand.starts < b.starts)
                    {
                        best = Some(cand);
                    }
                }
                if best.is_some() {
                    return best;
                }
            }
            None
        }
        let mut cases = 0;
        for (n_p, n_f) in [
            (2, 1),
            (3, 2),
            (10, 5),
            (10, 9),
            (54, 20),
            (100, 50),
            (100, 99),
            (100, 1),
        ] {
            for sec in [16, 65, 128] {
                for cap in [1, 64, 1 << 16] {
                    cases += 1;
                    assert_eq!(
                        choose_telescope(n_p, n_f, sec, 40, cap),
                        old(n_p, n_f, sec, 40, cap),
                        "n_p={n_p} n_f={n_f} sec={sec} cap={cap}"
                    );
                }
            }
        }
        // Exactly 64 security bits (nothing skipped) and 256.
        for (n_p, n_f, sec, rel, cap) in [
            (30, 13, 64, 20, 1 << 16),
            (100, 50, 64, 40, 1),
            (54, 20, 256, 40, 1 << 16),
            (10, 5, 256, 0, 64),
            (10, 5, 128, 0, 64),
            (10, 9, 65, 0, 1),
            (54, 20, 16, 8, 64),
            (54, 20, 128, 8, 1 << 16),
        ] {
            cases += 1;
            assert_eq!(
                choose_telescope(n_p, n_f, sec, rel, cap),
                old(n_p, n_f, sec, rel, cap),
                "n_p={n_p} n_f={n_f} sec={sec} rel={rel} cap={cap}"
            );
        }
        assert_eq!(cases, 80);
    }

    #[test]
    fn telescope_model_matches() {
        // The branching-process model predicts the chance that one start
        // yields a proof; measure it with the real hashes over many rounds.
        let p = TelescopeParams {
            n_p: 200,
            n_f: 100,
            u: 40,
            starts: 1,
            threshold: u64::MAX / 4,
        };
        let seats: Vec<u32> = (0..200).collect();
        let trials = 4000;
        let hits = (0..trials)
            .filter(|&r| telescope_search(&p, r, &[0; 32], &seats).0.is_some())
            .count();
        let measured = hits as f64 / trials as f64;
        let model = p.start_success();
        let sd = (model * (1.0 - model) / trials as f64).sqrt();
        assert!(
            (measured - model).abs() < 5.0 * sd + 0.005,
            "model {model:.4} measured {measured:.4}"
        );
    }

    fn small_tele() -> (Committee, Vec<HashKesSecret>, TelescopeParams) {
        let (c, ks) = committee(60, 8);
        let p = choose_telescope(54, 20, 16, 8, 64).expect("feasible");
        (c, ks, p)
    }

    #[test]
    fn telescope_cert_proves_and_verifies() {
        let (c, mut ks, p) = small_tele();
        let b = [9u8; 32];
        let votes: Vec<Vote> = (0..54)
            .map(|i| cast(&mut ks[i], &c, i as u32, 2, &b).unwrap())
            .collect();
        let cert = prove_telescope(&p, 2, &b, &votes).expect("honest set certifies");
        assert_eq!(cert.chain.len(), p.u);
        assert!(cert.votes.len() <= p.u);
        assert!(verify_telescope(&c, &p, 2, &b, &cert));
        assert!(!verify_telescope(&c, &p, 3, &b, &cert));
        assert!(!verify_telescope(&c, &p, 2, &[1u8; 32], &cert));
    }

    #[test]
    fn telescope_rejects_tampering() {
        let (c, mut ks, p) = small_tele();
        let b = [9u8; 32];
        let votes: Vec<Vote> = (0..54)
            .map(|i| cast(&mut ks[i], &c, i as u32, 2, &b).unwrap())
            .collect();
        let cert = prove_telescope(&p, 2, &b, &votes).unwrap();
        let mut t = cert.clone();
        t.start = p.starts;
        assert!(!verify_telescope(&c, &p, 2, &b, &t), "start out of range");
        let mut t = cert.clone();
        t.chain.pop();
        assert!(!verify_telescope(&c, &p, 2, &b, &t), "short chain");
        let mut t = cert.clone();
        let unused = votes
            .iter()
            .find(|v| !cert.chain.contains(&v.seat))
            .unwrap();
        t.votes.push(unused.clone());
        t.votes.sort_by_key(|v| v.seat);
        assert!(!verify_telescope(&c, &p, 2, &b, &t), "unreferenced vote");
        let mut t = cert.clone();
        t.votes.remove(0);
        assert!(!verify_telescope(&c, &p, 2, &b, &t), "missing vote");
        let mut t = cert.clone();
        t.votes[0].sig.wots[0][0] ^= 1;
        assert!(!verify_telescope(&c, &p, 2, &b, &t), "forged signature");
        let mut t = cert.clone();
        let other = votes
            .iter()
            .find(|v| !cert.chain.contains(&v.seat))
            .unwrap();
        let old = t.chain[0];
        t.chain[0] = other.seat;
        t.votes.retain(|v| t.chain.contains(&v.seat));
        t.votes.push(other.clone());
        t.votes.sort_by_key(|v| v.seat);
        t.votes.dedup_by_key(|v| v.seat);
        if !t.chain.contains(&old) {
            assert!(!verify_telescope(&c, &p, 2, &b, &t), "chain substitution");
        }
    }

    #[test]
    fn telescope_adversary_below_nf_cannot_certify() {
        let (c, mut ks, p) = small_tele();
        for round in 0..4u64 {
            let b = [round as u8; 32];
            let votes: Vec<Vote> = (0..p.n_f)
                .map(|i| cast(&mut ks[i], &c, i as u32, round, &b).unwrap())
                .collect();
            assert!(prove_telescope(&p, round, &b, &votes).is_none());
        }
    }

    #[test]
    fn short_votes_need_a_registered_anchor() {
        let (c, mut ks) = committee(3, 8);
        let b = [5u8; 32];
        let mut book = AnchorBook::default();
        let v = cast(&mut ks[0], &c, 0, 9, &b).unwrap();
        let sv = ShortVote::from(&v);
        assert!(!verify_short_vote(&c, &book, 9, &b, &sv), "no anchor yet");
        let a = anchor_for(&mut ks[0], &c, 9).unwrap();
        assert_eq!(
            book.register(&c, 1, a.clone()),
            Err(AnchorError::Invalid),
            "wrong seat's key"
        );
        assert_eq!(
            book.register(&c, 7, a.clone()),
            Err(AnchorError::UnknownSeat)
        );
        assert_eq!(book.register(&c, 0, a.clone()), Ok(()));
        assert_eq!(book.register(&c, 0, a.clone()), Ok(()), "idempotent");
        assert!(verify_short_vote(&c, &book, 9, &b, &sv));
        assert!(!verify_short_vote(&c, &book, 10, &b, &sv), "round bound");
        assert!(
            !verify_short_vote(&c, &book, 9, &[6u8; 32], &sv),
            "block bound"
        );
        let mut other = sv.clone();
        other.seat = 1;
        assert!(!verify_short_vote(&c, &book, 9, &b, &other), "seat bound");
        // Period 0's anchor does not cover period 1 rounds.
        assert!(!verify_short_vote(&c, &book, 1, &b, &sv));
        assert!(sv.encoded_len() < v.encoded_len());
    }

    #[test]
    fn telescope_over_short_votes() {
        let (c, mut ks, p) = small_tele();
        let b = [9u8; 32];
        let mut book = AnchorBook::default();
        let mut votes = Vec::new();
        for (i, k) in ks.iter_mut().enumerate().take(54) {
            let a = anchor_for(k, &c, 2).unwrap();
            book.register(&c, i as u32, a).unwrap();
            votes.push(ShortVote::from(&cast(k, &c, i as u32, 2, &b).unwrap()));
        }
        let cert = prove_telescope(&p, 2, &b, &votes).expect("honest set certifies");
        assert!(verify_telescope_short(&c, &book, &p, 2, &b, &cert));
        assert!(
            !verify_telescope_short(&c, &AnchorBook::default(), &p, 2, &b, &cert),
            "anchors required"
        );
        let mut t = cert.clone();
        t.votes[0].sig.wots[0][0] ^= 1;
        assert!(!verify_telescope_short(&c, &book, &p, 2, &b, &t));
    }

    /// Blocks 10..=13 form one chain (10 <- 11 <- 12 <- 13); 20 is a rival
    /// of 11 on another branch. `descends(a, b)`: b is a or below a.
    fn toy_descends(a: &Hash, b: &Hash) -> bool {
        let (a, b) = (a[0], b[0]);
        a == b || ((10..=13).contains(&a) && b > a && b <= 13)
    }

    #[test]
    fn support_cert_counts_votes_for_descendants() {
        let (c, mut ks, p) = small_tele();
        let target = [11u8; 32];
        // The honest seats split their votes across the target and two of
        // its descendants: no single block has n_p exact votes.
        let votes: Vec<Support> = (0..54)
            .map(|i| {
                let b = [[11u8, 12, 13][i % 3]; 32];
                Support {
                    block: b,
                    vote: cast(&mut ks[i], &c, i as u32, 2, &b).unwrap(),
                }
            })
            .collect();
        let exact: Vec<Vote> = votes
            .iter()
            .filter(|s| s.block == target)
            .map(|s| s.vote.clone())
            .collect();
        assert!(exact.len() < p.n_f, "exact-target votes alone are too few");
        assert!(prove_telescope(&p, 2, &target, &exact).is_none());
        let cert = prove_telescope(&p, 2, &target, &votes).expect("support certifies");
        assert!(verify_telescope_support(
            &c,
            &p,
            2,
            &target,
            &cert,
            toy_descends
        ));
        // An ancestor is certified by the same votes; a descendant is not
        // (votes for its ancestor do not support it), nor is a rival branch.
        assert!(prove_telescope(&p, 2, &[10u8; 32], &votes)
            .is_some_and(|c2| verify_telescope_support(&c, &p, 2, &[10u8; 32], &c2, toy_descends)));
        assert!(!verify_telescope_support(
            &c,
            &p,
            2,
            &[20u8; 32],
            &cert,
            toy_descends
        ));
        assert!(!verify_telescope_support(
            &c,
            &p,
            3,
            &target,
            &cert,
            toy_descends
        ));
        assert_eq!(
            cert.encoded_len(),
            4 + 2 * p.u
                + cert
                    .votes
                    .iter()
                    .map(|s| 32 + s.vote.encoded_len())
                    .sum::<usize>()
        );
    }

    #[test]
    fn support_cert_rejects_off_branch_and_relabelled_votes() {
        let (c, mut ks, p) = small_tele();
        let target = [11u8; 32];
        let votes: Vec<Support> = (0..54)
            .map(|i| Support {
                block: [12u8; 32],
                vote: cast(&mut ks[i], &c, i as u32, 2, &[12u8; 32]).unwrap(),
            })
            .collect();
        let cert = prove_telescope(&p, 2, &target, &votes).unwrap();
        assert!(verify_telescope_support(
            &c,
            &p,
            2,
            &target,
            &cert,
            toy_descends
        ));
        // Relabel one vote as a vote for the rival block: the signature no
        // longer matches, and the rival is not below the target either.
        let mut t = cert.clone();
        t.votes[0].block = [20u8; 32];
        assert!(!verify_telescope_support(
            &c,
            &p,
            2,
            &target,
            &t,
            toy_descends
        ));
        // Relabel as the target itself: descent holds, signature fails.
        let mut t = cert.clone();
        t.votes[0].block = target;
        assert!(!verify_telescope_support(
            &c,
            &p,
            2,
            &target,
            &t,
            toy_descends
        ));
        // A verifier that does not know the descendant refuses the vote.
        assert!(!verify_telescope_support(
            &c,
            &p,
            2,
            &target,
            &cert,
            |a, b| a == b
        ));
    }

    #[test]
    fn support_cert_adversary_below_nf_cannot_certify() {
        let (c, mut ks, p) = small_tele();
        for round in 0..4u64 {
            let target = [10u8; 32];
            // At most n_f seats, each on some block of the target's branch.
            let votes: Vec<Support> = (0..p.n_f)
                .map(|i| {
                    let b = [10 + (i % 4) as u8; 32];
                    Support {
                        block: b,
                        vote: cast(&mut ks[i], &c, i as u32, round, &b).unwrap(),
                    }
                })
                .collect();
            assert!(prove_telescope(&p, round, &target, &votes).is_none());
        }
    }

    #[test]
    fn support_cert_over_short_votes() {
        let (c, mut ks, p) = small_tele();
        let target = [11u8; 32];
        let mut book = AnchorBook::default();
        let mut votes = Vec::new();
        for (i, k) in ks.iter_mut().enumerate().take(54) {
            book.register(&c, i as u32, anchor_for(k, &c, 2).unwrap())
                .unwrap();
            let b = [[11u8, 13][i % 2]; 32];
            votes.push(Support {
                block: b,
                vote: ShortVote::from(&cast(k, &c, i as u32, 2, &b).unwrap()),
            });
        }
        let cert = prove_telescope(&p, 2, &target, &votes).expect("certifies");
        assert!(verify_telescope_support_short(
            &c,
            &book,
            &p,
            2,
            &target,
            &cert,
            toy_descends
        ));
        assert!(!verify_telescope_support_short(
            &c,
            &AnchorBook::default(),
            &p,
            2,
            &target,
            &cert,
            toy_descends
        ));
    }
}
