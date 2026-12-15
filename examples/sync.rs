//! Header sync throughput at Cardano mainnet parameters (SPEC §7c):
//! applying a run of blocks in order, one core, against applying it with
//! the leader-proof and signature checks pre-run on several threads.
//!
//!     cargo run --release --example sync                  # anchored hash KES
//!     cargo run --release --example sync -- kes=hash      # full hash KES
//!     cargo run --release --example sync -- blocks=2000 pools=2 threads=1,2,4
//!
//! Setup (not timed) forges an honest chain inside the first KES period
//! of epoch 0, so each pool builds one bottom tree (~15 s).

use std::time::Instant;

use tesseract::block::Block;
use tesseract::forge::Forger;
use tesseract::ledger::Ledger;
use tesseract::params::{KesScheme, Params};

/// Strict `key=value` parsing (issue #249, the #210 rules): unknown,
/// duplicate, shapeless or empty arguments exit 2 before any work,
/// instead of being ignored or shadowed first-wins. `kes=hashh` used to
/// run the anchored bench and print publishable numbers for it.
fn parse_args() -> Vec<(String, String)> {
    const KEYS: [&str; 5] = ["kes", "blocks", "pools", "threads", "reps"];
    let mut out: Vec<(String, String)> = Vec::new();
    for a in std::env::args().skip(1) {
        let Some((k, v)) = a.split_once('=') else {
            eprintln!(
                "unknown argument {a} — expected key=value ({})",
                KEYS.join(", ")
            );
            std::process::exit(2);
        };
        if !KEYS.contains(&k) {
            eprintln!(
                "unknown argument {a} — expected key=value ({})",
                KEYS.join(", ")
            );
            std::process::exit(2);
        }
        if v.is_empty() {
            eprintln!("{a} — value must be non-empty");
            std::process::exit(2);
        }
        if out.iter().any(|(seen, _)| seen == k) {
            eprintln!("duplicate {k}= — give it once");
            std::process::exit(2);
        }
        out.push((k.to_string(), v.to_string()));
    }
    out
}

fn arg<'a>(name: &str, default: &'a str, args: &'a [(String, String)]) -> &'a str {
    args.iter()
        .find(|(k, _)| k == name)
        .map_or(default, |(_, v)| v.as_str())
}

/// A count that must name real work: malformed, fractional, negative or
/// zero values exit 2 (zero blocks divided by zero, zero reps reported
/// `f64::MAX` timings, malformed values panicked).
fn count(name: &str, v: &str) -> usize {
    match v.parse::<usize>() {
        Ok(n) if n >= 1 => n,
        _ => {
            eprintln!("{name}={v} — expected an integer of at least 1");
            std::process::exit(2);
        }
    }
}

/// One distinct seed per pool index (issue #257). The first 256 keep
/// their historical `[i + 90; 32]` seeds, so documented runs keep their
/// pool identities; the old expression overflow-panicked in debug at
/// i = 166 and repeated i = 0's seed at i = 256 in release. Later
/// indices encode the index itself, with two differing marker bytes so
/// the seed can never equal a historical uniform one.
fn pool_seed(i: usize) -> [u8; 32] {
    if i < 256 {
        return [(i as u8).wrapping_add(90); 32];
    }
    let mut seed = [0u8; 32];
    seed[..8].copy_from_slice(&(i as u64).to_le_bytes());
    seed[8] = 1;
    seed[9] = 2;
    seed
}

/// Issue #397: a well-formed count whose per-item `Vec` cannot exist
/// (a `Vec` holds at most `isize::MAX` bytes) used to panic with
/// capacity overflow, exit 101. Representability only, derived from
/// the element type the count sizes — no cap on merely large runs.
fn check_representable(name: &str, n: usize, elem: usize) {
    if elem > 0 && n > isize::MAX as usize / elem {
        eprintln!("{name}={n} — {n} items of {elem} bytes cannot fit a Vec");
        std::process::exit(2);
    }
}

fn main() {
    let args = parse_args();
    let kes = match arg("kes", "anchored", &args) {
        "hash" => KesScheme::HashWots,
        "anchored" => KesScheme::HashAnchored,
        other => {
            eprintln!("unknown kes={other} (hash, anchored)");
            std::process::exit(2);
        }
    };
    let n_blocks = count("blocks", arg("blocks", "2000", &args));
    let n_pools = count("pools", arg("pools", "2", &args));
    let threads: Vec<usize> = arg("threads", "1,2,4", &args)
        .split(',')
        .map(|t| count("threads", t))
        .collect();
    let reps = count("reps", arg("reps", "3", &args));

    let params = Params::cardano_mainnet_like().with_kes(kes);
    // Representability, not caps (issue #257): this bench forges inside
    // KES period 0 at slots 1..slots_per_kes_period, at most one block
    // per slot, so a larger request used to do all the setup work and
    // panic; and preverify cannot use more threads than there are
    // blocks, so a larger count would print a thread count that never
    // ran (`blocks=1 threads=1000000` claimed a million threads).
    if n_blocks as u128 >= params.slots_per_kes_period as u128 {
        eprintln!(
            "blocks={n_blocks} — KES period 0 holds at most {} blocks (slots 1..{})",
            params.slots_per_kes_period - 1,
            params.slots_per_kes_period
        );
        std::process::exit(2);
    }
    if let Some(&n) = threads.iter().find(|&&n| n > n_blocks) {
        eprintln!("threads={n} blocks={n_blocks} — no more threads than blocks can run");
        std::process::exit(2);
    }
    check_representable("pools", n_pools, std::mem::size_of::<Forger>());
    let mut genesis = Ledger::new(params.clone(), [42; 32]);
    let mut pools: Vec<Forger> = (0..n_pools)
        .map(|i| Forger::new(&pool_seed(i), &params))
        .collect();
    for p in pools.iter_mut() {
        p.register(&mut genesis, 100).unwrap();
        p.commit(&mut genesis, 0, None).unwrap();
        p.commit(&mut genesis, 1, None).unwrap();
    }
    let t = Instant::now();
    let mut state = genesis.clone();
    let mut blocks: Vec<Block> = Vec::new();
    let mut slot = 0;
    while blocks.len() < n_blocks {
        slot += 1;
        if slot >= params.slots_per_kes_period {
            // Reachable below the slot bound too: the leader lottery may
            // simply not elect that many blocks in period 0. A named
            // refusal with no report, not a panic (issue #257).
            eprintln!(
                "blocks={n_blocks} pools={n_pools} — the leader lottery elected only {} blocks in KES period 0",
                blocks.len()
            );
            std::process::exit(2);
        }
        let mut view = state.clone();
        let Some(i) = (0..n_pools).find(|&i| pools[i].check_leader(&mut view, slot).is_some())
        else {
            continue;
        };
        let b = pools[i].forge_block(&mut view, slot, vec![]).unwrap();
        state.apply_block(&b).unwrap();
        blocks.push(b);
    }
    let mean = blocks.iter().map(|b| b.header.size()).sum::<usize>() / blocks.len();
    println!(
        "{kes:?}, {} blocks from {n_pools} pools over {slot} slots, mean header {mean} B \
         (setup {:.1} s, not timed); {} cores available; best of {reps}",
        blocks.len(),
        t.elapsed().as_secs_f64(),
        std::thread::available_parallelism().map_or(0, |n| n.get()),
    );

    let best = |f: &mut dyn FnMut() -> f64| (0..reps).map(|_| f()).fold(f64::MAX, f64::min);
    let seq = best(&mut || {
        let mut s = genesis.clone();
        let t = Instant::now();
        for b in &blocks {
            s.apply_block(b).unwrap();
        }
        let secs = t.elapsed().as_secs_f64();
        assert_eq!(s.tip(), state.tip());
        secs
    });
    let rate = |secs: f64| blocks.len() as f64 / secs;
    println!(
        "{:<36} {:>9.1} ms  {:>8.0} headers/s  {:>6.1} µs/header",
        "in order, one core (apply_block)",
        seq * 1e3,
        rate(seq),
        seq * 1e6 / blocks.len() as f64
    );
    for &n in &threads {
        let pre = best(&mut || {
            let t = Instant::now();
            let c = genesis.preverify_blocks(&blocks, n);
            let secs = t.elapsed().as_secs_f64();
            assert_eq!(c.len(), blocks.len());
            secs
        });
        let cache = genesis.preverify_blocks(&blocks, n);
        let ordered = best(&mut || {
            let mut s = genesis.clone();
            let t = Instant::now();
            for b in &blocks {
                s.apply_block_with(b, &cache).unwrap();
            }
            t.elapsed().as_secs_f64()
        });
        println!(
            "  of which: pre-check {:.1} ms on {n} thread(s), in-order pass {:.1} ms",
            pre * 1e3,
            ordered * 1e3
        );
        let mut hits = 0;
        let par = best(&mut || {
            let mut s = genesis.clone();
            let t = Instant::now();
            hits = s.apply_blocks(&blocks, n).unwrap();
            let secs = t.elapsed().as_secs_f64();
            assert_eq!(s.tip(), state.tip());
            secs
        });
        println!(
            "{:<36} {:>9.1} ms  {:>8.0} headers/s  {:>6.1} µs/header  x{:.2}  (reused {hits}/{})",
            format!("pre-checked on {n} thread(s)"),
            par * 1e3,
            rate(par),
            par * 1e6 / blocks.len() as f64,
            seq / par,
            blocks.len()
        );
    }
}
