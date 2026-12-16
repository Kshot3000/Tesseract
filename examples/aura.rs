//! Post-quantum AURA block seals for Midnight (`src/aura.rs`): header
//! sizes, seal and verify times, and key lifetimes at 6-second slots.
//!
//!     cargo run --release --example aura
//!
//! Every hash-KES header is sealed and checked with the real code. The
//! classical and ML-DSA-44 rows put a seal of the published signature size
//! (64 B for sr25519 or Ed25519, 2,420 B for ML-DSA-44) in the same header:
//! only the length matters for transport.
use std::time::{Duration, Instant};

use tesseract::aura::{self, AuraChainState, AuraConfig, AURA_ENGINE_ID};
use tesseract::grandpa::{DigestItem, SubstrateHeader};
use tesseract::hashkes::HashKesSecret;
use tesseract::profile::{demo_chain, vote_key_seed, Protocol};

const TURNS: u64 = 1024;
const PERIODS: u32 = 64;
const SLOT_SECS: f64 = 6.0;
const MLDSA44_SIG: usize = 2420;

fn header(parent: &SubstrateHeader, slot: u64) -> SubstrateHeader {
    SubstrateHeader {
        parent_hash: parent.hash(),
        number: parent.number + 1,
        state_root: [slot as u8; 32],
        extrinsics_root: [7; 32],
        digest: vec![DigestItem::PreRuntime(
            AURA_ENGINE_ID,
            slot.to_le_bytes().to_vec(),
        )],
    }
}

fn with_seal(parent: &SubstrateHeader, slot: u64, len: usize) -> usize {
    let mut h = header(parent, slot);
    h.digest
        .push(DigestItem::Seal(AURA_ENGINE_ID, vec![0xa5; len]));
    h.encode().len()
}

fn us(d: Duration, n: u32) -> f64 {
    d.as_secs_f64() * 1e6 / f64::from(n)
}

fn main() {
    // Strict CLI (issue #249): any argument used to be ignored, so a
    // typo'd or misremembered flag still produced this bench's numbers.
    if let Some(a) = tesseract::cli::args().into_iter().next() {
        eprintln!("unknown argument {a} — aura takes no arguments");
        std::process::exit(2);
    }
    let chain = demo_chain("midnight");
    let genesis = SubstrateHeader {
        parent_hash: [0; 32],
        number: 1_000_000,
        state_root: [1; 32],
        extrinsics_root: [2; 32],
        digest: vec![],
    };
    println!("hash-KES AURA keys: {TURNS} turns/period x {PERIODS} periods, {SLOT_SECS} s slots\n");

    // Keygen and evolution, for one authority.
    let seed = vote_key_seed(&[9; 32], &chain, Protocol::MidnightAura, 0);
    let t = Instant::now();
    let mut key = HashKesSecret::generate(&seed, PERIODS, TURNS);
    let keygen = t.elapsed();
    let t = Instant::now();
    key.evolve_to(1);
    let evolve = t.elapsed();
    let t = Instant::now();
    key.sign(0, b"warm");
    let tree = t.elapsed();
    println!(
        "keygen {:.1} ms; evolve {:.2} ms; first signature of a period builds its {TURNS}-leaf tree: {:.0} ms (once per period, can run ahead of the turn)",
        keygen.as_secs_f64() * 1e3,
        evolve.as_secs_f64() * 1e3,
        tree.as_secs_f64() * 1e3
    );

    // Sizes and times with n = 4 sealed headers (the sizes do not depend on
    // n; the timing loop reuses one chain state).
    let n = 4usize;
    let mut keys: Vec<HashKesSecret> = (0..n)
        .map(|i| {
            HashKesSecret::generate(
                &vote_key_seed(&[i as u8 + 1; 32], &chain, Protocol::MidnightAura, 0),
                PERIODS,
                TURNS,
            )
        })
        .collect();
    let cfg = AuraConfig {
        chain,
        authorities: keys.iter().map(HashKesSecret::public_key).collect(),
        first_slot: 0,
        turns_per_period: TURNS,
        max_periods: PERIODS,
        allowed_drift: 0,
    };
    let mut st = AuraChainState::default();
    let mut tip = genesis.clone();
    let reps = 200u32;
    let (mut sign_full, mut sign_short) = (Duration::ZERO, Duration::ZERO);
    let (mut ver_full, mut ver_short) = (Duration::ZERO, Duration::ZERO);
    let (mut full_len, mut short_len) = (0, 0);
    let mut slot = 0u64;
    let (mut nf, mut ns) = (0u32, 0u32);
    while ns < reps {
        let a = cfg.author_of(slot).unwrap();
        let anchored = st.anchored_for(&cfg, slot);
        let t = Instant::now();
        let h = aura::seal(&cfg, header(&tip, slot), &mut keys[a], anchored).unwrap();
        let s = t.elapsed();
        let t = Instant::now();
        st.check_header(&cfg, &h, slot).unwrap();
        let v = t.elapsed();
        if anchored {
            sign_short += s;
            ver_short += v;
            short_len = h.encode().len();
            ns += 1;
        } else {
            sign_full += s;
            ver_full += v;
            full_len = h.encode().len();
            nf += 1;
        }
        tip = h;
        slot += 1;
    }
    let classical = with_seal(&genesis, 9, 64);
    let mldsa = with_seal(&genesis, 9, MLDSA44_SIG);
    let avg = short_len as f64 + (full_len - short_len) as f64 / TURNS as f64;
    println!("\n| header seal | header B | seal and check |");
    println!("|---|---|---|");
    println!("| sr25519 / Ed25519 today (64 B, arithmetic) | {classical} | |");
    println!("| ML-DSA-44 (2,420 B, arithmetic) | {mldsa} | |");
    println!(
        "| hash-KES full: an author's first block of a period on a branch (measured) | {full_len} | sign {:.0} ms with the tree build, check {:.0} µs |",
        us(sign_full, nf) / 1e3,
        us(ver_full, nf)
    );
    println!(
        "| hash-KES short: every other block (measured) | {short_len} | sign {:.0} µs, check {:.0} µs |",
        us(sign_short, ns),
        us(ver_short, ns)
    );
    println!("| hash-KES average, one full per {TURNS} of an author's blocks | {avg:.0} | |");

    // One block per slot; each author seals one full header per period,
    // so the chain carries 86,400 / (TURNS * SLOT_SECS) full seals a day
    // whatever the number of authorities.
    let blocks_per_day = 86_400.0 / SLOT_SECS;
    let fulls_per_day = 86_400.0 / (TURNS as f64 * SLOT_SECS);
    let extra = blocks_per_day * (short_len - classical) as f64
        + fulls_per_day * (full_len - short_len) as f64;
    println!(
        "\nheader bytes per day over sr25519 seals ({blocks_per_day:.0} blocks, {fulls_per_day:.1} full seals): hash-KES +{:.1} MB, ML-DSA-44 +{:.1} MB",
        extra / 1e6,
        blocks_per_day * (mldsa - classical) as f64 / 1e6
    );
    println!("\n| authorities | an author's turn every | KES period | key lifetime |");
    println!("|---|---|---|---|");
    for n in [10u64, 30, 100] {
        let period_s = TURNS as f64 * n as f64 * SLOT_SECS;
        println!(
            "| {n} | {:.0} s | {:.1} h | {:.0} days |",
            n as f64 * SLOT_SECS,
            period_s / 3600.0,
            period_s * f64::from(PERIODS) / 86_400.0,
        );
    }
}
