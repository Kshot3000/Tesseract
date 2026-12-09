//! Adversarial robustness (SPEC §6a): what a node does with hostile bytes.
//!
//! Automated, increasingly AI-driven, bug-hunting goes after the code that
//! parses untrusted input. These tests do the same, deterministically, so a
//! regression shows up in CI:
//!
//! * **Round trip.** Every message kind decodes back to what was encoded,
//!   in every era and KES scheme.
//! * **Every byte matters.** Flipping bits at every byte position of a
//!   valid header, block, vote, anchor or certificate never yields
//!   something the node accepts: the decoder refuses it, or it decodes to a
//!   *different* value that validation rejects.
//! * **Truncation and padding.** Every proper prefix and every extension
//!   fails to decode.
//! * **Fuzzing.** Random bytes and structure-aware mutations (byte sets,
//!   inserts, deletes, splices, length-field rewrites) never panic a
//!   decoder, and anything that does decode re-encodes to the same bytes.
//!
//! The fuzz loop runs `TESSERACT_FUZZ_ITERS` cases per target (default
//! 3,000); set it higher for a long run.

use tesseract::block::{Block, Header, Registration};
use tesseract::forge::Forger;
use tesseract::hashkes::{HashKesSecret, PeriodAnchor};
use tesseract::ledger::Ledger;
use tesseract::params::{Era, EraSchedule, KesScheme, Params};
use tesseract::vote::{
    anchor_for, cast, choose_telescope, prove_telescope, verify_telescope, verify_telescope_short,
    verify_vote, AnchorBook, Committee, ShortVote, TelescopeCert, TelescopeParams, Vote,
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
                .issue_opcert(params.scheme_id_at(s), Some([5; 32]), [6; 32], 1, 0);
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
                .chain(pool.anchor(params.kes_period_of(s) + 1))
                .collect(),
                b"some transactions",
            )
        } else {
            (vec![], b"")
        };
        if kes == KesScheme::HashAnchored && era > 0 {
            let period = ledger.params.kes_period_of(s);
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
    let (c, mut ks) = committee(60, 8);
    let p = choose_telescope(54, 20, 16, 8, 64).expect("feasible");
    let mut book = AnchorBook::default();
    let mut votes = Vec::new();
    let mut anchors = Vec::new();
    for (i, k) in ks.iter_mut().enumerate().take(54) {
        let a = anchor_for(k, &c, ROUND).unwrap();
        book.register(&c, i as u32, a.clone()).unwrap();
        anchors.push(a);
        votes.push(cast(k, &c, i as u32, ROUND, &BLOCK).unwrap());
    }
    let cert = prove_telescope(&p, ROUND, &BLOCK, &votes).expect("certifies");
    let shorts: Vec<ShortVote> = votes.iter().map(ShortVote::from).collect();
    let short_cert = prove_telescope(&p, ROUND, &BLOCK, &shorts).expect("certifies");
    assert!(verify_telescope(&c, &p, ROUND, &BLOCK, &cert));
    assert!(verify_telescope_short(
        &c,
        &book,
        &p,
        ROUND,
        &BLOCK,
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

fn enc_vote(v: &Vote) -> Vec<u8> {
    let mut b = Vec::new();
    v.encode(&mut b);
    b
}

fn enc_short(v: &ShortVote) -> Vec<u8> {
    let mut b = Vec::new();
    v.encode(&mut b);
    b
}

fn enc_anchor(a: &PeriodAnchor) -> Vec<u8> {
    let mut b = Vec::new();
    a.encode(&mut b);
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
/// re-encode to exactly the same bytes (one encoding per value). A panic
/// fails the test with the case number, reproducible from the fixed seed.
fn fuzz<T>(
    name: &str,
    seed: u64,
    corpus: &[Vec<u8>],
    decode: impl Fn(&[u8]) -> Result<T, WireError>,
    encode: impl Fn(&T) -> Vec<u8>,
) -> usize {
    let mut rng = Rng(seed);
    let mut decoded = 0;
    for case in 0..iters() {
        let input = if rng.below(8) == 0 || corpus.is_empty() {
            let n = rng.below(512);
            (0..n).map(|_| rng.byte()).collect()
        } else {
            let k = rng.below(corpus.len());
            mutate(&mut rng, &corpus[k], corpus)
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
    let cb = wire::encode_telescope(&v.cert);
    assert_eq!(cb.len(), v.cert.encoded_len());
    let back = wire::decode_telescope(&cb, &v.p, &v.c).unwrap();
    assert_eq!(wire::encode_telescope(&back), cb);
    assert!(verify_telescope(&v.c, &v.p, ROUND, &BLOCK, &back));
    let sb = wire::encode_telescope(&v.short_cert);
    assert_eq!(sb.len(), v.short_cert.encoded_len());
    let back = wire::decode_telescope_short(&sb, &v.p, &v.c).unwrap();
    assert_eq!(wire::encode_telescope(&back), sb);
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
                        state.clone().apply_block(&x).is_ok()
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
    sweep(
        &wire::encode_telescope(&v.cert),
        &MASKS,
        4_000,
        |m| match wire::decode_telescope(m, &v.p, &v.c) {
            Err(_) => false,
            Ok(x) => verify_telescope(&v.c, &v.p, ROUND, &BLOCK, &x),
        },
    );
    sweep(
        &wire::encode_telescope(&v.short_cert),
        &MASKS,
        usize::MAX,
        |m| match wire::decode_telescope_short(m, &v.p, &v.c) {
            Err(_) => false,
            Ok(x) => verify_telescope_short(&v.c, &v.book, &v.p, ROUND, &BLOCK, &x),
        },
    );
}

#[test]
fn truncated_or_padded_messages_do_not_decode() {
    for (state, b) in era_blocks(KesScheme::HashWots) {
        let p = &state.params;
        truncations_and_padding(&b.header.encode(), |x| wire::decode_header(x, p));
        // A block's last registration can legitimately be followed by
        // another, so padding is checked by the fuzzer; prefixes here.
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
    truncations_and_padding(&wire::encode_telescope(&v.short_cert), |x| {
        wire::decode_telescope_short(x, &v.p, &v.c)
    });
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
        );
        decoded += fuzz(
            "block",
            0xb10c + i as u64,
            &block_bytes,
            |b| wire::decode_block(b, params),
            wire::encode_block,
        );
    }

    let v = votes();
    let vote_corpus: Vec<Vec<u8>> = v.votes.iter().take(8).map(enc_vote).collect();
    decoded += fuzz(
        "vote",
        0x5e47,
        &vote_corpus,
        |b| wire::decode_vote(b, &v.c),
        enc_vote,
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
    );
    let anchor_corpus: Vec<Vec<u8>> = v.anchors.iter().take(8).map(enc_anchor).collect();
    decoded += fuzz(
        "anchor",
        0xa4c4,
        &anchor_corpus,
        |b| wire::decode_anchor(b, &v.c),
        enc_anchor,
    );
    let cert_corpus = vec![wire::encode_telescope(&v.cert)];
    decoded += fuzz(
        "telescope",
        0x7e1e,
        &cert_corpus,
        |b| wire::decode_telescope(b, &v.p, &v.c),
        wire::encode_telescope,
    );
    let short_cert_corpus = vec![wire::encode_telescope(&v.short_cert)];
    decoded += fuzz(
        "short telescope",
        0x5c3e,
        &short_cert_corpus,
        |b| wire::decode_telescope_short(b, &v.p, &v.c),
        wire::encode_telescope,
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
        wire::decode_telescope(&wire::encode_telescope(&swapped), &v.p, &v.c).err(),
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
    assert!(wire::decode_telescope(&wire::encode_telescope(&foreign), &v.p, &v.c).is_err());
    // A chain seat outside the committee.
    let mut b = wire::encode_telescope(&v.cert);
    b[4..6].copy_from_slice(&(v.c.seats() as u16).to_le_bytes());
    assert_eq!(
        wire::decode_telescope(&b, &v.p, &v.c).err(),
        Some(WireError::OutOfRange("seat"))
    );
}
