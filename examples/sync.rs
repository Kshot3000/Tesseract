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

fn arg<'a>(name: &str, default: &'a str, args: &'a [String]) -> String {
    args.iter()
        .find_map(|a| a.strip_prefix(&format!("{name}=")))
        .unwrap_or(default)
        .to_string()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let kes = match arg("kes", "anchored", &args).as_str() {
        "hash" => KesScheme::HashWots,
        _ => KesScheme::HashAnchored,
    };
    let n_blocks: usize = arg("blocks", "2000", &args).parse().unwrap();
    let n_pools: usize = arg("pools", "2", &args).parse().unwrap();
    let threads: Vec<usize> = arg("threads", "1,2,4", &args)
        .split(',')
        .map(|t| t.parse().unwrap())
        .collect();
    let reps: usize = arg("reps", "3", &args).parse().unwrap();

    let params = Params::cardano_mainnet_like().with_kes(kes);
    let mut genesis = Ledger::new(params.clone(), [42; 32]);
    let mut pools: Vec<Forger> = (0..n_pools)
        .map(|i| Forger::new(&[i as u8 + 90; 32], &params))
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
        assert!(slot < params.slots_per_kes_period, "stay in KES period 0");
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
