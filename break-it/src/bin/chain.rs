//! Writes the chain that `site/break` attacks. The seeds are fixed, so the
//! blocks always come out the same. The certificates in the genesis don't:
//! the cold keys sign them with fresh randomness.
//!
//!     cargo run --release --bin chain -- chain.bin

use tesseract::block::Registration;
use tesseract::forge::Forger;
use tesseract::genesis::{pool_seed, Genesis};
use tesseract::hash::h;
use tesseract::wire;
use tesseract_break_it::{params, ERA_SLOTS, POOLS, SEED_BASE};

const PEOPLE: [&str; 6] = ["Ana", "Ben", "Cleo", "Dev", "Ema", "Finn"];

fn main() {
    let Some(out) = std::env::args_os().nth(1) else {
        eprintln!("usage: chain <file>");
        std::process::exit(2);
    };
    let params = params();
    let mut forgers: Vec<Forger> = (0..POOLS)
        .map(|i| Forger::new(&pool_seed(SEED_BASE, i), &params))
        .collect();
    let mut genesis = Genesis {
        params: params.clone(),
        nonce: h("tesseract/break-it/nonce", &[]),
        pools: Vec::new(),
    };
    for f in &mut forgers {
        let mut pool = f.genesis_pool(100);
        // The chain ends inside epoch 0.
        pool.registrations.push(Registration::Commitment {
            pool: f.pool_id(),
            epoch: 0,
            commitment: f.prepare_commitment(0, params.slots_per_epoch),
        });
        genesis.pools.push(pool);
    }
    let mut ledger = genesis.ledger().expect("the genesis is valid");
    let bytes = genesis.encode().expect("the genesis encodes");
    let mut file = (bytes.len() as u32).to_le_bytes().to_vec();
    file.extend(bytes);
    let mut count = 0;
    for slot in 1..3 * ERA_SLOTS {
        let leads = |f: &&mut Forger| f.check_leader(&mut ledger.clone(), slot).is_some();
        let Some(forger) = forgers.iter_mut().find(leads) else {
            continue;
        };
        let (from, to) = (count % 6, (count + 1 + count / 6 % 5) % 6);
        let payment = format!(
            "{} pays {} {} ada",
            PEOPLE[from],
            PEOPLE[to],
            5 + count * 37 % 95
        );
        let block = forger
            .forge_block_with_payload(&mut ledger, slot, Vec::new(), payment.as_bytes())
            .expect("the leader forges");
        ledger.apply_block(&block).expect("an honest block applies");
        let bytes = wire::encode_block(&block);
        file.extend((bytes.len() as u32).to_le_bytes());
        file.extend(bytes);
        count += 1;
    }
    std::fs::write(&out, &file).expect("the chain can be written");
    println!("{count} blocks, {} bytes", file.len());
}
