//! Finality evidence for Midnight (GRANDPA justifications) and Cardano
//! (Peras certificates) with post-quantum votes: sizes and verify times.
//!
//!     cargo run --release --example chains
//!
//! Every object is built, signed and verified with the real code
//! (`grandpa.rs`, `peras.rs`); byte counts are the encoded objects. The
//! classical and ML-DSA rows are arithmetic from published sizes (Ed25519
//! signature 64 B and key 32 B; ML-DSA-44 signature 2,420 B and public key
//! 1,312 B), labelled as such. Midnight header seals use ML-DSA-44's size
//! filled with placeholder bytes: only the length matters for transport.
use std::collections::HashMap;
use std::time::Instant;

use tesseract::grandpa::*;
use tesseract::hash::Hash;
use tesseract::hashkes::HashKesSecret;
use tesseract::peras::*;
use tesseract::profile::{demo_chain, vote_key_seed, Protocol};
use tesseract::vote::{self, AnchorBook, Committee};

const ROUNDS: u64 = 1024;
const PERIODS: u32 = 64;
const MLDSA44_SIG: usize = 2420;
const MLDSA44_PK: usize = 1312;

fn keys(n: usize, chain: &Hash, proto: Protocol, epoch: u64) -> Vec<HashKesSecret> {
    (0..n)
        .map(|i| {
            let mut m = [0u8; 32];
            m[..8].copy_from_slice(&(i as u64).to_le_bytes());
            HashKesSecret::generate(&vote_key_seed(&m, chain, proto, epoch), PERIODS, ROUNDS)
        })
        .collect()
}

fn committee(ks: &[HashKesSecret]) -> Committee {
    Committee {
        keys: ks.iter().map(HashKesSecret::public_key).collect(),
        max_periods: PERIODS,
        rounds_per_period: ROUNDS,
        scheme_id: 3,
    }
}

/// A Midnight-shaped chain whose blocks carry an AURA slot and a seal of
/// `seal` bytes.
fn midnight_chain(n: u32, seal: usize) -> Vec<SubstrateHeader> {
    let mut v: Vec<SubstrateHeader> = vec![];
    for i in 0..=n {
        let parent = v.last().map_or([0; 32], SubstrateHeader::hash);
        v.push(SubstrateHeader {
            parent_hash: parent,
            number: 1_000_000 + i,
            state_root: [i as u8; 32],
            extrinsics_root: [7; 32],
            digest: vec![
                DigestItem::PreRuntime(*b"aura", (u64::from(i) + 9).to_le_bytes().to_vec()),
                DigestItem::Seal(*b"aura", vec![0xa5; seal]),
            ],
        });
    }
    v
}

fn main() {
    // Strict CLI (issue #249): any argument used to be ignored, so a
    // typo'd or misremembered flag still produced this bench's numbers.
    if let Some(a) = tesseract::cli::args().into_iter().next() {
        eprintln!("unknown argument {a} — chains takes no arguments");
        std::process::exit(2);
    }
    println!("hash-KES vote keys: {ROUNDS} rounds/period x {PERIODS} periods\n");

    // ------------------------------------------------------------ Midnight
    let mid = demo_chain("midnight");
    let hs = midnight_chain(3, MLDSA44_SIG);
    let header_pq = hs[1].encode().len();
    let header_ed = midnight_chain(1, 64)[1].encode().len();
    println!("Midnight GRANDPA justification (precommits from the threshold; 2/3 of them for the target, 1/3 for its child, so one header ships)");
    println!("Substrate header with an AURA slot and an ML-DSA-44 seal: {header_pq} B (Ed25519 seal: {header_ed} B)");
    println!("| authorities | threshold | Ed25519 today (arithmetic) | ML-DSA-44 as Substrate carries it (arithmetic) | hash-KES full (measured) | hash-KES short (measured) | verify full | verify short |");
    println!("|---|---|---|---|---|---|---|---|");
    let by_hash: HashMap<Hash, SubstrateHeader> =
        hs.iter().map(|h| (h.hash(), h.clone())).collect();
    for n in [10usize, 30, 100] {
        let mut ks = keys(n, &mid, Protocol::MidnightPrecommit, 7);
        let vs = VoterSet {
            chain: mid,
            set_id: 7,
            committee: committee(&ks),
            weights: vec![1; n],
        };
        let t = vs.threshold() as usize;
        let round = 5;
        let pcs: Vec<SignedPrecommit> = (0..t)
            .map(|i| {
                let b = if 3 * i < 2 * t { 1 } else { 2 };
                let p = Precommit {
                    target_hash: hs[b].hash(),
                    target_number: u64::from(hs[b].number),
                };
                sign_precommit(&mut ks[i], &vs, i as u32, round, p).unwrap()
            })
            .collect();
        let target = (hs[1].hash(), u64::from(hs[1].number));
        let j =
            GrandpaJustification::build(round, target, pcs, |h| by_hash.get(h).cloned()).unwrap();
        let t0 = Instant::now();
        j.verify(&vs, 7, target).unwrap();
        let vf = t0.elapsed();
        let mut book = AnchorBook::default();
        for (i, k) in ks.iter_mut().enumerate() {
            book.register(
                &vs.committee,
                i as u32,
                vote::anchor_for(k, &vs.committee, round).unwrap(),
            )
            .unwrap();
        }
        let s = j.to_short();
        let t0 = Instant::now();
        s.verify_short(&vs, &book, 7, target).unwrap();
        let vsh = t0.elapsed();
        let frame = 8 + 8 + 36 + 4 + 4 + j.votes_ancestries.len() * 4;
        let ed = frame + t * (36 + 64 + 32) + j.votes_ancestries.len() * header_ed;
        let ml = frame + t * (36 + MLDSA44_SIG + MLDSA44_PK) + j.votes_ancestries.len() * header_pq;
        println!(
            "| {n} | {t} | {ed} | {ml} | {} | {} | {vf:.2?} | {vsh:.2?} |",
            j.encoded_len(),
            s.encoded_len()
        );
    }
    let anchor = {
        let mut k = keys(1, &mid, Protocol::MidnightPrecommit, 7).remove(0);
        let c = committee(std::slice::from_ref(&k));
        vote::anchor_for(&mut k, &c, 0).unwrap().encoded_len()
    };
    println!("short precommits need each authority's period anchor ({anchor} B) registered once per {ROUNDS} rounds\n");

    // -------------------------------------------------------------- Cardano
    let ada = demo_chain("cardano");
    let n = 500usize;
    let t0 = Instant::now();
    let mut ks = keys(n, &ada, Protocol::CardanoPeras, 0);
    let pc = PerasCommittee {
        chain: ada,
        committee: committee(&ks),
        weights: vec![1; n],
    };
    println!(
        "Cardano Peras certificate, {n} equal-weight seats (keygen {:.1?})",
        t0.elapsed()
    );
    let point = Point {
        slot: 150_000_000,
        hash: [3; 32],
    };
    let round = 9;
    let quorum = (3 * n).div_ceil(4);
    let votes: Vec<_> = (0..quorum)
        .map(|i| cast_vote(&mut ks[i], &pc, i as u32, round, &point).unwrap())
        .collect();
    let full = PerasCert::new(round, point, votes.clone()).unwrap();
    let t0 = Instant::now();
    full.verify(&pc).unwrap();
    let vf = t0.elapsed();
    let mut book = AnchorBook::default();
    for (i, k) in ks.iter_mut().enumerate() {
        book.register(
            &pc.committee,
            i as u32,
            vote::anchor_for(k, &pc.committee, round).unwrap(),
        )
        .unwrap();
    }
    let short = full.to_short();
    let t0 = Instant::now();
    short.verify_short(&pc, &book).unwrap();
    let vs = t0.elapsed();
    println!("| form | proves | size B | verify |");
    println!("|---|---|---|---|");
    println!(
        "| Ed25519 votes (arithmetic) | {quorum} of {n} voted | {} | |",
        8 + 8 + 32 + 2 + quorum * (4 + 64)
    );
    println!(
        "| ML-DSA-44 votes (arithmetic) | {quorum} of {n} voted | {} | |",
        8 + 8 + 32 + 2 + quorum * (4 + MLDSA44_SIG)
    );
    println!(
        "| hash-KES votes | {quorum} of {n} voted | {} | {vf:.1?} |",
        full.encoded_len()
    );
    println!(
        "| hash-KES short votes | {quorum} of {n} voted | {} | {vs:.1?} |",
        short.encoded_len()
    );
    for n_f in [250usize, 300] {
        let p = vote::choose_telescope(quorum, n_f, 128, 40, 1 << 16).unwrap();
        let t0 = Instant::now();
        let tc = PerasTelescopeCert::prove(&pc, &p, round, point, &votes).unwrap();
        let pt = t0.elapsed();
        let t0 = Instant::now();
        tc.verify(&pc, &p).unwrap();
        println!(
            "| Telescope, hash-KES votes (u {}, prove {pt:.1?}) | more than {n_f} of {n} voted, 2^-128 | {} | {:.1?} |",
            p.u,
            tc.encoded_len(),
            t0.elapsed()
        );
        let shorts: Vec<_> = votes.iter().map(vote::ShortVote::from).collect();
        let sc = PerasTelescopeCert::prove_short(&pc, &p, round, point, &shorts).unwrap();
        let t0 = Instant::now();
        sc.verify_short(&pc, &book, &p).unwrap();
        println!(
            "| Telescope, hash-KES short votes | more than {n_f} of {n} voted, 2^-128 | {} | {:.1?} |",
            sc.encoded_len(),
            t0.elapsed()
        );
    }
}
