//! Simulate several epochs of honest block production and validation.
//!
//!     cargo run --release --bin sim -- [pools] [epochs]
//!
//! The simulators do not rotate block-KES keys, so a run is bounded by
//! one key's lifetime (issue #351): at `Params::small()` that is
//! 64 periods x 300 slots = 19,200 slots, exactly 8 epochs, and a
//! longer request is refused up front rather than simulated in part.

use std::time::Instant;

use tesseract::forge::Forger;
use tesseract::genesis::pool_seed;
use tesseract::ledger::Ledger;
use tesseract::params::Params;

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
    // Strict positionals (issue #210): the old `filter_map(parse().ok())`
    // dropped a malformed argument and shifted the rest — `sim abc 6`
    // ran 6 pools for the default epochs — and ignored extras.
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.len() > 2 {
        eprintln!(
            "expected at most [pools] [epochs], got {} arguments: {}",
            raw.len(),
            raw.join(" ")
        );
        std::process::exit(2);
    }
    let args: Vec<u64> = raw
        .iter()
        .zip(["pools", "epochs"])
        .map(|(a, name)| {
            a.parse().unwrap_or_else(|_| {
                eprintln!("{name}={a} — expected a non-negative integer");
                std::process::exit(2);
            })
        })
        .collect();
    let n_pools = *args.first().unwrap_or(&8) as usize;
    let epochs = *args.get(1).unwrap_or(&6);
    if n_pools == 0 || epochs == 0 {
        eprintln!("pools={n_pools} epochs={epochs} — both must be at least 1");
        std::process::exit(2);
    }

    check_representable(
        "pools",
        n_pools,
        std::mem::size_of::<Forger>().max(std::mem::size_of::<(usize, [u8; 32])>()),
    );
    let params = Params::small();
    // Issue #253: 2^59 epochs wrapped `epochs * 2400` to 0 and printed
    // a zero-slot report with NaN rates, exit 0. Representability only.
    let Some(slots) = epochs.checked_mul(params.slots_per_epoch) else {
        eprintln!(
            "epochs={epochs} — epochs * {} slots does not fit u64",
            params.slots_per_epoch
        );
        std::process::exit(2);
    };
    // Issue #351: keys start at period 0 and never rotate here, so
    // past one lifetime no block can be forged — the old run panicked
    // unwrapping the first post-expiry forge. Refuse before any setup;
    // a lifetime past u64 (None) bounds nothing representable.
    if let Some(lifetime) = params.kes_key_lifetime_slots() {
        if slots > lifetime {
            eprintln!(
                "epochs={epochs} ({slots} slots) — the simulators do not rotate \
                 block-KES keys, and one key covers {lifetime} slots \
                 ({} periods x {} slots)",
                params.max_kes_periods, params.slots_per_kes_period
            );
            std::process::exit(2);
        }
    }
    let mut ledger = Ledger::new(params.clone(), [7; 32]);
    let mut pools: Vec<Forger> = (0..n_pools)
        .map(|i| Forger::new(&pool_seed(1, i), &params))
        .collect();
    // Uneven stake: pool i holds (i + 1) units.
    for (i, p) in pools.iter_mut().enumerate() {
        p.register(&mut ledger, (i + 1) as u64).unwrap();
        p.commit(&mut ledger, 0, None).unwrap();
        p.commit(&mut ledger, 1, None).unwrap();
    }

    let mut produced = vec![0u64; n_pools];
    let (mut battles, mut max_size, mut verify_time) = (0u64, 0usize, 0f64);
    let start = Instant::now();
    for slot in 0..slots {
        // At the start of each epoch, every pool commits for two epochs ahead.
        if params.slot_in_epoch(slot) == 0 {
            let e = params.epoch_of(slot);
            for p in pools.iter_mut() {
                p.commit(&mut ledger, e + 2, Some(slot)).unwrap();
            }
        }
        let leaders: Vec<(usize, [u8; 32])> = pools
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.check_leader(&mut ledger, slot).map(|o| (i, o)))
            .collect();
        if leaders.len() > 1 {
            battles += 1;
        }
        // Slot battle: lowest leader output wins (all nodes agree on this rule).
        if let Some(&(winner, _)) = leaders.iter().min_by_key(|(_, o)| *o) {
            let hd = pools[winner]
                .forge(&mut ledger, slot, &slot.to_le_bytes())
                .unwrap();
            max_size = max_size.max(hd.size());
            let t = Instant::now();
            ledger.apply(&hd).expect("honest block rejected");
            verify_time += t.elapsed().as_secs_f64();
            produced[winner] += 1;
        }
    }

    let total: u64 = produced.iter().sum();
    let total_stake: u64 = (1..=n_pools as u64).sum();
    println!(
        "Tesseract simulation: {n_pools} pools, {epochs} epochs, {slots} slots, f = {}/{}",
        params.active_slot_coeff.0, params.active_slot_coeff.1
    );
    println!(
        "blocks: {total} ({:.3} per slot), slot battles: {battles}",
        total as f64 / slots as f64
    );
    println!(
        "largest header: {max_size} bytes; mean header validation: {:.3} ms",
        1e3 * verify_time / total as f64
    );
    println!("wall time: {:.2} s\n", start.elapsed().as_secs_f64());
    println!("pool  stake share  block share");
    for (i, b) in produced.iter().enumerate() {
        println!(
            "{i:>4}  {:>10.1}%  {:>10.1}%",
            100.0 * (i + 1) as f64 / total_stake as f64,
            100.0 * *b as f64 / total.max(1) as f64
        );
    }
}
