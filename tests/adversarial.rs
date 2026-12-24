//! Adversarial robustness (SPEC §6a): what a node does with hostile bytes.
//!
//! Automated, increasingly AI-driven, bug-hunting goes after the code that
//! parses untrusted input. These tests do the same, deterministically, so a
//! regression shows up in CI:
//!
//! * **Round trip.** Headers and blocks decode back to what was encoded
//!   in every era and KES scheme; standalone registrations, votes,
//!   anchors, plain and descendant-support certificates, justifications,
//!   full-collection, lottery and Peras certificates and Substrate headers do so
//!   in their own fixtures.
//! * **Bit sweeps.** Masks `0x01`, `0x80` and `0xff` at every byte of a
//!   valid header, vote, anchor, short plain and full plain certificate
//!   (the full-vote form every-byte since issue #213, and every single
//!   bit of it in an ignored extended test, issue #228), at
//!   every byte of each of the four Peras certificate envelopes (plain
//!   and Telescope, full and short), of the plain envelopes again with
//!   unequal seat weights above the quorum (issue #205), of the two
//!   Telescope envelopes at
//!   the 64-bit parameters of `peras.rs`'s own test (issue #207), at
//!   every byte of each standalone registration form (issue #190), and
//!   the low bit at a spread sample
//!   (limit 1,500) of an encoded block, never yield something the node
//!   accepts: the decoder refuses it, or it decodes to a *different*
//!   value that validation rejects. A standalone commitment is the
//!   stated exception: unauthenticated by design (SPEC §12 Gap), its
//!   changed decodes are pinned as legitimate, not rejected.
//!   Descendant-support certificates, justifications and
//!   full-collection and lottery certificates are not bit-swept.
//! * **Truncation and padding**, for the messages pinned that way: headers,
//!   standalone registrations, votes, short votes, anchors, short plain
//!   and support certificates,
//!   justifications, lottery and Peras certificates, Substrate headers
//!   and AURA seals. A full-collection certificate has no count prefix, so its
//!   vote-boundary prefixes are smaller certificates and only the other
//!   prefixes are refused. Blocks: every proper prefix of the era-1
//!   hybrid fixture under all three KES schemes (plus that fixture's
//!   trailing-padding shapes: registration-boundary prefixes and complete
//!   appended registrations decode, then fail `apply_block`), and of the
//!   empty era-0/2 blocks under MlDsa44 and HashAnchored (HashWots
//!   era-0/2 prefixes stay in the pre-existing truncation test); see SPEC
//!   §6a for the exact era/scheme scope.
//! * **Fuzzing.** Random bytes and structure-aware mutations (byte sets,
//!   inserts, deletes, splices within each target's corpus, length-field
//!   rewrites) never panic a decoder, anything that does decode re-encodes
//!   to the same bytes, and the test predicate for that target, the parallel
//!   sync path included, neither panics nor accepts a changed generated
//!   case. The predicates are the tests' own (see SPEC §6a), not uniformly
//!   the verifier a node runs next. Standalone registrations carry no
//!   verifier predicate at all: a commitment is unauthenticated (SPEC §12
//!   Gap), so no predicate could honestly reject a changed one, and they
//!   are fuzzed for panics and canonical re-encoding only.
//! * **Midnight AURA seals** get a byte sweep with those masks, truncation
//!   and padding, and fuzzing against Substrate's header checks
//!   (`src/aura.rs`), as does the AURA slot digest under the same masks.
//!   Real full- and short-seal AURA Substrate headers go from bytes
//!   through the decoder into those checks, are bit-swept under the same
//!   masks at every byte (issue #187), and the header corpus is fuzzed
//!   against them.
//!
//! The fuzz loop runs `TESSERACT_FUZZ_ITERS` cases per target (default
//! 3,000); set it higher for a long run.

use tesseract::block::{Block, Header, Registration};
use tesseract::forge::Forger;
use tesseract::grandpa::{DigestItem, SubstrateHeader};
use tesseract::hashkes::{verify_anchor, HashKesSecret, PeriodAnchor};
use tesseract::justification::Justification;
use tesseract::ledger::{Error, Ledger};
use tesseract::params::{Era, EraSchedule, KesScheme, Params};
use tesseract::peras::{cast_vote, PerasCert, PerasCommittee, PerasTelescopeCert, Point};
use tesseract::profile::{demo_chain, vote_key_seed, Protocol};
use tesseract::vote::{
    anchor_for, cast, choose_params, choose_telescope, prove, prove_telescope, verify_alba,
    verify_full, verify_short_vote, verify_telescope, verify_telescope_short,
    verify_telescope_support, verify_telescope_support_short, verify_vote, AlbaCert, AlbaParams,
    AnchorBook, Committee, FullCert, ShortVote, Support, TelescopeCert, TelescopeParams, Vote,
};
use tesseract::wire::{self, WireError};

const S: u64 = 2_400; // slots per epoch in Params::small()

// ------------------------------------------------------------ fixtures

fn schedule(kes: KesScheme) -> EraSchedule {
    EraSchedule::from_eras(
        &[(0, Era::Classical), (S, Era::Hybrid), (2 * S, Era::PqOnly)],
        kes,
    )
    .unwrap()
}

fn setup(kes: KesScheme) -> (Ledger, Forger) {
    let params = Params::small().with_kes(kes).with_eras(schedule(kes));
    let mut ledger = Ledger::new(params.clone(), [3; 32]);
    let mut pool = Forger::new(&[77; 32], &params);
    pool.register(&mut ledger, 100).unwrap();
    for e in 0..4 {
        pool.commit(&mut ledger, e, if e < 2 { None } else { Some(0) })
            .unwrap();
    }
    (ledger, pool)
}

fn leader_slot(ledger: &mut Ledger, pool: &Forger, from: u64, to: u64) -> u64 {
    (from..to)
        .find(|&s| pool.check_leader(ledger, s).is_some())
        .expect("a single pool leads some slot in an epoch")
}

/// One valid block per era (classical, hybrid, PQ-only), each with the
/// ledger state it applies to. The hybrid block carries a payload and both
/// kinds of registration.
fn era_blocks(kes: KesScheme) -> Vec<(Ledger, Block)> {
    let (mut ledger, mut pool) = setup(kes);
    let mut out = Vec::new();
    for era in 0..3u64 {
        let s = leader_slot(&mut ledger, &pool, era * S, (era + 1) * S);
        let (regs, payload): (Vec<Registration>, &[u8]) = if era == 1 {
            let params = ledger.params.clone();
            let oc = pool
                .cold
                .issue_opcert(params.scheme_id_at(s), Some([3; 32]), [6; 32], 1, 0);
            let commitment = pool.prepare_commitment(4, params.slots_per_epoch);
            (
                vec![
                    Registration::Commitment {
                        pool: pool.pool_id(),
                        epoch: 4,
                        commitment,
                    },
                    Registration::OpCert {
                        pool: pool.pool_id(),
                        opcert: oc,
                    },
                ]
                .into_iter()
                .chain(pool.anchor(params.kes_period_of(s).unwrap() + 1))
                .collect(),
                b"some transactions",
            )
        } else {
            (vec![], b"")
        };
        if kes == KesScheme::HashAnchored && era > 0 {
            let period = ledger.params.kes_period_of(s).unwrap();
            pool.register_anchor(&mut ledger, period).unwrap();
        }
        let before = ledger.clone();
        let mut view = ledger.clone();
        let b = pool
            .forge_block_with_payload(&mut view, s, regs, payload)
            .unwrap();
        ledger.apply_block(&b).expect("honest block applies");
        out.push((before, b));
    }
    out
}

fn committee(n: usize, rounds: u64) -> (Committee, Vec<HashKesSecret>) {
    let keys: Vec<HashKesSecret> = (0..n)
        .map(|i| {
            let mut seed = [0u8; 32];
            seed[..8].copy_from_slice(&(i as u64).to_le_bytes());
            seed[31] = 0xad;
            HashKesSecret::generate(&seed, 2, rounds)
        })
        .collect();
    let c = Committee {
        keys: keys.iter().map(|k| k.public_key()).collect(),
        max_periods: 2,
        rounds_per_period: rounds,
        scheme_id: 0x03,
    };
    (c, keys)
}

const ROUND: u64 = 10; // period 1 of a committee with 8 rounds per period
const BLOCK: [u8; 32] = [9; 32];

struct Votes {
    c: Committee,
    p: TelescopeParams,
    votes: Vec<Vote>,
    anchors: Vec<PeriodAnchor>,
    book: AnchorBook,
    cert: TelescopeCert,
    short_cert: TelescopeCert<ShortVote>,
}

fn votes() -> Votes {
    votes_for(&BLOCK)
}

fn votes_for(block: &[u8; 32]) -> Votes {
    let (c, mut ks) = committee(60, 8);
    let p = choose_telescope(54, 20, 16, 8, 64).expect("feasible");
    let mut book = AnchorBook::default();
    let mut votes = Vec::new();
    let mut anchors = Vec::new();
    for (i, k) in ks.iter_mut().enumerate().take(54) {
        let a = anchor_for(k, &c, ROUND).unwrap();
        book.register(&c, i as u32, a.clone()).unwrap();
        anchors.push(a);
        votes.push(cast(k, &c, i as u32, ROUND, block).unwrap());
    }
    let cert = prove_telescope(&p, ROUND, block, &votes).expect("certifies");
    let shorts: Vec<ShortVote> = votes.iter().map(ShortVote::from).collect();
    let short_cert = prove_telescope(&p, ROUND, block, &shorts).expect("certifies");
    assert!(verify_telescope(&c, &p, ROUND, block, &cert));
    assert!(verify_telescope_short(
        &c,
        &book,
        &p,
        ROUND,
        block,
        &short_cert
    ));
    Votes {
        c,
        p,
        votes,
        anchors,
        book,
        cert,
        short_cert,
    }
}

/// A real ALBA lottery certificate over the fixture's 54 votes, at the
/// loose 16-bit parameters `vote.rs`'s own small setup uses.
fn alba(v: &Votes) -> (AlbaParams, AlbaCert) {
    let p = choose_params(54, 20, 16, 8, 64).expect("feasible");
    let cert = prove(&p, ROUND, &BLOCK, &v.votes).expect("honest set certifies");
    assert!(verify_alba(&v.c, &p, ROUND, &BLOCK, &cert));
    (p, cert)
}

const PERAS_ROUND: u64 = 1;
const PERAS_POINT: Point = Point {
    slot: 4200,
    hash: [5; 32],
};

struct Peras {
    pc: PerasCommittee,
    book: AnchorBook,
    p: TelescopeParams,
    telescope: PerasTelescopeCert,
    telescope_short: PerasTelescopeCert<ShortVote>,
}

/// `n_votes` real Peras votes for one point from `n_seats` equal-weight
/// seats, the way `peras.rs` builds them, anchors registered.
fn peras_votes(n_seats: usize, n_votes: usize) -> (PerasCommittee, AnchorBook, Vec<Vote>) {
    let chain = demo_chain("cardano");
    let mut keys: Vec<HashKesSecret> = (0..n_seats)
        .map(|i| {
            let master = [i as u8 + 1; 32];
            HashKesSecret::generate(
                &vote_key_seed(&master, &chain, Protocol::CardanoPeras, 0),
                2,
                8,
            )
        })
        .collect();
    let pc = PerasCommittee {
        chain,
        committee: Committee {
            keys: keys.iter().map(|k| k.public_key()).collect(),
            max_periods: 2,
            rounds_per_period: 8,
            scheme_id: 3,
        },
        weights: vec![1; n_seats],
    };
    let mut book = AnchorBook::default();
    for (i, k) in keys.iter_mut().enumerate() {
        let a = anchor_for(k, &pc.committee, PERAS_ROUND).unwrap();
        book.register(&pc.committee, i as u32, a).unwrap();
    }
    let votes = (0..n_votes)
        .map(|i| cast_vote(&mut keys[i], &pc, i as u32, PERAS_ROUND, &PERAS_POINT).unwrap())
        .collect();
    (pc, book, votes)
}

/// A plain Peras certificate at exactly the 3/4 quorum — 6 of 8 seats, so
/// a dropped vote is below it. Small on purpose: the fuzzer verifies
/// every mutation that decodes, signature by signature.
fn peras_plain() -> (PerasCommittee, AnchorBook, PerasCert) {
    let (pc, book, votes) = peras_votes(8, 6);
    let cert = PerasCert::new(PERAS_ROUND, PERAS_POINT, votes).unwrap();
    assert_eq!(cert.verify(&pc), Ok(()));
    assert_eq!(cert.to_short().verify_short(&pc, &book), Ok(()));
    (pc, book, cert)
}

/// A plain Peras certificate from unequal-weight seats, strictly above
/// the 3/4 quorum (issue #205): 8 seats weighted 1..=8 (total 36, so the
/// quorum is weight 27), votes from seats 2..=7 carrying weight
/// 3+4+5+6+7+8 = 33. Dropping the lightest vote (seat 2, weight 3) still
/// holds the quorum at 30; dropping the heaviest (seat 7, weight 8)
/// breaks it at 25 — the margin is weight-driven, not vote-count-driven.
/// Keys and anchors are built exactly as `peras_votes` builds them; only
/// the weights and the voting seats differ.
fn peras_plain_unequal_above_quorum() -> (PerasCommittee, AnchorBook, PerasCert) {
    let chain = demo_chain("cardano");
    let weights: Vec<u64> = (1..=8).collect();
    let mut keys: Vec<HashKesSecret> = (0..8)
        .map(|i| {
            let master = [i as u8 + 1; 32];
            HashKesSecret::generate(
                &vote_key_seed(&master, &chain, Protocol::CardanoPeras, 0),
                2,
                8,
            )
        })
        .collect();
    let pc = PerasCommittee {
        chain,
        committee: Committee {
            keys: keys.iter().map(|k| k.public_key()).collect(),
            max_periods: 2,
            rounds_per_period: 8,
            scheme_id: 3,
        },
        weights,
    };
    let mut book = AnchorBook::default();
    for (i, k) in keys.iter_mut().enumerate() {
        let a = anchor_for(k, &pc.committee, PERAS_ROUND).unwrap();
        book.register(&pc.committee, i as u32, a).unwrap();
    }
    let votes = (2..=7usize)
        .map(|i| cast_vote(&mut keys[i], &pc, i as u32, PERAS_ROUND, &PERAS_POINT).unwrap())
        .collect();
    let cert = PerasCert::new(PERAS_ROUND, PERAS_POINT, votes).unwrap();
    assert_eq!(cert.verify(&pc), Ok(()));
    assert_eq!(cert.to_short().verify_short(&pc, &book), Ok(()));
    (pc, book, cert)
}

/// Peras Telescope proofs over 30 of 40 seats, full and short, at the
/// loose 16-bit parameters the other certificate fixtures here use —
/// `peras.rs`'s own 64-bit test parameters would make the fuzzer verify
/// a far longer chain on every mutation that decodes.
fn peras() -> Peras {
    let (pc, book, votes) = peras_votes(40, 30);
    let p = choose_telescope(30, 13, 16, 8, 64).expect("feasible");
    let telescope =
        PerasTelescopeCert::prove(&pc, &p, PERAS_ROUND, PERAS_POINT, &votes).expect("certifies");
    let shorts: Vec<ShortVote> = votes.iter().map(ShortVote::from).collect();
    let telescope_short =
        PerasTelescopeCert::prove_short(&pc, &p, PERAS_ROUND, PERAS_POINT, &shorts)
            .expect("certifies");
    assert_eq!(telescope.verify(&pc, &p), Ok(()));
    assert_eq!(telescope_short.verify_short(&pc, &book, &p), Ok(()));
    Peras {
        pc,
        book,
        p,
        telescope,
        telescope_short,
    }
}

/// Peras Telescope proofs over 30 of 40 seats, full and short, at the
/// 64-bit parameters of `peras.rs`'s own test — `choose_telescope(30, 13,
/// 64, 20, 1 << 16)` (u=57); this fixture's chain references 26 distinct
/// votes. Issue #207 bit-sweeps these two envelopes; the 16-bit `peras()`
/// fixture above stays for the other forms.
fn peras64() -> Peras {
    let (pc, book, votes) = peras_votes(40, 30);
    let p = choose_telescope(30, 13, 64, 20, 1 << 16).expect("feasible");
    let telescope =
        PerasTelescopeCert::prove(&pc, &p, PERAS_ROUND, PERAS_POINT, &votes).expect("certifies");
    let shorts: Vec<ShortVote> = votes.iter().map(ShortVote::from).collect();
    let telescope_short =
        PerasTelescopeCert::prove_short(&pc, &p, PERAS_ROUND, PERAS_POINT, &shorts)
            .expect("certifies");
    assert_eq!(telescope.verify(&pc, &p), Ok(()));
    assert_eq!(telescope_short.verify_short(&pc, &book, &p), Ok(()));
    Peras {
        pc,
        book,
        p,
        telescope,
        telescope_short,
    }
}

fn enc_vote(v: &Vote) -> Vec<u8> {
    let mut b = Vec::new();
    v.encode(&mut b).unwrap();
    b
}

fn enc_short(v: &ShortVote) -> Vec<u8> {
    let mut b = Vec::new();
    v.encode(&mut b).unwrap();
    b
}

fn enc_anchor(a: &PeriodAnchor) -> Vec<u8> {
    let mut b = Vec::new();
    a.encode(&mut b).unwrap();
    b
}

fn enc_reg(r: &Registration) -> Vec<u8> {
    let mut b = Vec::new();
    r.encode(&mut b);
    b
}

// ------------------------------------------------------------ helpers

/// Positions to mutate: every byte of messages up to `limit` bytes, and an
/// evenly spread sample of `limit` positions (always including the first
/// and last 64 bytes, where lengths and tags live) of longer ones.
fn positions(len: usize, limit: usize) -> Vec<usize> {
    if len <= limit {
        return (0..len).collect();
    }
    let mut v: Vec<usize> = (0..64).chain(len - 64..len).collect();
    let step = len as f64 / limit as f64;
    v.extend((0..limit).map(|i| (i as f64 * step) as usize));
    v.sort_unstable();
    v.dedup();
    v
}

/// Run `check` on `bytes` with bit masks applied at each position. `check`
/// returns true if the node would accept the mutated bytes.
fn sweep(bytes: &[u8], masks: &[u8], limit: usize, mut check: impl FnMut(&[u8]) -> bool) {
    let mut accepted = Vec::new();
    let mut m = bytes.to_vec();
    for i in positions(bytes.len(), limit) {
        for &mask in masks {
            m[i] ^= mask;
            if check(&m) {
                accepted.push((i, mask));
            }
            m[i] ^= mask;
        }
    }
    assert!(
        accepted.is_empty(),
        "mutations accepted at (byte, mask): {accepted:?}"
    );
}

fn truncations_and_padding<T>(bytes: &[u8], decode: impl Fn(&[u8]) -> Result<T, WireError>) {
    for n in 0..bytes.len() {
        assert!(decode(&bytes[..n]).is_err(), "prefix of {n} bytes decoded");
    }
    for extra in [&[0u8][..], &[1], &[0xff; 7]] {
        let mut b = bytes.to_vec();
        b.extend_from_slice(extra);
        assert!(
            decode(&b).is_err(),
            "{} trailing bytes decoded",
            extra.len()
        );
    }
}

/// splitmix64: a fixed-seed generator so every run is reproducible.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn byte(&mut self) -> u8 {
        // Bias towards the values that sit on decoding boundaries.
        const EDGES: [u8; 6] = [0, 1, 2, 0x7f, 0x80, 0xff];
        if self.below(3) == 0 {
            EDGES[self.below(EDGES.len())]
        } else {
            self.next() as u8
        }
    }
}

fn iters() -> usize {
    std::env::var("TESSERACT_FUZZ_ITERS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(3_000)
}

/// One structure-aware mutation of a valid encoding.
fn mutate(rng: &mut Rng, seed: &[u8], corpus: &[Vec<u8>]) -> Vec<u8> {
    let mut b = seed.to_vec();
    for _ in 0..1 + rng.below(4) {
        let len = b.len();
        match rng.below(8) {
            // set bytes
            0 | 1 => {
                for _ in 0..1 + rng.below(3) {
                    if len > 0 {
                        let i = rng.below(len);
                        b[i] = rng.byte();
                    }
                }
            }
            // overwrite a little-endian length or count field with an edge value
            2 if len >= 8 => {
                let i = rng.below(len - 7);
                let v: u64 = match rng.below(5) {
                    0 => 0,
                    1 => u64::MAX,
                    2 => u64::from(u32::MAX),
                    3 => rng.below(1 << 16) as u64,
                    _ => rng.next(),
                };
                let w = [1, 2, 4, 8][rng.below(4)];
                b[i..i + w].copy_from_slice(&v.to_le_bytes()[..w]);
            }
            // insert
            3 => {
                let i = rng.below(len + 1);
                let n = 1 + rng.below(40);
                let ins: Vec<u8> = (0..n).map(|_| rng.byte()).collect();
                b.splice(i..i, ins);
            }
            // delete
            4 if len > 0 => {
                let i = rng.below(len);
                let n = 1 + rng.below(40.min(len - i));
                b.drain(i..i + n);
            }
            // truncate
            5 => b.truncate(rng.below(len + 1)),
            // splice in a slice of another valid message
            6 if !corpus.is_empty() => {
                let other = &corpus[rng.below(corpus.len())];
                if !other.is_empty() {
                    let a = rng.below(other.len());
                    let n = 1 + rng.below(other.len() - a);
                    let i = rng.below(len + 1);
                    let j = (i + rng.below(n + 1)).min(len);
                    b.splice(i..j, other[a..a + n].iter().copied());
                }
            }
            // duplicate a range
            _ if len > 0 => {
                let a = rng.below(len);
                let n = 1 + rng.below(len - a);
                let chunk = b[a..a + n].to_vec();
                let i = rng.below(len + 1);
                b.splice(i..i, chunk);
            }
            _ => {}
        }
    }
    b
}

/// Feed `n` hostile inputs to a decoder. Any input it accepts must
/// re-encode to exactly the same bytes (one encoding per value), and must
/// then be rejected by `accepts`, the verifier a node runs next, given the
/// index of the corpus entry the input was mutated from (0 for random
/// bytes). A panic in either fails the test with the case number,
/// reproducible from the fixed seed.
fn fuzz<T>(
    name: &str,
    seed: u64,
    corpus: &[Vec<u8>],
    decode: impl Fn(&[u8]) -> Result<T, WireError>,
    encode: impl Fn(&T) -> Vec<u8>,
    accepts: impl Fn(usize, &T) -> bool,
) -> usize {
    fuzz_checked(name, seed, corpus, decode, encode, Some(accepts))
}

/// [`fuzz`] without a verifier predicate, for a target no predicate could
/// honestly reject a changed case of: panics and canonical re-encoding
/// only.
fn fuzz_canonical<T>(
    name: &str,
    seed: u64,
    corpus: &[Vec<u8>],
    decode: impl Fn(&[u8]) -> Result<T, WireError>,
    encode: impl Fn(&T) -> Vec<u8>,
) -> usize {
    fuzz_checked(
        name,
        seed,
        corpus,
        decode,
        encode,
        None::<fn(usize, &T) -> bool>,
    )
}

fn fuzz_checked<T, A: Fn(usize, &T) -> bool>(
    name: &str,
    seed: u64,
    corpus: &[Vec<u8>],
    decode: impl Fn(&[u8]) -> Result<T, WireError>,
    encode: impl Fn(&T) -> Vec<u8>,
    accepts: Option<A>,
) -> usize {
    let mut rng = Rng(seed);
    let mut decoded = 0;
    for case in 0..iters() {
        let (k, input) = if rng.below(8) == 0 || corpus.is_empty() {
            let n = rng.below(512);
            (0, (0..n).map(|_| rng.byte()).collect::<Vec<u8>>())
        } else {
            let k = rng.below(corpus.len());
            (k, mutate(&mut rng, &corpus[k], corpus))
        };
        let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| decode(&input)));
        match out {
            Err(_) => panic!("{name}: decoder panicked on case {case} (seed {seed})"),
            Ok(Ok(v)) => {
                assert_eq!(
                    encode(&v),
                    input,
                    "{name}: case {case} decoded but is not canonical"
                );
                decoded += 1;
                if corpus.contains(&input) {
                    continue; // an unchanged valid message
                }
                if let Some(accepts) = &accepts {
                    let ok =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| accepts(k, &v)))
                            .unwrap_or_else(|_| {
                                panic!("{name}: verifier panicked on case {case} (seed {seed})")
                            });
                    assert!(!ok, "{name}: case {case} (seed {seed}) was accepted");
                }
            }
            Ok(Err(_)) => {}
        }
    }
    decoded
}

// ------------------------------------------------------------ round trips

#[test]
fn every_message_round_trips() {
    for kes in [
        KesScheme::HashWots,
        KesScheme::MlDsa44,
        KesScheme::HashAnchored,
    ] {
        let blocks = era_blocks(kes);
        // The hybrid block carries every kind of registration the scheme has.
        let kinds = blocks[1].1.registrations.len();
        assert_eq!(kinds, if kes == KesScheme::HashAnchored { 3 } else { 2 });
        for (state, b) in blocks {
            let p = &state.params;
            let hb = b.header.encode();
            assert!(hb.len() <= wire::MAX_HEADER_BYTES, "{} bytes", hb.len());
            assert_eq!(wire::decode_header(&hb, p).unwrap(), b.header);
            assert_eq!(wire::decode_block(&wire::encode_block(&b), p).unwrap(), b);
        }
    }
    let v = votes();
    for vote in &v.votes {
        assert_eq!(wire::decode_vote(&enc_vote(vote), &v.c).unwrap(), *vote);
        let s = ShortVote::from(vote);
        assert_eq!(wire::decode_short_vote(&enc_short(&s), &v.c).unwrap(), s);
    }
    for a in &v.anchors {
        assert_eq!(wire::decode_anchor(&enc_anchor(a), &v.c).unwrap(), *a);
    }
    let cb = wire::encode_telescope(&v.cert).unwrap();
    assert_eq!(cb.len(), v.cert.encoded_len());
    let back = wire::decode_telescope(&cb, &v.p, &v.c).unwrap();
    assert_eq!(wire::encode_telescope(&back).unwrap(), cb);
    assert!(verify_telescope(&v.c, &v.p, ROUND, &BLOCK, &back));
    let sb = wire::encode_telescope(&v.short_cert).unwrap();
    assert_eq!(sb.len(), v.short_cert.encoded_len());
    let back = wire::decode_telescope_short(&sb, &v.p, &v.c).unwrap();
    assert_eq!(wire::encode_telescope(&back).unwrap(), sb);
    assert!(verify_telescope_short(
        &v.c, &v.book, &v.p, ROUND, &BLOCK, &back
    ));
}

// ------------------------------------------------------------ every byte

const MASKS: [u8; 3] = [0x01, 0x80, 0xff];

#[test]
fn no_mutated_header_is_accepted() {
    for kes in [
        KesScheme::HashWots,
        KesScheme::MlDsa44,
        KesScheme::HashAnchored,
    ] {
        for (state, b) in era_blocks(kes) {
            let bytes = b.header.encode();
            sweep(&bytes, &MASKS, usize::MAX, |m| {
                match wire::decode_header(m, &state.params) {
                    Err(_) => false,
                    Ok(h) => {
                        assert_ne!(h, b.header, "two encodings of one header");
                        state.clone().apply(&h).is_ok()
                    }
                }
            });
        }
    }
}

#[test]
fn no_mutated_block_is_accepted() {
    for kes in [
        KesScheme::HashWots,
        KesScheme::MlDsa44,
        KesScheme::HashAnchored,
    ] {
        for (state, b) in era_blocks(kes) {
            let bytes = wire::encode_block(&b);
            // The header part is covered byte for byte above; here the body
            // (payload, registrations, an SLH-DSA certificate) is sampled.
            sweep(&bytes, &[0x01], 1_500, |m| {
                match wire::decode_block(m, &state.params) {
                    Err(_) => false,
                    Ok(x) => {
                        assert_ne!(x, b, "two encodings of one block");
                        // The parallel sync path pre-checks the block
                        // before applying it, and must agree.
                        state.clone().apply_block(&x).is_ok()
                            || state.clone().apply_blocks(&[x], 1).is_ok()
                    }
                }
            });
        }
    }
}

#[test]
fn no_mutated_vote_anchor_or_certificate_is_accepted() {
    let v = votes();
    for vote in v.votes.iter().take(3) {
        sweep(
            &enc_vote(vote),
            &MASKS,
            usize::MAX,
            |m| match wire::decode_vote(m, &v.c) {
                Err(_) => false,
                Ok(x) => {
                    assert_ne!(x, *vote);
                    verify_vote(&v.c, ROUND, &BLOCK, &x)
                }
            },
        );
    }
    for (seat, a) in v.anchors.iter().enumerate().take(3) {
        sweep(&enc_anchor(a), &MASKS, usize::MAX, |m| {
            match wire::decode_anchor(m, &v.c) {
                Err(_) => false,
                // A fresh book: the mutated anchor must not register at all.
                Ok(x) => {
                    assert_ne!(x, *a);
                    AnchorBook::default().register(&v.c, seat as u32, x).is_ok()
                }
            }
        });
    }
    // The fixture and counts SPEC §6a quotes for issue #213, pinned so a
    // `choose_telescope` or fixture change cannot leave the claim
    // describing a different sweep. `mutations` counts calls the sweep
    // actually makes, `decoded` those that reached the verifier.
    assert_eq!((v.c.seats(), v.votes.len()), (60, 54));
    assert_eq!(
        (v.p.n_p, v.p.n_f, v.p.u, v.p.starts, v.p.threshold),
        (54, 20, 14, 56, 0x4c1b_f828_c6dc_5400)
    );
    assert_eq!(v.cert.chain.len(), 14);
    assert_eq!(v.cert.votes.len(), 13);
    assert!(v.cert.votes.iter().all(|x| x.encoded_len() == 1_216));
    let full = wire::encode_telescope(&v.cert).unwrap();
    assert_eq!(full.len(), 15_840);
    assert_eq!(v.cert.encoded_len(), full.len());
    let (mut mutations, mut decoded) = (0usize, 0usize);
    sweep(&full, &MASKS, usize::MAX, |m| {
        mutations += 1;
        match wire::decode_telescope(m, &v.p, &v.c) {
            Err(_) => false,
            Ok(x) => {
                decoded += 1;
                verify_telescope(&v.c, &v.p, ROUND, &BLOCK, &x)
            }
        }
    });
    assert_eq!((mutations, decoded), (47_520, 46_827));
    sweep(
        &wire::encode_telescope(&v.short_cert).unwrap(),
        &MASKS,
        usize::MAX,
        |m| match wire::decode_telescope_short(m, &v.p, &v.c) {
            Err(_) => false,
            Ok(x) => verify_telescope_short(&v.c, &v.book, &v.p, ROUND, &BLOCK, &x),
        },
    );
}

/// Every single bit of the full-vote plain certificate (issue #228): the
/// fixture and predicate of the three-mask sweep above, with all eight
/// one-bit masks at every byte. Ignored because it is slow (202.1 s in
/// one release run on a 4-vCPU 2.1 GHz Xeon cloud VM); the three-mask
/// sweep stays in the default suite. Run it with
/// `cargo test --release --test adversarial no_single_bit_flip -- --ignored --nocapture`.
///
/// Observed (issue #228, 2026-12-23): 126,720 mutations, 124,858
/// decoded, each re-encoding to its own bytes, none accepted. One
/// deterministic fixture and single-bit flips only, not multi-bit
/// exhaustiveness.
#[test]
#[ignore = "extended run, minutes in release (issue #228)"]
fn no_single_bit_flip_of_the_full_vote_certificate_is_accepted() {
    let v = votes();
    let full = wire::encode_telescope(&v.cert).unwrap();
    assert_eq!(full.len(), 15_840);
    assert!(verify_telescope(&v.c, &v.p, ROUND, &BLOCK, &v.cert));
    let masks: [u8; 8] = std::array::from_fn(|i| 1 << i);
    let (mut mutations, mut decoded) = (0usize, 0usize);
    let t = std::time::Instant::now();
    sweep(&full, &masks, usize::MAX, |m| {
        mutations += 1;
        match wire::decode_telescope(m, &v.p, &v.c) {
            Err(_) => false,
            Ok(x) => {
                decoded += 1;
                assert_eq!(
                    wire::encode_telescope(&x).unwrap(),
                    m,
                    "two encodings of one certificate"
                );
                verify_telescope(&v.c, &v.p, ROUND, &BLOCK, &x)
            }
        }
    });
    println!(
        "{mutations} mutations, {decoded} decoded, 0 accepted, {:.1} s",
        t.elapsed().as_secs_f64()
    );
    // Pinned so the counts SPEC §6a quotes cannot drift from the fixture.
    assert_eq!((mutations, decoded), (126_720, 124_858));
}

#[test]
fn truncated_or_padded_messages_do_not_decode() {
    for (state, b) in era_blocks(KesScheme::HashWots) {
        let p = &state.params;
        truncations_and_padding(&b.header.encode(), |x| wire::decode_header(x, p));
        // Prefixes shorter than header plus payload-length field, all
        // eras (for the empty era-0/2 blocks that is every proper
        // prefix); the era-1 sweep and padding shapes are pinned in
        // block_prefixes_and_padding_beyond_header_are_pinned.
        let bb = wire::encode_block(&b);
        let hl = b.header.encode().len();
        for n in 0..hl + 8 {
            assert!(wire::decode_block(&bb[..n], p).is_err(), "prefix {n}");
        }
    }
    let v = votes();
    truncations_and_padding(&enc_vote(&v.votes[0]), |x| wire::decode_vote(x, &v.c));
    truncations_and_padding(&enc_short(&ShortVote::from(&v.votes[0])), |x| {
        wire::decode_short_vote(x, &v.c)
    });
    truncations_and_padding(&enc_anchor(&v.anchors[0]), |x| wire::decode_anchor(x, &v.c));
    truncations_and_padding(&wire::encode_telescope(&v.short_cert).unwrap(), |x| {
        wire::decode_telescope_short(x, &v.p, &v.c)
    });
}

/// SPEC §6a (issue #202): pin every proper prefix of the era-1 hybrid
/// block — the fixture carrying registrations and a non-empty payload —
/// under all three KES schemes, plus trailing padding. The decoder reads
/// registrations until its bytes run out, so a prefix ending exactly at a
/// registration boundary (including the one right after the payload, which
/// decodes to the same block with zero registrations) legitimately decodes
/// and re-encodes to its own bytes; every other proper prefix is refused.
/// Every such truncated decode is then refused by the real predicate
/// `apply_block` with `WrongBodyHash`: the header's `body_hash` commits to
/// the full body, so only the complete block passes (asserted as the
/// control). Trailing bytes are not refused as a class: the body has no
/// registration count, so any sequence of complete registrations appended
/// — including 73 zero bytes, an all-zero commitment — decodes as a larger
/// block and is refused only by `apply_block`; a bad tag, or a partial
/// registration anywhere in the tail, is refused by the decoder.
#[test]
fn block_prefixes_and_padding_beyond_header_are_pinned() {
    use std::time::Instant;
    let t0 = Instant::now();
    let mut prefixes = 0usize;
    let mut boundaries = 0usize;
    for kes in [
        KesScheme::MlDsa44,
        KesScheme::HashWots,
        KesScheme::HashAnchored,
    ] {
        let blocks = era_blocks(kes);
        let (state, b) = &blocks[1]; // era 1 is the hybrid: registrations + payload
        let b0 = boundaries;
        let p = &state.params;
        assert!(!b.registrations.is_empty() && !b.payload.is_empty());
        let bb = wire::encode_block(b);
        let hl = b.header.encode().len();
        // Registration boundaries: after the payload (zero registrations)
        // and after each complete registration; the last is the block end.
        let mut bounds = vec![hl + 8 + b.payload.len()];
        for r in &b.registrations {
            bounds.push(*bounds.last().unwrap() + enc_reg(r).len());
        }
        assert_eq!(*bounds.last().unwrap(), bb.len());
        // Control: the complete block decodes to itself and applies to
        // this state, so the refusals below are the truncation/padding,
        // not a state the block never fit. (`WrongBodyHash` is
        // `apply_block`'s first check, and each call below gets a fresh
        // clone, so no earlier check or mutation can mask it.)
        assert_eq!(wire::decode_block(&bb, p).unwrap(), *b);
        assert_eq!(state.clone().apply_block(b), Ok(()));
        // 0..len is every proper prefix, the empty one included, so the
        // prefix count equals the block length.
        for n in 0..bb.len() {
            let res = wire::decode_block(&bb[..n], p);
            if let Some(k) = bounds.iter().position(|&x| x == n) {
                let d = res.unwrap_or_else(|e| {
                    panic!("{kes:?}: boundary prefix of {n} bytes refused: {e:?}")
                });
                assert_eq!(
                    wire::encode_block(&d),
                    bb[..n].to_vec(),
                    "{kes:?}: boundary prefix {n} is not the encoding of a block"
                );
                // Exactly the same block with its first k registrations
                // (k < all of them: the last boundary is the full block,
                // not a proper prefix).
                assert_eq!(d.header, b.header);
                assert_eq!(d.payload, b.payload);
                assert_eq!(d.registrations, b.registrations[..k]);
                let mut st = state.clone();
                assert_eq!(
                    st.apply_block(&d),
                    Err(Error::WrongBodyHash),
                    "{kes:?}: boundary prefix {n} applied"
                );
                boundaries += 1;
            } else {
                assert!(res.is_err(), "{kes:?}: prefix of {n} bytes decoded");
            }
            prefixes += 1;
        }
        // Trailing bytes the decoder refuses, with the exact error: a
        // partial registration (1 zero byte; 128 zeros are one complete
        // 73-byte commitment plus 55 partial bytes; a real registration
        // plus a partial one) is Truncated, and an unknown tag -- alone,
        // in a blob, or after a complete registration -- is BadTag.
        assert_eq!(enc_reg(&b.registrations[0]).len(), 73); // commitment
        let bad_tag = WireError::BadTag {
            what: "registration",
            got: 0xff,
        };
        let mut complete_partial = enc_reg(&b.registrations[0]);
        complete_partial.push(0);
        let mut complete_bad = enc_reg(&b.registrations[0]);
        complete_bad.push(0xff);
        for (extra, want) in [
            (vec![0u8], WireError::Truncated),
            (vec![0xffu8], bad_tag.clone()),
            (vec![0u8; 128], WireError::Truncated),
            (vec![0xffu8; 64], bad_tag.clone()),
            (complete_partial, WireError::Truncated),
            (complete_bad, bad_tag),
        ] {
            let mut padded = bb.clone();
            padded.extend_from_slice(&extra);
            assert_eq!(
                wire::decode_block(&padded, p),
                Err(want),
                "{kes:?}: {} trailing bytes",
                extra.len()
            );
        }
        // Trailing bytes that legitimately decode: any sequence of
        // complete registrations. Each fixture registration appended on
        // its own (commitment and opcert, plus anchor where present), 73
        // zero bytes (an all-zero commitment -- padding is NOT refused as
        // a class), and 146 zero bytes (two of them). Each re-encodes to
        // its own bytes and is refused only by apply_block.
        let zero = Registration::Commitment {
            pool: [0; 32],
            epoch: 0,
            commitment: [0; 32],
        };
        let mut decoding: Vec<(Vec<u8>, Vec<Registration>)> = b
            .registrations
            .iter()
            .map(|r| (enc_reg(r), vec![r.clone()]))
            .collect();
        decoding.push((vec![0u8; 73], vec![zero.clone()]));
        decoding.push((vec![0u8; 146], vec![zero.clone(), zero]));
        let padding_decodes = decoding.len();
        for (extra, added) in decoding {
            let mut padded = bb.clone();
            padded.extend_from_slice(&extra);
            let d = wire::decode_block(&padded, p).expect("complete registrations appended");
            assert_eq!(d.header, b.header);
            assert_eq!(d.payload, b.payload);
            assert_eq!(
                &d.registrations[..b.registrations.len()],
                &b.registrations[..]
            );
            assert_eq!(&d.registrations[b.registrations.len()..], &added[..]);
            assert_eq!(wire::encode_block(&d), padded);
            let mut st = state.clone();
            assert_eq!(st.apply_block(&d), Err(Error::WrongBodyHash));
        }
        println!(
            "Obs {kes:?}: block {} B (header {} B, payload {} B, {} registrations, body tail {} B): {} proper prefixes tested, {} legitimate boundary decodes (all WrongBodyHash under apply_block), 6 trailing shapes refused by decoder (Truncated/BadTag), {} complete-registration paddings decode then WrongBodyHash, complete block applies",
            bb.len(),
            hl,
            b.payload.len(),
            b.registrations.len(),
            bb.len() - hl - 8 - b.payload.len(),
            bb.len(),
            boundaries - b0,
            padding_decodes
        );
    }
    println!(
        "Obs block prefix sweep: {prefixes} proper prefixes over 3 hybrid-block fixtures, {boundaries} legitimate boundary decodes, all refused by apply_block; {:?} total",
        t0.elapsed()
    );
}

/// SPEC §6a (issue #212): pin every proper prefix of the empty era-0
/// (classical) and era-2 (PQ-only) blocks — the fixtures with no payload
/// and no registrations, whose wire form is exactly the header plus the
/// 8-byte payload-length field, at `Params::small()` — under the two KES
/// schemes previously round-tripped only there: MlDsa44 and HashAnchored.
/// HashWots era-0/2 prefixes stay pinned by `truncated_or_padded_messages_do_not_decode`,
/// untouched.
///
/// No prefix legitimately decodes here, unlike the era-1 fixture: the
/// decoder reads registrations until its bytes run out, and these blocks
/// carry none, so there is no registration-boundary prefix. Inside the
/// header the reader runs out of bytes in a fixed field, and at or inside
/// the payload-length field the length read fails — every proper prefix
/// is refused `Truncated`, pinned exactly. The complete block (n = block
/// length, not a proper prefix) decodes to itself and applies, as the
/// control. Era-0 headers carry no KES signature (the classical scheme
/// has none, wire tag `0xff`), so their size is the same under both
/// schemes; era-2 headers carry the scheme's own signature, so their
/// lengths differ. The header/block sizes SPEC §6a quotes are asserted,
/// not just printed, so a fixture change cannot silently stale them.
#[test]
fn era02_empty_block_prefixes_are_pinned() {
    use std::time::Instant;
    let t0 = Instant::now();
    let mut prefixes = 0usize;
    // (scheme, [(era, header bytes, block bytes = proper-prefix count)])
    for (kes, expected) in [
        (KesScheme::MlDsa44, [(0usize, 604, 612), (2, 4_469, 4_477)]),
        (
            KesScheme::HashAnchored,
            [(0usize, 604, 612), (2, 1_246, 1_254)],
        ),
    ] {
        let blocks = era_blocks(kes);
        for (era, want_header, want_block) in expected {
            let (state, b) = &blocks[era];
            let p = &state.params;
            // Empty fixture: no payload, no registrations; the wire form
            // is the header plus the 8-byte payload-length field.
            assert!(b.payload.is_empty() && b.registrations.is_empty());
            // Era 0 has no KES signature; era 2 carries the scheme's own.
            assert_eq!(b.header.kes_sig.is_some(), era == 2, "{kes:?} era{era}");
            let bb = wire::encode_block(b);
            let hl = b.header.encode().len();
            assert_eq!(
                (hl, bb.len()),
                (want_header, want_block),
                "{kes:?} era{era}"
            );
            assert_eq!(bb.len(), hl + 8);
            // Control: the complete block decodes to itself and applies
            // to this state, so the refusals below are the truncation,
            // not a state the block never fit.
            assert_eq!(wire::decode_block(&bb, p).unwrap(), *b);
            assert_eq!(state.clone().apply_block(b), Ok(()));
            // Every proper prefix, the empty one included: refused with
            // the exact error.
            for n in 0..bb.len() {
                assert_eq!(
                    wire::decode_block(&bb[..n], p),
                    Err(WireError::Truncated),
                    "{kes:?} era{era}: prefix of {n} bytes"
                );
                prefixes += 1;
            }
            println!(
                "Obs {kes:?} era{era}: empty block {} B (header {} B + payload-len 8 B): {} proper prefixes tested, all refused Truncated; complete block decodes to itself and applies",
                bb.len(),
                hl,
                bb.len()
            );
        }
    }
    assert_eq!(prefixes, 6_955);
    println!(
        "Obs era-0/2 empty-block prefix sweep (MlDsa44 + HashAnchored): {prefixes} proper prefixes over 4 fixtures, all refused Truncated; {:?} on this machine (machine timing, not an invariant)",
        t0.elapsed()
    );
}

/// Standalone registration gossip (SPEC §6a): all three real forms decode
/// through the same decoder a block body uses, and strictly. Decoding is
/// not authentication — the commitment here is still unauthenticated
/// (SPEC §12 Gap); this pins the wire form only.
#[test]
fn standalone_registrations_decode_strictly() {
    let blocks = era_blocks(KesScheme::HashAnchored);
    let (state, b) = &blocks[1]; // hybrid: commitment, opcert, anchor
    let p = &state.params;
    assert_eq!(b.registrations.len(), 3);
    assert!(matches!(
        b.registrations[0],
        Registration::Commitment { .. }
    ));
    assert!(matches!(b.registrations[1], Registration::OpCert { .. }));
    assert!(matches!(b.registrations[2], Registration::Anchor { .. }));
    // Standalone decoding gives exactly what the same bytes decode to
    // inside the block, form for form.
    let in_block = wire::decode_block(&wire::encode_block(b), p).unwrap();
    for (reg, from_block) in b.registrations.iter().zip(&in_block.registrations) {
        let bytes = enc_reg(reg);
        let back = wire::decode_registration(&bytes, p).unwrap();
        assert_eq!(&back, reg);
        assert_eq!(&back, from_block);
        truncations_and_padding(&bytes, |x| wire::decode_registration(x, p));
    }
    // The fixed sizes the decoder's no-cap argument rests on, at these
    // parameters (64 KES periods): the opcert is nearly all cold signature.
    let lens: Vec<usize> = b.registrations.iter().map(|r| enc_reg(r).len()).collect();
    assert_eq!(lens, [73, 7_967, 727]);
    // An opcert without a classical key, the flag's other branch.
    let (_, pool) = setup(KesScheme::HashAnchored);
    let bare = Registration::OpCert {
        pool: pool.pool_id(),
        opcert: pool
            .cold
            .issue_opcert(p.scheme_id_at(2 * S), None, [6; 32], 1, 0),
    };
    let bytes = enc_reg(&bare);
    assert_eq!(bytes.len(), 7_935);
    assert_eq!(wire::decode_registration(&bytes, p).unwrap(), bare);
    truncations_and_padding(&bytes, |x| wire::decode_registration(x, p));

    assert_eq!(wire::decode_registration(&[], p), Err(WireError::Truncated));
    for got in [3u8, 0xff] {
        assert_eq!(
            wire::decode_registration(&[got], p),
            Err(WireError::BadTag {
                what: "registration",
                got
            })
        );
    }
    let mut trailing = enc_reg(&b.registrations[0]);
    trailing.push(0);
    assert_eq!(
        wire::decode_registration(&trailing, p),
        Err(WireError::TrailingBytes)
    );
    // A non-canonical classical-key flag (tag, pool, scheme id, flag).
    let mut flag = enc_reg(&b.registrations[1]);
    flag[34] = 2;
    assert_eq!(
        wire::decode_registration(&flag, p),
        Err(WireError::BadTag {
            what: "opcert classical key",
            got: 2
        })
    );
    // An anchor period at the parameter bound, and a WOTS+ count the
    // parameters do not fix.
    let mut period = enc_reg(&b.registrations[2]);
    period[33..37].copy_from_slice(&p.max_kes_periods.to_le_bytes());
    assert_eq!(
        wire::decode_registration(&period, p),
        Err(WireError::OutOfRange("kes period"))
    );
    let mut count = enc_reg(&b.registrations[2]);
    count[69] -= 1; // top WOTS+ count, after period, pub seed, bottom root
    assert!(matches!(
        wire::decode_registration(&count, p),
        Err(WireError::BadLength { .. })
    ));
}

/// Bit sweep of the standalone registrations (issue #190, SPEC §6a):
/// masks `0x01`, `0x80` and `0xff` at every byte of each of the three
/// forms, against the checks the ledger runs next (`register_opcert`'s
/// cold-key verification, `register_anchor`'s `verify_anchor`). The
/// credentialed forms must never verify mutated. The commitment is the
/// honest exception: it carries no credential at all (SPEC §12 Gap), so
/// a changed one decodes to a different commitment and no predicate
/// could reject it — the sweep pins exactly that, and claims no more.
#[test]
fn no_mutated_standalone_registration_is_accepted() {
    let blocks = era_blocks(KesScheme::HashAnchored);
    let (state, b) = &blocks[1]; // hybrid: commitment, opcert, anchor
    let p = &state.params;
    let (_, pool) = setup(KesScheme::HashAnchored);
    let fixture_pool = pool.pool_id();
    let cold_vk = &pool.cold.vk;
    let Registration::OpCert {
        opcert: fixture_oc, ..
    } = &b.registrations[1]
    else {
        panic!("hybrid fixture's second registration is the opcert");
    };
    // The anchor certifies under the pool's KES key — the key
    // `register_anchor` finds among the pool's registered opcerts. (The
    // opcert this block happens to carry was issued with a placeholder
    // KES key, so its `kes_pk` field is not that key.)
    let kes_pk = pool.kes_public_key();
    // Controls: the unmutated credentialed forms pass the very checks
    // the sweep holds their mutations to, under this pool's keys.
    assert!(fixture_oc.verify(cold_vk));
    let Registration::Anchor {
        anchor: fixture_a, ..
    } = &b.registrations[2]
    else {
        panic!("hybrid fixture's third registration is the anchor");
    };
    assert!(verify_anchor(&kes_pk, p.max_kes_periods, fixture_a));

    // Commitment (73 B): every mutation of the pool, epoch or commitment
    // bytes decodes to a different commitment — legitimate, because the
    // form is unauthenticated (§12 Gap) — and re-encodes to its own
    // bytes. Only the tag byte is refused: as an opcert tag the 73 bytes
    // are truncated, as anything else a bad tag.
    let reg = &b.registrations[0];
    let bytes = enc_reg(reg);
    assert_eq!(bytes.len(), 73);
    let (mut refused, mut changed) = (0usize, 0usize);
    let mut m = bytes.clone();
    for i in 0..bytes.len() {
        for &mask in &MASKS {
            m[i] ^= mask;
            match wire::decode_registration(&m, p) {
                Err(_) => refused += 1,
                Ok(x) => {
                    assert_ne!(&x, reg, "byte {i} mask {mask:#04x} decoded unchanged");
                    assert!(matches!(x, Registration::Commitment { .. }));
                    assert_eq!(enc_reg(&x), m, "changed commitment not canonical");
                    changed += 1;
                }
            }
            m[i] ^= mask;
        }
    }
    println!(
        "Obs commitment sweep: {} mutations, {refused} refused, {changed} decoded to a different (unauthenticated) commitment",
        bytes.len() * MASKS.len()
    );
    assert_eq!((refused, changed), (3, 216));

    // OpCert, with and without a classical key: the cold signature
    // covers every field the decoder reads, so anything that decodes
    // must fail verification under the fixture pool's cold key, and a
    // mutated pool byte names a different pool besides.
    let bare = Registration::OpCert {
        pool: fixture_pool,
        opcert: pool
            .cold
            .issue_opcert(p.scheme_id_at(2 * S), None, [6; 32], 1, 0),
    };
    // Decoded counts pinned, as for the full-vote sweep above: of each
    // opcert's mutations only 6 fail to decode (the tag byte's three and
    // the classical-key flag's three), so a decoder or fixture change
    // cannot silently change what this sweep covered.
    for (reg, want_decoded) in [(&b.registrations[1], 23_895usize), (&bare, 23_799)] {
        let bytes = enc_reg(reg);
        let (mut decoded, mut accepted) = (0usize, 0usize);
        let mut m = bytes.clone();
        for i in 0..bytes.len() {
            for &mask in &MASKS {
                m[i] ^= mask;
                if let Ok(x) = wire::decode_registration(&m, p) {
                    decoded += 1;
                    assert_ne!(&x, reg, "byte {i} mask {mask:#04x} decoded unchanged");
                    let ok = match &x {
                        Registration::OpCert { pool: mp, opcert } => {
                            *mp == fixture_pool && opcert.verify(cold_vk)
                        }
                        _ => false,
                    };
                    if ok {
                        accepted += 1;
                    }
                }
                m[i] ^= mask;
            }
        }
        println!(
            "Obs opcert sweep ({} B): {} mutations, {decoded} decoded, {accepted} accepted",
            bytes.len(),
            bytes.len() * MASKS.len()
        );
        assert_eq!(decoded, want_decoded);
        assert_eq!(accepted, 0);
    }

    // Anchor: `verify_anchor` binds the period, seed, roots, WOTS+
    // signature and path into the public key it recomputes, so anything
    // that decodes must fail it under the pool's KES key.
    let reg = &b.registrations[2];
    let bytes = enc_reg(reg);
    let (mut decoded, mut accepted) = (0usize, 0usize);
    let mut m = bytes.clone();
    for i in 0..bytes.len() {
        for &mask in &MASKS {
            m[i] ^= mask;
            if let Ok(x) = wire::decode_registration(&m, p) {
                decoded += 1;
                assert_ne!(&x, reg, "byte {i} mask {mask:#04x} decoded unchanged");
                let ok = match &x {
                    Registration::Anchor { pool: mp, anchor } => {
                        *mp == fixture_pool && verify_anchor(&kes_pk, p.max_kes_periods, anchor)
                    }
                    _ => false,
                };
                if ok {
                    accepted += 1;
                }
            }
            m[i] ^= mask;
        }
    }
    println!(
        "Obs anchor sweep ({} B): {} mutations, {decoded} decoded, {accepted} accepted",
        bytes.len(),
        bytes.len() * MASKS.len()
    );
    // 20 refused: the tag byte's three, the rest at the period bound
    // and the WOTS+ count fields the parameters fix.
    assert_eq!(decoded, 2_161);
    assert_eq!(accepted, 0);
}

#[test]
fn oversized_and_absurd_lengths_are_refused_cheaply() {
    let (state, b) = era_blocks(KesScheme::HashWots).remove(0);
    let p = &state.params;
    let big = vec![0u8; wire::MAX_HEADER_BYTES + 1];
    assert_eq!(wire::decode_header(&big, p), Err(WireError::TooLarge));
    let big = vec![0u8; wire::MAX_BLOCK_BYTES + 1];
    assert_eq!(wire::decode_block(&big, p), Err(WireError::TooLarge));
    // A payload length of 2^64 - 1 after a valid header: refused before
    // any allocation.
    let mut bb = b.header.encode();
    bb.extend_from_slice(&u64::MAX.to_le_bytes());
    assert_eq!(wire::decode_block(&bb, p), Err(WireError::Truncated));
}

// ------------------------------------------------------------ fuzzing

#[test]
fn fuzzed_input_never_panics_and_decodes_canonically() {
    let blocks: Vec<(Ledger, Block)> = era_blocks(KesScheme::HashWots)
        .into_iter()
        .chain(era_blocks(KesScheme::MlDsa44))
        .chain(era_blocks(KesScheme::HashAnchored))
        .collect();
    // Headers and blocks are decoded under each scheme's parameters; the
    // corpus mixes all three, so mutations also cross schemes.
    let headers: Vec<Vec<u8>> = blocks.iter().map(|(_, b)| b.header.encode()).collect();
    let block_bytes: Vec<Vec<u8>> = blocks.iter().map(|(_, b)| wire::encode_block(b)).collect();
    let mut decoded = 0;
    for (i, params) in [
        &blocks[0].0.params,
        &blocks[3].0.params,
        &blocks[6].0.params,
    ]
    .into_iter()
    .enumerate()
    {
        decoded += fuzz(
            "header",
            0x7e55 + i as u64,
            &headers,
            |b| wire::decode_header(b, params),
            Header::encode,
            |k, h| blocks[k].0.clone().apply(h).is_ok(),
        );
        decoded += fuzz(
            "block",
            0xb10c + i as u64,
            &block_bytes,
            |b| wire::decode_block(b, params),
            wire::encode_block,
            |k, x| {
                let state = &blocks[k].0;
                state.clone().apply_block(x).is_ok()
                    || state
                        .clone()
                        .apply_blocks(std::slice::from_ref(x), 2)
                        .is_ok()
            },
        );
    }

    // Standalone registrations, canonical only: a commitment carries no
    // credential (SPEC §12 Gap), so there is no verifier predicate that
    // could honestly reject a changed one, and none is claimed for the
    // credentialed forms here either. Corpus: the anchored hybrid block's
    // commitment, opcert and anchor.
    let reg_corpus: Vec<Vec<u8>> = blocks[7].1.registrations.iter().map(enc_reg).collect();
    assert_eq!(reg_corpus.len(), 3);
    decoded += fuzz_canonical(
        "registration",
        0x9e61,
        &reg_corpus,
        |b| wire::decode_registration(b, &blocks[7].0.params),
        enc_reg,
    );

    let v = votes();
    let vote_corpus: Vec<Vec<u8>> = v.votes.iter().take(8).map(enc_vote).collect();
    decoded += fuzz(
        "vote",
        0x5e47,
        &vote_corpus,
        |b| wire::decode_vote(b, &v.c),
        enc_vote,
        |_, x| verify_vote(&v.c, ROUND, &BLOCK, x),
    );
    let short_corpus: Vec<Vec<u8>> = v
        .votes
        .iter()
        .take(8)
        .map(|x| enc_short(&ShortVote::from(x)))
        .collect();
    decoded += fuzz(
        "short vote",
        0x5407,
        &short_corpus,
        |b| wire::decode_short_vote(b, &v.c),
        enc_short,
        |_, x| verify_short_vote(&v.c, &v.book, ROUND, &BLOCK, x),
    );
    let anchor_corpus: Vec<Vec<u8>> = v.anchors.iter().take(8).map(enc_anchor).collect();
    decoded += fuzz(
        "anchor",
        0xa4c4,
        &anchor_corpus,
        |b| wire::decode_anchor(b, &v.c),
        enc_anchor,
        // Corpus entry k is seat k's anchor; on a fresh book a changed
        // anchor must not register for that seat.
        |k, a| {
            AnchorBook::default()
                .register(&v.c, k as u32, a.clone())
                .is_ok()
        },
    );
    let cert_corpus = vec![wire::encode_telescope(&v.cert).unwrap()];
    decoded += fuzz(
        "telescope",
        0x7e1e,
        &cert_corpus,
        |b| wire::decode_telescope(b, &v.p, &v.c),
        |x| wire::encode_telescope(x).unwrap(),
        |_, x| verify_telescope(&v.c, &v.p, ROUND, &BLOCK, x),
    );
    let short_cert_corpus = vec![wire::encode_telescope(&v.short_cert).unwrap()];
    decoded += fuzz(
        "short telescope",
        0x5c3e,
        &short_cert_corpus,
        |b| wire::decode_telescope_short(b, &v.p, &v.c),
        |x| wire::encode_telescope(x).unwrap(),
        |_, x| verify_telescope_short(&v.c, &v.book, &v.p, ROUND, &BLOCK, x),
    );
    let supports: Vec<Support> = v
        .votes
        .iter()
        .map(|x| Support {
            block: BLOCK,
            vote: x.clone(),
        })
        .collect();
    let support_cert = prove_telescope(&v.p, ROUND, &BLOCK, &supports).expect("certifies");
    let support_corpus = vec![wire::encode_telescope(&support_cert).unwrap()];
    decoded += fuzz(
        "support telescope",
        0x5099,
        &support_corpus,
        |b| wire::decode_telescope_support(b, &v.p, &v.c),
        |x| wire::encode_telescope(x).unwrap(),
        |_, x| verify_telescope_support(&v.c, &v.p, ROUND, &BLOCK, x, |a, b| a == b),
    );
    let short_supports: Vec<Support<ShortVote>> = v
        .votes
        .iter()
        .map(|x| Support {
            block: BLOCK,
            vote: ShortVote::from(x),
        })
        .collect();
    let short_support_cert =
        prove_telescope(&v.p, ROUND, &BLOCK, &short_supports).expect("certifies");
    let short_support_corpus = vec![wire::encode_telescope(&short_support_cert).unwrap()];
    decoded += fuzz(
        "short support telescope",
        0x5599,
        &short_support_corpus,
        |b| wire::decode_telescope_support_short(b, &v.p, &v.c),
        |x| wire::encode_telescope(x).unwrap(),
        |_, x| verify_telescope_support_short(&v.c, &v.book, &v.p, ROUND, &BLOCK, x, |a, b| a == b),
    );
    // Full collection has no count prefix: a vote-boundary prefix is a
    // legitimate smaller certificate, so the predicate pins the quorum to
    // the corpus's four votes, and the corpus holds no fifth valid vote
    // for a larger certificate to be built from.
    let full_corpus = vec![wire::encode_full_cert(&FullCert {
        votes: [0, 2, 5, 9].iter().map(|&i| v.votes[i].clone()).collect(),
    })
    .unwrap()];
    decoded += fuzz(
        "full cert",
        0xf011,
        &full_corpus,
        |b| wire::decode_full_cert(b, &v.c),
        |x| wire::encode_full_cert(x).unwrap(),
        |_, x| verify_full(&v.c, ROUND, &BLOCK, 4, x),
    );
    let (alba_p, alba_cert) = alba(&v);
    let alba_corpus = vec![wire::encode_alba_cert(&alba_cert).unwrap()];
    decoded += fuzz(
        "alba cert",
        0xa1ba,
        &alba_corpus,
        |b| wire::decode_alba_cert(b, &alba_p, &v.c),
        |x| wire::encode_alba_cert(x).unwrap(),
        |_, x| verify_alba(&v.c, &alba_p, ROUND, &BLOCK, x),
    );
    // Peras envelopes name their own round and point, so the predicates
    // are the real verifiers on the decoded value. The plain corpus sits
    // exactly at the 3/4 quorum (6 of 8 equal-weight seats) and holds
    // no further valid vote, so a count change that drops a vote is
    // below quorum rather than a smaller valid certificate, and a
    // changed round, slot or hash is a point no vote signs.
    let (peras_pc, peras_book, peras_cert) = peras_plain();
    let peras_corpus = vec![wire::encode_peras_cert(&peras_cert).unwrap()];
    decoded += fuzz(
        "peras cert",
        0x9e4a,
        &peras_corpus,
        |b| wire::decode_peras_cert(b, &peras_pc.committee),
        |x| wire::encode_peras_cert(x).unwrap(),
        |_, x| x.verify(&peras_pc).is_ok(),
    );
    let peras_short_corpus = vec![wire::encode_peras_cert(&peras_cert.to_short()).unwrap()];
    decoded += fuzz(
        "short peras cert",
        0x9e4b,
        &peras_short_corpus,
        |b| wire::decode_peras_cert_short(b, &peras_pc.committee),
        |x| wire::encode_peras_cert(x).unwrap(),
        |_, x| x.verify_short(&peras_pc, &peras_book).is_ok(),
    );
    let peras = peras();
    let peras_tele_corpus = vec![wire::encode_peras_telescope_cert(&peras.telescope).unwrap()];
    decoded += fuzz(
        "peras telescope",
        0x9e4c,
        &peras_tele_corpus,
        |b| wire::decode_peras_telescope_cert(b, &peras.p, &peras.pc.committee),
        |x| wire::encode_peras_telescope_cert(x).unwrap(),
        |_, x| x.verify(&peras.pc, &peras.p).is_ok(),
    );
    let peras_tele_short_corpus =
        vec![wire::encode_peras_telescope_cert(&peras.telescope_short).unwrap()];
    decoded += fuzz(
        "short peras telescope",
        0x9e4d,
        &peras_tele_short_corpus,
        |b| wire::decode_peras_telescope_cert_short(b, &peras.p, &peras.pc.committee),
        |x| wire::encode_peras_telescope_cert(x).unwrap(),
        |_, x| x.verify_short(&peras.pc, &peras.book, &peras.p).is_ok(),
    );
    // The first three blocks are one hash-KES chain: the last two headers
    // justify the tip against the first block. A canonical superset would
    // legitimately justify the same ancestry, so the predicate pins the
    // two-header chain: two headers that still link the tip to the target
    // must be those two.
    let (target, tip) = (blocks[0].1.header.hash(), blocks[2].1.header.hash());
    let justification = Justification {
        headers: vec![blocks[1].1.header.clone(), blocks[2].1.header.clone()],
    };
    let justification_corpus = vec![wire::encode_justification(&justification).unwrap()];
    decoded += fuzz(
        "justification",
        0x1057,
        &justification_corpus,
        |b| wire::decode_justification(b, &blocks[0].0.params),
        |j| wire::encode_justification(j).unwrap(),
        |_, j| j.headers.len() == 2 && j.oracle()(&target, &tip),
    );
    // Some mutations (a changed hash byte) are still well-formed: the
    // fuzzer must reach the decoders' success paths, not only their errors.
    assert!(decoded > 0, "fuzzer never produced a decodable input");
}

#[test]
fn certificate_votes_must_follow_the_chain() {
    let v = votes();
    let n = v.cert.votes.len();
    assert!(n >= 2);
    // Swap the first two votes: same set, wrong order.
    let mut swapped = v.cert.clone();
    swapped.votes.swap(0, 1);
    assert_eq!(
        wire::decode_telescope(&wire::encode_telescope(&swapped).unwrap(), &v.p, &v.c).err(),
        Some(WireError::NotCanonical("telescope votes"))
    );
    // Replace a chain seat's vote with a valid vote from a seat outside it.
    let outsider = v
        .votes
        .iter()
        .find(|x| !v.cert.chain.contains(&x.seat))
        .unwrap();
    let mut foreign = v.cert.clone();
    foreign.votes[n - 1] = outsider.clone();
    assert!(
        wire::decode_telescope(&wire::encode_telescope(&foreign).unwrap(), &v.p, &v.c).is_err()
    );
    // A chain seat outside the committee.
    let mut b = wire::encode_telescope(&v.cert).unwrap();
    b[4..6].copy_from_slice(&(v.c.seats() as u16).to_le_bytes());
    assert_eq!(
        wire::decode_telescope(&b, &v.p, &v.c).err(),
        Some(WireError::OutOfRange("seat"))
    );
}

/// The full-collection envelope (SPEC §6a): votes back to back, no count
/// prefix, because a vote is fixed-size under the committee. The
/// count-free consequences are pinned, not papered over: the empty input
/// and a vote-boundary prefix are smaller certificates, and an extra
/// in-order vote a larger one. Decoding is not validity — the quorum is
/// `verify_full`'s.
#[test]
fn full_collection_certificates_decode_strictly() {
    let v = votes();
    let cert = FullCert {
        votes: [0, 2, 5, 9].iter().map(|&i| v.votes[i].clone()).collect(),
    };
    let bytes = wire::encode_full_cert(&cert).unwrap();
    assert_eq!(bytes.len(), cert.encoded_len());
    // The fixed vote size the count-free layout rests on.
    let vote_len = enc_vote(&v.votes[0]).len();
    assert!(v.votes.iter().all(|x| enc_vote(x).len() == vote_len));
    assert_eq!(bytes.len(), 4 * vote_len);
    let back = wire::decode_full_cert(&bytes, &v.c).unwrap();
    assert_eq!(back.votes, cert.votes);
    assert!(verify_full(&v.c, ROUND, &BLOCK, 4, &back));

    // Every prefix: a vote boundary is a smaller certificate, below the
    // four-vote quorum; anything else is a partial vote and refused.
    for n in 0..bytes.len() {
        let out = wire::decode_full_cert(&bytes[..n], &v.c);
        if n % vote_len == 0 {
            let smaller = out.unwrap();
            assert_eq!(smaller.votes.len(), n / vote_len);
            assert!(!verify_full(&v.c, ROUND, &BLOCK, 4, &smaller));
        } else {
            assert!(out.is_err(), "prefix of {n} bytes decoded");
        }
    }
    assert!(wire::decode_full_cert(&[], &v.c).unwrap().votes.is_empty());
    for extra in [&[0u8][..], &[1], &[0xff; 7]] {
        let mut b = bytes.clone();
        b.extend_from_slice(extra);
        assert!(wire::decode_full_cert(&b, &v.c).is_err(), "partial vote");
    }
    // An extra in-order valid vote is a larger certificate, and verifies:
    // there is no count for it to disagree with.
    let mut larger = bytes.clone();
    larger.extend_from_slice(&enc_vote(&v.votes[10]));
    let larger = wire::decode_full_cert(&larger, &v.c).unwrap();
    assert_eq!(larger.votes.len(), 5);
    assert!(verify_full(&v.c, ROUND, &BLOCK, 4, &larger));

    // A duplicate seat and a reordering are refused, not decoded to a
    // second encoding of the same set; a seat at the committee bound too.
    let mut dup = cert.votes.clone();
    dup.push(cert.votes[3].clone());
    assert_eq!(
        wire::decode_full_cert(
            &wire::encode_full_cert(&FullCert { votes: dup }).unwrap(),
            &v.c
        )
        .err(),
        Some(WireError::NotCanonical("certificate votes"))
    );
    let mut swapped = cert.votes.clone();
    swapped.swap(0, 1);
    assert_eq!(
        wire::decode_full_cert(
            &wire::encode_full_cert(&FullCert { votes: swapped }).unwrap(),
            &v.c
        )
        .err(),
        Some(WireError::NotCanonical("certificate votes"))
    );
    let mut seat = bytes;
    seat[..4].copy_from_slice(&(v.c.seats() as u32).to_le_bytes());
    assert_eq!(
        wire::decode_full_cert(&seat, &v.c).err(),
        Some(WireError::OutOfRange("seat"))
    );
}

/// The ALBA lottery envelope (SPEC §6a): attempt, then exactly `u` votes.
/// The attempt range and the count are decoder rules, as a Telescope
/// certificate's start and chain are; that the votes win the lottery
/// stays `verify_alba`'s.
#[test]
fn lottery_certificates_decode_strictly() {
    let v = votes();
    let (p, cert) = alba(&v);
    assert!(p.u >= 2);
    let bytes = wire::encode_alba_cert(&cert).unwrap();
    assert_eq!(bytes.len(), cert.encoded_len());
    assert_eq!(bytes.len(), 4 + p.u * enc_vote(&v.votes[0]).len());
    let back = wire::decode_alba_cert(&bytes, &p, &v.c).unwrap();
    assert_eq!(back.attempt, cert.attempt);
    assert_eq!(back.votes, cert.votes);
    assert!(verify_alba(&v.c, &p, ROUND, &BLOCK, &back));
    truncations_and_padding(&bytes, |x| wire::decode_alba_cert(x, &p, &v.c));

    assert_eq!(
        wire::decode_alba_cert(&[], &p, &v.c).err(),
        Some(WireError::Truncated)
    );
    for attempt in [p.r_max, u32::MAX] {
        let mut b = bytes.clone();
        b[..4].copy_from_slice(&attempt.to_le_bytes());
        assert_eq!(
            wire::decode_alba_cert(&b, &p, &v.c).err(),
            Some(WireError::OutOfRange("alba attempt"))
        );
    }
    // Exactly u votes: one short is truncated, one more is trailing.
    let vote_len = enc_vote(&v.votes[0]).len();
    assert_eq!(
        wire::decode_alba_cert(&bytes[..bytes.len() - vote_len], &p, &v.c).err(),
        Some(WireError::Truncated)
    );
    let mut more = bytes.clone();
    more.extend_from_slice(&enc_vote(&v.votes[53]));
    assert_eq!(
        wire::decode_alba_cert(&more, &p, &v.c).err(),
        Some(WireError::TrailingBytes)
    );
    // A duplicate seat, a reordering, and a seat at the committee bound.
    let mut dup = cert.votes.clone();
    dup[1] = dup[0].clone();
    assert_eq!(
        wire::decode_alba_cert(
            &wire::encode_alba_cert(&AlbaCert {
                attempt: cert.attempt,
                votes: dup
            })
            .unwrap(),
            &p,
            &v.c
        )
        .err(),
        Some(WireError::NotCanonical("certificate votes"))
    );
    let mut swapped = cert.votes.clone();
    swapped.swap(0, 1);
    assert_eq!(
        wire::decode_alba_cert(
            &wire::encode_alba_cert(&AlbaCert {
                attempt: cert.attempt,
                votes: swapped
            })
            .unwrap(),
            &p,
            &v.c
        )
        .err(),
        Some(WireError::NotCanonical("certificate votes"))
    );
    let mut seat = bytes;
    seat[4..8].copy_from_slice(&(v.c.seats() as u32).to_le_bytes());
    assert_eq!(
        wire::decode_alba_cert(&seat, &p, &v.c).err(),
        Some(WireError::OutOfRange("seat"))
    );
}

/// The Peras plain envelope (SPEC §6a): round, slot, hash, a 2-byte
/// count, then the votes, full or short. The count is a decoder rule —
/// exact, and refused past the committee's seats — while the 3/4 quorum
/// and the signatures stay the verifiers'.
#[test]
fn peras_certificates_decode_strictly() {
    let (pc, book, cert) = peras_plain();
    let c = &pc.committee;
    let bytes = wire::encode_peras_cert(&cert).unwrap();
    assert_eq!(bytes.len(), cert.encoded_len());
    assert_eq!(bytes.len(), 50 + 6 * enc_vote(&cert.votes[0]).len());
    let back = wire::decode_peras_cert(&bytes, c).unwrap();
    assert_eq!((back.round, back.point), (PERAS_ROUND, PERAS_POINT));
    assert_eq!(back.votes, cert.votes);
    assert_eq!(back.verify(&pc), Ok(()));
    truncations_and_padding(&bytes, |x| wire::decode_peras_cert(x, c));

    // The count, at bytes 48..50, against the bytes present and the
    // committee: one more vote than is there, one fewer, past the seats.
    for (count, err) in [
        (7u16, WireError::Truncated),
        (5, WireError::TrailingBytes),
        (0, WireError::TrailingBytes),
        (9, WireError::OutOfRange("peras vote count")),
        (u16::MAX, WireError::OutOfRange("peras vote count")),
    ] {
        let mut b = bytes.clone();
        b[48..50].copy_from_slice(&count.to_le_bytes());
        assert_eq!(wire::decode_peras_cert(&b, c).err(), Some(err), "{count}");
    }
    // Decoding is not validity: the empty certificate and a 5-vote one
    // decode and fail the quorum, and a moved point decodes to votes
    // that sign a different block.
    let empty = wire::decode_peras_cert(
        &bytes[..48]
            .iter()
            .chain(&[0, 0])
            .copied()
            .collect::<Vec<_>>(),
        c,
    )
    .unwrap();
    assert!(empty.votes.is_empty() && empty.verify(&pc).is_err());
    let few = PerasCert::new(PERAS_ROUND, PERAS_POINT, cert.votes[..5].to_vec()).unwrap();
    let few = wire::decode_peras_cert(&wire::encode_peras_cert(&few).unwrap(), c).unwrap();
    assert!(few.verify(&pc).is_err());
    let mut moved = bytes.clone();
    moved[8..16].copy_from_slice(&(PERAS_POINT.slot + 1).to_le_bytes());
    assert!(wire::decode_peras_cert(&moved, c)
        .unwrap()
        .verify(&pc)
        .is_err());

    // A duplicate seat, a reordering, and a seat at the committee bound.
    let mut dup = cert.clone();
    dup.votes[1] = dup.votes[0].clone();
    assert_eq!(
        wire::decode_peras_cert(&wire::encode_peras_cert(&dup).unwrap(), c).err(),
        Some(WireError::NotCanonical("certificate votes"))
    );
    let mut swapped = cert.clone();
    swapped.votes.swap(0, 1);
    assert_eq!(
        wire::decode_peras_cert(&wire::encode_peras_cert(&swapped).unwrap(), c).err(),
        Some(WireError::NotCanonical("certificate votes"))
    );
    let mut seat = bytes;
    seat[50..54].copy_from_slice(&(c.seats() as u32).to_le_bytes());
    assert_eq!(
        wire::decode_peras_cert(&seat, c).err(),
        Some(WireError::OutOfRange("seat"))
    );

    // The short form, into the anchor book's verifier.
    let short = cert.to_short();
    let bytes = wire::encode_peras_cert(&short).unwrap();
    assert_eq!(bytes.len(), short.encoded_len());
    let back = wire::decode_peras_cert_short(&bytes, c).unwrap();
    assert_eq!((back.round, back.point), (PERAS_ROUND, PERAS_POINT));
    assert_eq!(back.votes, short.votes);
    assert_eq!(back.verify_short(&pc, &book), Ok(()));
    truncations_and_padding(&bytes, |x| wire::decode_peras_cert_short(x, c));
    for (count, err) in [
        (7u16, WireError::Truncated),
        (5, WireError::TrailingBytes),
        (9, WireError::OutOfRange("peras vote count")),
    ] {
        let mut b = bytes.clone();
        b[48..50].copy_from_slice(&count.to_le_bytes());
        assert_eq!(
            wire::decode_peras_cert_short(&b, c).err(),
            Some(err),
            "{count}"
        );
    }
    let mut dup = short.clone();
    dup.votes[1] = dup.votes[0].clone();
    assert_eq!(
        wire::decode_peras_cert_short(&wire::encode_peras_cert(&dup).unwrap(), c).err(),
        Some(WireError::NotCanonical("certificate votes"))
    );
    let mut seat = bytes;
    seat[50..54].copy_from_slice(&(c.seats() as u32).to_le_bytes());
    assert_eq!(
        wire::decode_peras_cert_short(&seat, c).err(),
        Some(WireError::OutOfRange("seat"))
    );
}

/// The Peras Telescope envelope (SPEC §6a): round, slot, hash, then the
/// plain Telescope certificate through its own decoder, full or short.
/// That the proof shows more than `n_f` equal-weight seats voted stays
/// the verifiers'.
#[test]
fn peras_telescope_certificates_decode_strictly() {
    let f = peras();
    let c = &f.pc.committee;
    let bytes = wire::encode_peras_telescope_cert(&f.telescope).unwrap();
    assert_eq!(bytes.len(), f.telescope.encoded_len());
    assert_eq!(bytes.len(), 48 + f.telescope.cert.encoded_len());
    let back = wire::decode_peras_telescope_cert(&bytes, &f.p, c).unwrap();
    assert_eq!((back.round, back.point), (PERAS_ROUND, PERAS_POINT));
    assert_eq!(back.cert.start, f.telescope.cert.start);
    assert_eq!(back.cert.chain, f.telescope.cert.chain);
    assert_eq!(back.cert.votes, f.telescope.cert.votes);
    assert_eq!(back.verify(&f.pc, &f.p), Ok(()));
    truncations_and_padding(&bytes, |x| wire::decode_peras_telescope_cert(x, &f.p, c));

    // The inner decoder's rules, past the 48-byte head: a start at its
    // bound, a chain seat at the committee bound, votes out of chain
    // order.
    let mut start = bytes.clone();
    start[48..52].copy_from_slice(&f.p.starts.to_le_bytes());
    assert_eq!(
        wire::decode_peras_telescope_cert(&start, &f.p, c).err(),
        Some(WireError::OutOfRange("telescope start"))
    );
    let mut seat = bytes.clone();
    seat[52..54].copy_from_slice(&(c.seats() as u16).to_le_bytes());
    assert_eq!(
        wire::decode_peras_telescope_cert(&seat, &f.p, c).err(),
        Some(WireError::OutOfRange("seat"))
    );
    assert!(f.telescope.cert.votes.len() >= 2);
    let mut swapped = f.telescope.clone();
    swapped.cert.votes.swap(0, 1);
    assert_eq!(
        wire::decode_peras_telescope_cert(
            &wire::encode_peras_telescope_cert(&swapped).unwrap(),
            &f.p,
            c
        )
        .err(),
        Some(WireError::NotCanonical("telescope votes"))
    );
    // A moved point decodes; the proof is for the named block no longer.
    let mut moved = bytes;
    moved[8..16].copy_from_slice(&(PERAS_POINT.slot + 1).to_le_bytes());
    assert!(wire::decode_peras_telescope_cert(&moved, &f.p, c)
        .unwrap()
        .verify(&f.pc, &f.p)
        .is_err());

    // The short form, into the anchor book's verifier.
    let bytes = wire::encode_peras_telescope_cert(&f.telescope_short).unwrap();
    assert_eq!(bytes.len(), f.telescope_short.encoded_len());
    let back = wire::decode_peras_telescope_cert_short(&bytes, &f.p, c).unwrap();
    assert_eq!((back.round, back.point), (PERAS_ROUND, PERAS_POINT));
    assert_eq!(back.cert.start, f.telescope_short.cert.start);
    assert_eq!(back.cert.chain, f.telescope_short.cert.chain);
    assert_eq!(back.cert.votes, f.telescope_short.cert.votes);
    assert_eq!(back.verify_short(&f.pc, &f.book, &f.p), Ok(()));
    truncations_and_padding(&bytes, |x| {
        wire::decode_peras_telescope_cert_short(x, &f.p, c)
    });
    let mut swapped = f.telescope_short.clone();
    swapped.cert.votes.swap(0, 1);
    assert_eq!(
        wire::decode_peras_telescope_cert_short(
            &wire::encode_peras_telescope_cert(&swapped).unwrap(),
            &f.p,
            c
        )
        .err(),
        Some(WireError::NotCanonical("telescope votes"))
    );
}

/// Bit-sweep of the four Peras envelope forms (SPEC §6a): masks `0x01`,
/// `0x80` and `0xff` at every byte of each encoded certificate — plain
/// and Telescope, full and short. A mutation is accepted only if it
/// decodes AND the real verifier accepts it for the decoded (round,
/// point) under the original committee, anchor book and Telescope
/// params; everything that decodes must also re-encode to its own
/// bytes, so a decode-accepted mutation is a different certificate and
/// must fail its verifier. The prediction (issue #189, step 1): zero
/// accepted mutations — head flips leave the votes signing the original
/// point, count flips break the byte accounting, seat flips break the
/// increasing-seat rule or the signature, proof flips break the
/// hash-KES or Telescope chain check. Observed (issue #189, 2026-12-10,
/// release): the prediction held — zero accepted mutations in all four
/// forms. Encoded sizes swept at every byte, asserted below so the
/// claim cannot drift from the fixtures: plain full 7,346 B, plain
/// short 3,734 B, Telescope full 15,894 B, Telescope short 8,068 B.
/// Scope: one deterministic fixture per form and three XOR masks per
/// byte (not each bit individually) — the plain forms carry 6 votes
/// from 8 equal-weight seats, exactly the 3/4 quorum, and the
/// Telescope forms are proved from 30 votes of 40 equal-weight seats
/// at the fixture's loose 16-bit parameters, each certificate carrying
/// a 17-reference chain over 13 distinct votes. The 64-bit parameters
/// of `peras.rs`'s own test are swept separately below (issue #207);
/// unequal weights and above-quorum plain certificates are swept
/// separately below (issue #205).
#[test]
fn no_mutated_peras_certificate_envelope_is_accepted() {
    // Plain forms: 8 equal-weight seats, 6 votes — exactly the 3/4
    // quorum. The fixture asserts both originals verify, so the
    // predicate is not vacuously false. Every byte, all three masks.
    let (pc, book, cert) = peras_plain();
    let c = &pc.committee;
    let full = wire::encode_peras_cert(&cert).unwrap();
    assert_eq!(full.len(), 7_346);
    sweep(
        &full,
        &MASKS,
        usize::MAX,
        |m| match wire::decode_peras_cert(m, c) {
            Err(_) => false,
            Ok(x) => {
                assert_eq!(
                    wire::encode_peras_cert(&x).unwrap(),
                    m,
                    "two encodings of one certificate"
                );
                x.verify(&pc).is_ok()
            }
        },
    );
    let short = cert.to_short();
    let short_bytes = wire::encode_peras_cert(&short).unwrap();
    assert_eq!(short_bytes.len(), 3_734);
    sweep(
        &short_bytes,
        &MASKS,
        usize::MAX,
        |m| match wire::decode_peras_cert_short(m, c) {
            Err(_) => false,
            Ok(x) => {
                assert_eq!(
                    wire::encode_peras_cert(&x).unwrap(),
                    m,
                    "two encodings of one certificate"
                );
                x.verify_short(&pc, &book).is_ok()
            }
        },
    );

    // Telescope forms: 40 equal-weight seats, proved from 30 votes at
    // the loose 16-bit params the fixture uses; each certificate
    // carries only its chain's distinct votes, asserted below. The
    // fixture asserts both originals verify.
    let f = peras();
    let c2 = &f.pc.committee;
    let tf = wire::encode_peras_telescope_cert(&f.telescope).unwrap();
    assert_eq!(f.telescope.cert.chain.len(), 17);
    assert_eq!(f.telescope.cert.votes.len(), 13);
    assert_eq!(tf.len(), 15_894);
    sweep(
        &tf,
        &MASKS,
        usize::MAX,
        |m| match wire::decode_peras_telescope_cert(m, &f.p, c2) {
            Err(_) => false,
            Ok(x) => {
                assert_eq!(
                    wire::encode_peras_telescope_cert(&x).unwrap(),
                    m,
                    "two encodings of one certificate"
                );
                x.verify(&f.pc, &f.p).is_ok()
            }
        },
    );
    let ts = wire::encode_peras_telescope_cert(&f.telescope_short).unwrap();
    assert_eq!(f.telescope_short.cert.chain.len(), 17);
    assert_eq!(f.telescope_short.cert.votes.len(), 13);
    assert_eq!(ts.len(), 8_068);
    sweep(
        &ts,
        &MASKS,
        usize::MAX,
        |m| match wire::decode_peras_telescope_cert_short(m, &f.p, c2) {
            Err(_) => false,
            Ok(x) => {
                assert_eq!(
                    wire::encode_peras_telescope_cert(&x).unwrap(),
                    m,
                    "two encodings of one certificate"
                );
                x.verify_short(&f.pc, &f.book, &f.p).is_ok()
            }
        },
    );
}

/// Bit-sweep of the two Peras Telescope envelope forms at the 64-bit
/// parameters of `peras.rs`'s own test (issue #207): masks `0x01`, `0x80`
/// and `0xff` at every byte of the full and short certificates — 31,782 B
/// and 16,130 B, a 57-reference chain over 26 distinct votes proved from
/// 30 votes of 40 equal-weight seats — through the PR #186 decoders into
/// `PerasTelescopeCert::verify` and `verify_short` for the decoded round
/// and point (the short form against the fixture's registered anchors, so
/// a mutated head is judged as the certificate it now names, not the
/// original). Everything that decodes must re-encode to its own bytes.
/// The prediction (issue #207, step 1, checkpointed before the sweep was
/// written): zero accepted mutations — out-of-range starts and seats and
/// vote seats other than the chain's distinct seats are refused at decode,
/// and what decodes was expected to fail the chain's bin/target, coverage
/// or final-filter checks or the hash-KES signature check; the sweep
/// observes acceptance only, not which check refused each mutation.
/// Observed (issue #207, 2026-12-10, release, this host): the
/// prediction held — zero accepted mutations in both forms; everything
/// that decoded re-encoded to its own bytes. Encoded sizes swept at every
/// byte, asserted below so the claim cannot drift from the fixtures.
/// Scope: one deterministic fixture per form and three XOR masks per byte
/// (not each bit individually). The unequal-weight and above-quorum plain
/// forms of issue #205 are swept by the plain-form test below, not here.
#[test]
fn no_mutated_peras_telescope_envelope_at_64bit_params_is_accepted() {
    // Telescope forms: 40 equal-weight seats, proved from 30 votes at the
    // 64-bit parameters `peras.rs`'s own test uses; each certificate
    // carries only its chain's distinct votes, asserted below. The
    // fixture asserts both originals verify.
    let f = peras64();
    // The parameters SPEC §6a quotes, pinned so a `choose_telescope`
    // change cannot leave the claim describing a different sweep.
    assert_eq!(
        (f.p.n_p, f.p.n_f, f.p.u, f.p.starts, f.p.threshold),
        (30, 13, 57, 821, 1 << 59)
    );
    let c2 = &f.pc.committee;
    let tf = wire::encode_peras_telescope_cert(&f.telescope).unwrap();
    assert_eq!(f.telescope.cert.chain.len(), 57);
    assert_eq!(f.telescope.cert.votes.len(), 26);
    assert_eq!(tf.len(), 31_782);
    sweep(
        &tf,
        &MASKS,
        usize::MAX,
        |m| match wire::decode_peras_telescope_cert(m, &f.p, c2) {
            Err(_) => false,
            Ok(x) => {
                assert_eq!(
                    wire::encode_peras_telescope_cert(&x).unwrap(),
                    m,
                    "two encodings of one certificate"
                );
                x.verify(&f.pc, &f.p).is_ok()
            }
        },
    );
    let ts = wire::encode_peras_telescope_cert(&f.telescope_short).unwrap();
    assert_eq!(f.telescope_short.cert.chain.len(), 57);
    assert_eq!(f.telescope_short.cert.votes.len(), 26);
    assert_eq!(ts.len(), 16_130);
    sweep(
        &ts,
        &MASKS,
        usize::MAX,
        |m| match wire::decode_peras_telescope_cert_short(m, &f.p, c2) {
            Err(_) => false,
            Ok(x) => {
                assert_eq!(
                    wire::encode_peras_telescope_cert(&x).unwrap(),
                    m,
                    "two encodings of one certificate"
                );
                x.verify_short(&f.pc, &f.book, &f.p).is_ok()
            }
        },
    );
}

/// Bit-sweep of the plain Peras certificate envelopes with unequal seat
/// weights and an above-quorum vote count (issue #205): masks `0x01`,
/// `0x80` and `0xff` at every byte of the full and short forms of the
/// `peras_plain_unequal_above_quorum` fixture — 8 seats weighted 1..=8
/// (total 36, quorum weight 27), 6 votes from seats 2..=7 carrying
/// weight 33 — through `decode_peras_cert` / `decode_peras_cert_short`
/// into `PerasCert::verify` / `verify_short` for the decoded round and
/// point. Everything that decodes must re-encode to its own bytes.
///
/// The prediction (issue #205, step 1, checkpointed before the sweep was
/// written): zero accepted mutations, and no legitimately-accepted class
/// exists for same-length bit flips of this envelope. The weights are
/// the verifier's, never on the wire, so no flip can change the quorum
/// arithmetic; round/slot/hash flips change the point every vote signs;
/// a count flip cannot drop a vote and still decode (the decoder
/// requires exact consumption, so a smaller count leaves trailing bytes
/// and a larger one runs out or past the seat bound) — the
/// above-quorum drop-a-vote case SPEC §6a names for the fuzzer's
/// length-field rewrites needs a length change, not a bit flip; seat
/// flips are refused at decode (order/bound) or name a different key
/// whose signature check fails; signature flips fail the hash-KES check.
/// The fixture's above-quorum margin itself is pinned in memory below:
/// the certificate minus its lightest vote still verifies, minus its
/// heaviest it is below quorum — so the sweep runs on a certificate
/// whose acceptance genuinely has weight to spare.
/// Observed (issue #205, 2026-12-18, release, this host): the
/// prediction held — zero accepted mutations in both forms
/// (7,346 B full and 3,734 B short, 33,240 mutations in all);
/// everything that decoded re-encoded to its own bytes. Encoded
/// sizes swept at every byte, asserted below so the claim cannot
/// drift from the fixture. Scope: one deterministic fixture per form
/// and three XOR masks per byte (not each bit individually).
#[test]
fn no_mutated_peras_plain_unequal_above_quorum_is_accepted() {
    let (pc, book, cert) = peras_plain_unequal_above_quorum();
    // The weighted quorum arithmetic the fixture claims, pinned:
    // total 36, quorum at weight 27, the certificate carries 33.
    assert_eq!(pc.total_weight(), 36);
    assert!(pc.has_quorum(33));
    assert!(pc.has_quorum(27));
    assert!(!pc.has_quorum(26));
    let without_lightest: Vec<Vote> = cert.votes.iter().filter(|v| v.seat != 2).cloned().collect();
    let dropped_light = PerasCert::new(PERAS_ROUND, PERAS_POINT, without_lightest).unwrap();
    assert_eq!(dropped_light.verify(&pc), Ok(()));
    let without_heaviest: Vec<Vote> = cert.votes.iter().filter(|v| v.seat != 7).cloned().collect();
    let dropped_heavy = PerasCert::new(PERAS_ROUND, PERAS_POINT, without_heaviest).unwrap();
    assert!(matches!(
        dropped_heavy.verify(&pc),
        Err(tesseract::peras::PerasError::BelowQuorum { .. })
    ));

    let c = &pc.committee;
    let full = wire::encode_peras_cert(&cert).unwrap();
    assert_eq!(full.len(), 7_346);
    sweep(
        &full,
        &MASKS,
        usize::MAX,
        |m| match wire::decode_peras_cert(m, c) {
            Err(_) => false,
            Ok(x) => {
                assert_eq!(
                    wire::encode_peras_cert(&x).unwrap(),
                    m,
                    "two encodings of one certificate"
                );
                x.verify(&pc).is_ok()
            }
        },
    );
    let short = cert.to_short();
    let short_bytes = wire::encode_peras_cert(&short).unwrap();
    assert_eq!(short_bytes.len(), 3_734);
    sweep(
        &short_bytes,
        &MASKS,
        usize::MAX,
        |m| match wire::decode_peras_cert_short(m, c) {
            Err(_) => false,
            Ok(x) => {
                assert_eq!(
                    wire::encode_peras_cert(&x).unwrap(),
                    m,
                    "two encodings of one certificate"
                );
                x.verify_short(&pc, &book).is_ok()
            }
        },
    );
}

// ------------------------------------------------------------ Midnight AURA

/// A Midnight chain of AURA headers sealed with hash KES: four authorities,
/// a full seal for each one's first turn of a period and short seals after,
/// each header with the AURA state of its parent.
struct Aura {
    cfg: tesseract::aura::AuraConfig,
    headers: Vec<(tesseract::aura::AuraChainState, SubstrateHeader)>,
}

fn aura_chain() -> Aura {
    use tesseract::aura::{seal, AuraChainState, AuraConfig, AURA_ENGINE_ID};
    use tesseract::profile::{demo_chain, vote_key_seed, Protocol};
    let chain = demo_chain("midnight");
    let mut keys: Vec<HashKesSecret> = (0..4)
        .map(|i| {
            let seed = vote_key_seed(&[i as u8 + 1; 32], &chain, Protocol::MidnightAura, 0);
            HashKesSecret::generate(&seed, 4, 8)
        })
        .collect();
    let cfg = AuraConfig {
        chain,
        authorities: keys.iter().map(|k| k.public_key()).collect(),
        first_slot: 1_000,
        turns_per_period: 8,
        max_periods: 4,
        allowed_drift: 2,
    };
    let mut state = AuraChainState::default();
    let mut tip = SubstrateHeader {
        parent_hash: [0; 32],
        number: 0,
        state_root: [1; 32],
        extrinsics_root: [2; 32],
        digest: vec![],
    };
    let mut headers = Vec::new();
    for slot in 1_000..1_040u64 {
        let unsealed = SubstrateHeader {
            parent_hash: tip.hash(),
            number: tip.number + 1,
            state_root: [slot as u8; 32],
            extrinsics_root: [3; 32],
            digest: vec![DigestItem::PreRuntime(
                AURA_ENGINE_ID,
                slot.to_le_bytes().to_vec(),
            )],
        };
        let a = cfg.author_of(slot).unwrap();
        let h = seal(&cfg, unsealed, &mut keys[a], state.anchored_for(&cfg, slot)).unwrap();
        headers.push((state.clone(), h.clone()));
        state.check_header(&cfg, &h, slot).unwrap();
        tip = h;
    }
    Aura { cfg, headers }
}

fn seal_bytes(h: &SubstrateHeader) -> Vec<u8> {
    match h.digest.last() {
        Some(DigestItem::Seal(_, b)) => b.clone(),
        _ => panic!("unsealed"),
    }
}

fn slot_of(h: &SubstrateHeader) -> u64 {
    tesseract::aura::slot_of(h).unwrap()
}

/// Would a node accept `h` with its seal replaced by `seal`?
fn aura_accepts(
    a: &Aura,
    state: &tesseract::aura::AuraChainState,
    h: &SubstrateHeader,
    seal: &[u8],
) -> bool {
    let mut m = h.clone();
    *m.digest.last_mut().unwrap() = DigestItem::Seal(*b"aura", seal.to_vec());
    state
        .clone()
        .check_header(&a.cfg, &m, slot_of(h) + a.cfg.allowed_drift)
        .is_ok()
}

#[test]
fn no_mutated_aura_seal_or_slot_is_accepted() {
    let a = aura_chain();
    let (mp, tp) = (a.cfg.max_periods, a.cfg.turns_per_period);
    // A full seal (the first header) and a short one (an author's second turn).
    for (state, h) in [&a.headers[0], &a.headers[4]] {
        let seal = seal_bytes(h);
        sweep(
            &seal,
            &MASKS,
            usize::MAX,
            |m| match wire::decode_aura_seal(m, mp, tp) {
                Err(_) => false,
                Ok(s) => {
                    assert_eq!(s.encode().unwrap(), m, "two encodings of one seal");
                    aura_accepts(&a, state, h, m)
                }
            },
        );
        truncations_and_padding(&seal, |x| wire::decode_aura_seal(x, mp, tp));
        // Every bit of the slot digest: another slot, another author or turn.
        let slot = slot_of(h).to_le_bytes();
        sweep(&slot, &MASKS, usize::MAX, |m| {
            let mut x = h.clone();
            x.digest[0] = DigestItem::PreRuntime(*b"aura", m.to_vec());
            state.clone().check_header(&a.cfg, &x, u64::MAX).is_ok()
        });
    }
}

#[test]
fn fuzzed_aura_seals_never_panic_or_verify() {
    let a = aura_chain();
    let (mp, tp) = (a.cfg.max_periods, a.cfg.turns_per_period);
    let corpus: Vec<Vec<u8>> = a.headers.iter().map(|(_, h)| seal_bytes(h)).collect();
    let decoded = fuzz(
        "aura seal",
        0xa07a,
        &corpus,
        |b| wire::decode_aura_seal(b, mp, tp),
        |s| s.encode().unwrap(),
        |k, s| {
            let (state, h) = &a.headers[k];
            aura_accepts(&a, state, h, &s.encode().unwrap())
        },
    );
    assert!(decoded > 0, "fuzzer never produced a decodable seal");
}

/// A test cap for Substrate headers, not a Midnight limit: the decoder's
/// cap is the caller's.
const SUBSTRATE_TEST_CAP: usize = 64 * 1024;

#[test]
fn substrate_headers_round_trip_and_refuse_non_canonical_scale() {
    use tesseract::grandpa::scale_compact;
    let digest = vec![
        DigestItem::Other(vec![]),
        DigestItem::Consensus(*b"gran", vec![7; 63]),
        DigestItem::PreRuntime(*b"aura", vec![8; 64]),
        // A byte-string length in the four-byte compact mode.
        DigestItem::Seal(*b"aura", vec![9; 16_384]),
    ];
    // Every compact-mode edge the block number can sit on.
    for number in [0, 63, 64, 16_383, 16_384, (1 << 30) - 1, 1 << 30, u32::MAX] {
        let h = SubstrateHeader {
            parent_hash: [1; 32],
            number,
            state_root: [2; 32],
            extrinsics_root: [3; 32],
            digest: digest.clone(),
        };
        let b = h.encode();
        assert_eq!(
            wire::decode_substrate_header(&b, SUBSTRATE_TEST_CAP).unwrap(),
            h,
            "number {number}"
        );
        assert_eq!(
            wire::decode_substrate_header(&b, b.len() - 1),
            Err(WireError::TooLarge)
        );
    }
    let small = SubstrateHeader {
        parent_hash: [1; 32],
        number: 1,
        state_root: [2; 32],
        extrinsics_root: [3; 32],
        digest: vec![
            DigestItem::Other(b"x".to_vec()),
            DigestItem::Consensus(*b"gran", vec![]),
            DigestItem::PreRuntime(*b"aura", 5u64.to_le_bytes().to_vec()),
            DigestItem::Seal(*b"aura", vec![9; 4]),
        ],
    };
    truncations_and_padding(&small.encode(), |x| {
        wire::decode_substrate_header(x, SUBSTRATE_TEST_CAP)
    });

    // A header whose number is the raw compact bytes given, no digest.
    let with_number = |raw: &[u8]| {
        let mut b = vec![1u8; 32];
        b.extend_from_slice(raw);
        b.extend_from_slice(&[2; 32]);
        b.extend_from_slice(&[3; 32]);
        b.push(0);
        b
    };
    let decode = |b: &[u8]| wire::decode_substrate_header(b, SUBSTRATE_TEST_CAP);
    // One in each wider mode than it needs, 2^30 - 1 in the big-integer
    // mode, and 2^30 with a zero top byte: second encodings, all refused.
    for raw in [
        &[5, 0][..],
        &[6, 0, 0, 0],
        &[3, 1, 0, 0, 0],
        &[3, 0xff, 0xff, 0xff, 0x3f],
        &[7, 0, 0, 0, 0x40, 0],
    ] {
        assert_eq!(
            decode(&with_number(raw)),
            Err(WireError::NotCanonical("scale compact")),
            "{raw:?}"
        );
    }
    // A big integer wider than a u64, and a number past the u32 the
    // struct carries.
    assert_eq!(
        decode(&with_number(&[23])),
        Err(WireError::OutOfRange("scale compact"))
    );
    let mut raw = Vec::new();
    scale_compact(u64::from(u32::MAX) + 1, &mut raw);
    assert_eq!(
        decode(&with_number(&raw)),
        Err(WireError::OutOfRange("block number"))
    );

    // Digest tails after an otherwise valid prefix: an unmodelled tag is
    // refused, not skipped, and counts or lengths the remaining bytes
    // cannot hold are refused before they size an allocation.
    let with_digest = |tail: &[u8]| {
        let mut b = with_number(&[4]);
        b.pop();
        b.extend_from_slice(tail);
        b
    };
    assert_eq!(
        decode(&with_digest(&[4, 7, 0])),
        Err(WireError::BadTag {
            what: "digest item",
            got: 7
        })
    );
    let mut huge = Vec::new();
    scale_compact(u64::MAX, &mut huge);
    assert_eq!(decode(&with_digest(&huge)), Err(WireError::Truncated));
    let mut tail = vec![4, 0];
    tail.extend_from_slice(&huge);
    assert_eq!(decode(&with_digest(&tail)), Err(WireError::Truncated));
    // Two items claimed, room for one empty other.
    assert_eq!(decode(&with_digest(&[8, 0, 0])), Err(WireError::Truncated));
}

#[test]
fn aura_headers_decode_from_bytes_and_fuzzed_headers_never_verify() {
    let a = aura_chain();
    // A full seal (the first header) and a short one (an author's second
    // turn): everything the verifier uses arrives through the decoder.
    for (state, h) in [&a.headers[0], &a.headers[4]] {
        let decoded = wire::decode_substrate_header(&h.encode(), SUBSTRATE_TEST_CAP).unwrap();
        assert_eq!(decoded, *h);
        let slot = slot_of(h);
        assert_eq!(
            state
                .clone()
                .check_header(&a.cfg, &decoded, slot + a.cfg.allowed_drift),
            Ok((slot, a.cfg.author_of(slot).unwrap()))
        );
    }
    assert_eq!(seal_bytes(&a.headers[0].1)[0], 1, "full seal");
    assert_eq!(seal_bytes(&a.headers[4].1)[0], 2, "short seal");
    let corpus: Vec<Vec<u8>> = a.headers.iter().map(|(_, h)| h.encode()).collect();
    let decoded = fuzz(
        "substrate header",
        0x5b57,
        &corpus,
        |b| wire::decode_substrate_header(b, SUBSTRATE_TEST_CAP),
        |h| h.encode(),
        |k, h| {
            let (state, original) = &a.headers[k];
            state
                .clone()
                .check_header(&a.cfg, h, slot_of(original) + a.cfg.allowed_drift)
                .is_ok()
        },
    );
    assert!(decoded > 0, "fuzzer never produced a decodable header");
}

/// Bit-sweep of valid Substrate headers (issue #187): masks `0x01`,
/// `0x80` and `0xff` at every byte of the full-seal (`headers[0]`) and
/// short-seal (`headers[4]`) AURA headers of `aura_chain()`, through
/// `decode_substrate_header` into `AuraChainState::check_header` from
/// each header's own parent state — the header fuzzer's predicate.
/// Everything that decodes must re-encode to its own bytes.
///
/// The prediction (issue #187, step 1, checkpointed before the sweep was
/// written): zero accepted, and no unbound field. Every byte before the
/// seal item is in the pre-hash the seal signs (`seal_point`), and the
/// strict decoder means a flip that still decodes is a different
/// pre-header, so a different signed point. `parent_hash` is bound only
/// that way: `check_header` keeps no parent linkage. Seal tag and engine
/// id flips leave no AURA seal last (`NoSeal`) or an unmodelled tag
/// (decoder refusal); its length prefix and the digest count fail
/// exact consumption; seal payload flips are the seal sweep above,
/// re-checked in place.
///
/// Observed (issue #187, 2026-12-18, release, this host): the
/// prediction held — zero accepted in both forms. Full seal: 1,348 B,
/// 4,044 mutations, 4,025 decoded (19 refused by the decoder). Short
/// seal: 730 B, 2,190 mutations, 2,171 decoded (19 refused). Every
/// decoded mutation was rejected by `check_header`, overwhelmingly as
/// `BadSignature`; the per-error split is asserted below.
/// Scope: one deterministic header per seal form and three XOR masks
/// per byte (not each bit individually).
#[test]
fn no_mutated_aura_substrate_header_is_accepted() {
    let a = aura_chain();
    // (header index, encoded bytes, mutations, decoded) per seal form.
    let mut observed = Vec::new();
    for k in [0usize, 4] {
        let (state, h) = &a.headers[k];
        let now = slot_of(h) + a.cfg.allowed_drift;
        let bytes = h.encode();
        let (mut mutations, mut decoded) = (0usize, 0usize);
        let mut accepted = Vec::new();
        let mut rejections = std::collections::BTreeMap::new();
        let mut m = bytes.clone();
        for i in 0..bytes.len() {
            for &mask in &MASKS {
                m[i] ^= mask;
                mutations += 1;
                if let Ok(x) = wire::decode_substrate_header(&m, SUBSTRATE_TEST_CAP) {
                    decoded += 1;
                    assert_eq!(x.encode(), m, "two encodings of one header");
                    match state.clone().check_header(&a.cfg, &x, now) {
                        Ok(_) => accepted.push((i, mask)),
                        Err(e) => {
                            let kind = format!("{e:?}");
                            let kind = kind.split([' ', '(', '{']).next().unwrap().to_string();
                            *rejections.entry(kind).or_insert(0usize) += 1;
                        }
                    }
                }
                m[i] ^= mask;
            }
        }
        assert!(
            accepted.is_empty(),
            "header {k}: mutations accepted at (byte, mask): {accepted:?}"
        );
        let rejections: Vec<(String, usize)> = rejections.into_iter().collect();
        observed.push((k, bytes.len(), mutations, decoded, rejections));
    }
    // Pinned so the claim in SPEC §6a cannot drift from the fixture: per
    // form, encoded bytes, byte x mask mutations, how many decoded (the
    // rest were refused by the decoder), and how `check_header` rejected
    // every decoded one.
    assert_eq!(
        observed,
        vec![
            (
                0,
                1_348,
                4_044,
                4_025,
                vec![
                    ("BadSeal".to_string(), 37),
                    ("BadSignature".to_string(), 3_940),
                    ("NoSeal".to_string(), 13),
                    ("NoSlot".to_string(), 12),
                    ("OutOfKeyRange".to_string(), 3),
                    ("SlotInFuture".to_string(), 20),
                ]
            ),
            (
                4,
                730,
                2_190,
                2_171,
                vec![
                    ("BadSeal".to_string(), 9),
                    ("BadSignature".to_string(), 2_114),
                    ("NoSeal".to_string(), 13),
                    ("NoSlot".to_string(), 12),
                    ("SlotInFuture".to_string(), 20),
                    ("SlotNotIncreasing".to_string(), 3),
                ]
            ),
        ]
    );
}

#[test]
fn descendant_support_and_justification_round_trip_from_bytes() {
    // One real chain: votes sign the tip, the certificate certifies the
    // first block, and the justification ships the headers in between.
    // Everything the verifier uses arrives through the wire decoders.
    let blocks = era_blocks(KesScheme::HashWots);
    let params = &blocks[0].0.params;
    let target = blocks[0].1.header.hash();
    let tip = blocks[2].1.header.hash();
    assert_eq!(blocks[1].1.header.body.prev, target);
    assert_eq!(blocks[2].1.header.body.prev, blocks[1].1.header.hash());
    let justification = Justification {
        headers: vec![blocks[1].1.header.clone(), blocks[2].1.header.clone()],
    };
    let jb = wire::encode_justification(&justification).unwrap();
    assert_eq!(jb.len(), justification.encoded_len());
    let justification = wire::decode_justification(&jb, params).unwrap();
    assert_eq!(wire::encode_justification(&justification).unwrap(), jb);
    let descends = justification.oracle();
    assert!(descends(&target, &tip));

    let v = votes_for(&tip);
    let supports: Vec<Support> = v
        .votes
        .iter()
        .map(|x| Support {
            block: tip,
            vote: x.clone(),
        })
        .collect();
    let cert = prove_telescope(&v.p, ROUND, &target, &supports).expect("certifies");
    let cb = wire::encode_telescope(&cert).unwrap();
    assert_eq!(cb.len(), cert.encoded_len());
    let back = wire::decode_telescope_support(&cb, &v.p, &v.c).unwrap();
    assert_eq!(wire::encode_telescope(&back).unwrap(), cb);
    assert!(verify_telescope_support(
        &v.c, &v.p, ROUND, &target, &back, &descends
    ));

    let shorts: Vec<Support<ShortVote>> = v
        .votes
        .iter()
        .map(|x| Support {
            block: tip,
            vote: ShortVote::from(x),
        })
        .collect();
    let short_cert = prove_telescope(&v.p, ROUND, &target, &shorts).expect("certifies");
    let sb = wire::encode_telescope(&short_cert).unwrap();
    assert_eq!(sb.len(), short_cert.encoded_len());
    let back = wire::decode_telescope_support_short(&sb, &v.p, &v.c).unwrap();
    assert_eq!(wire::encode_telescope(&back).unwrap(), sb);
    assert!(verify_telescope_support_short(
        &v.c, &v.book, &v.p, ROUND, &target, &back, &descends
    ));

    truncations_and_padding(&sb, |x| wire::decode_telescope_support_short(x, &v.p, &v.c));
    truncations_and_padding(&jb, |x| wire::decode_justification(x, params));
}

#[test]
fn justification_headers_must_be_canonical_and_bounded() {
    let blocks = era_blocks(KesScheme::HashWots);
    let params = &blocks[0].0.params;
    let (a, b) = (blocks[1].1.header.clone(), blocks[2].1.header.clone());

    // The empty justification (every vote signs the target itself).
    let empty = Justification::default();
    assert_eq!(wire::encode_justification(&empty).unwrap(), vec![0, 0]);
    assert!(wire::decode_justification(&[0, 0], params)
        .unwrap()
        .headers
        .is_empty());

    // The layout with none of the encoder's refusals, for bytes a peer
    // could send that this node would never produce.
    fn raw(headers: &[Header]) -> Vec<u8> {
        let mut out = (headers.len() as u16).to_le_bytes().to_vec();
        for h in headers {
            let bytes = h.encode();
            out.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&bytes);
        }
        out
    }

    // Reversed and duplicated headers are a second encoding of a set: the
    // encoder will not produce them and the decoder will not take them.
    for headers in [vec![b.clone(), a.clone()], vec![a.clone(), a.clone()]] {
        assert_eq!(
            wire::encode_justification(&Justification {
                headers: headers.clone()
            }),
            None
        );
        assert_eq!(
            wire::decode_justification(&raw(&headers), params).err(),
            Some(WireError::NotCanonical("justification headers"))
        );
    }
    // Same height, different hash: votes on different descendant forks can
    // ship both, so the hash tiebreak must accept the pair in hash order
    // and refuse it the other way round.
    let mut fork = a.clone();
    fork.body.body_hash = [99; 32];
    assert_eq!(fork.body.block_no, a.body.block_no);
    assert_ne!(fork.hash(), a.hash());
    let mut pair = vec![a.clone(), fork];
    pair.sort_by_key(|h| (h.body.block_no, h.hash()));
    let bytes = wire::encode_justification(&Justification {
        headers: pair.clone(),
    })
    .unwrap();
    assert_eq!(
        wire::decode_justification(&bytes, params).unwrap().headers,
        pair
    );
    pair.reverse();
    assert_eq!(
        wire::encode_justification(&Justification {
            headers: pair.clone()
        }),
        None
    );
    assert_eq!(
        wire::decode_justification(&raw(&pair), params).err(),
        Some(WireError::NotCanonical("justification headers"))
    );
    // A header over the cap does not encode either.
    let mut huge = a.clone();
    huge.body.leader_proof.path = vec![[0; 32]; 200];
    assert!(huge.encode().len() > wire::MAX_HEADER_BYTES);
    assert_eq!(
        wire::encode_justification(&Justification {
            headers: vec![huge]
        }),
        None
    );
    // A count the bytes cannot carry, and a header over the cap, are
    // refused with these errors. This pins the error variants, not the
    // decoder's allocation behaviour.
    assert_eq!(
        wire::decode_justification(&u16::MAX.to_le_bytes(), params).err(),
        Some(WireError::Truncated)
    );
    let mut big = 1u16.to_le_bytes().to_vec();
    big.extend_from_slice(&((wire::MAX_HEADER_BYTES + 1) as u16).to_le_bytes());
    assert_eq!(
        wire::decode_justification(&big, params).err(),
        Some(WireError::TooLarge)
    );
    // Slack inside a header's length prefix is trailing bytes, not padding
    // the next header can hide in.
    let hb = a.encode();
    let mut slack = 1u16.to_le_bytes().to_vec();
    slack.extend_from_slice(&((hb.len() + 1) as u16).to_le_bytes());
    slack.extend_from_slice(&hb);
    slack.push(0);
    assert_eq!(
        wire::decode_justification(&slack, params).err(),
        Some(WireError::TrailingBytes)
    );
}

/// The genesis decoder (`wire::decode_genesis`), which a light client runs
/// on bytes it fetched. Canonical only: a genesis is trusted input pinned
/// by hash out of band (`wasm/README.md`), and a changed stake, nonce or
/// parameter is still a well-formed genesis, so no verifier predicate
/// could honestly reject every changed case. What must hold is that no
/// input panics, everything accepted re-encodes to the same bytes, and a
/// decoded genesis that rebuilds a ledger does so without panicking.
#[test]
fn fuzzed_genesis_never_panics_and_decodes_canonically() {
    use tesseract::genesis::{simulate, Genesis};
    let corpus: Vec<Vec<u8>> = [KesScheme::HashWots, KesScheme::HashAnchored]
        .into_iter()
        .map(|k| {
            simulate(&Params::small().with_kes(k), 2, 0, 3)
                .genesis
                .encode()
                .unwrap()
        })
        .collect();
    let decoded = fuzz_canonical("genesis", 0x6e5e, &corpus, wire::decode_genesis, |g| {
        let _ = g.ledger();
        Genesis::encode(g).unwrap()
    });
    assert!(decoded > 0, "fuzzer never produced a decodable genesis");
}
