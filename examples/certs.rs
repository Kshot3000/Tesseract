//! Vote-certificate sizes and costs (docs/vote-aggregation.md, SPEC §9).
//!
//!     cargo run --release --example certs
//!
//! Part 1 chooses lottery parameters for committee shapes at 128-bit
//! soundness (exact binomial tails, no simulation). Part 2 builds a real
//! 500-seat committee and measures a full and a lottery certificate.
use std::time::Instant;
use tesseract::hashkes::HashKesSecret;
use tesseract::vote::*;

fn main() {
    // Rounds per KES period 2^10, 2^6 periods: a vote key lasts 65,536 rounds.
    let (rounds, periods) = (1024u64, 64u32);
    let probe = {
        let mut k = HashKesSecret::generate(&[1; 32], periods, rounds);
        let c = Committee {
            keys: vec![k.public_key()],
            max_periods: periods,
            rounds_per_period: rounds,
            scheme_id: 3,
        };
        cast(&mut k, &c, 0, 0, &[0; 32]).unwrap().encoded_len()
    };
    println!("vote size (hash KES, {rounds} rounds/period x {periods} periods): {probe} B\n");

    println!("committee 500, 128-bit soundness, honest-failure <= 2^-40, r_max <= 2^16");
    println!("| n_p (honest prover) | n_f (assured >) | u | r_max | p | cert B | vs full quorum |");
    println!("|---|---|---|---|---|---|---|");
    for (np, nf) in [
        (475, 250),
        (450, 250),
        (450, 300),
        (450, 350),
        (425, 300),
        (400, 250),
        (375, 125),
    ] {
        match choose_params(np, nf, 128, 40, 1 << 16) {
            Some(p) => println!(
                "| {np} | {nf} | {} | {} | {:.4} | {} | {:.1}x |",
                p.u,
                p.r_max,
                p.p(),
                4 + p.u * probe,
                (np * probe) as f64 / (4 + p.u * probe) as f64
            ),
            None => println!("| {np} | {nf} | infeasible | | | | |"),
        }
    }

    // Real run: 500 seats, 450 vote, assure > 300.
    let n = 500usize;
    let t = Instant::now();
    let mut keys: Vec<HashKesSecret> = (0..n)
        .map(|i| {
            let mut s = [0u8; 32];
            s[..8].copy_from_slice(&(i as u64).to_le_bytes());
            HashKesSecret::generate(&s, periods, rounds)
        })
        .collect();
    let c = Committee {
        keys: keys.iter().map(|k| k.public_key()).collect(),
        max_periods: periods,
        rounds_per_period: rounds,
        scheme_id: 3,
    };
    println!("\nkeygen {n} seats: {:?}", t.elapsed());
    let b = [7u8; 32];
    let t = Instant::now();
    let votes: Vec<Vote> = (0..450)
        .map(|i| cast(&mut keys[i], &c, i as u32, 0, &b).unwrap())
        .collect();
    println!(
        "cast 450 votes (incl. first bottom-tree build each): {:?}",
        t.elapsed()
    );
    let p = choose_params(450, 300, 128, 40, 1 << 16).unwrap();
    let t = Instant::now();
    let cert = prove(&p, 0, &b, &votes).unwrap();
    println!("prove: {:?} (attempt {})", t.elapsed(), cert.attempt);
    let t = Instant::now();
    assert!(verify_alba(&c, &p, 0, &b, &cert));
    println!(
        "lottery cert: u={} size={} B verify={:?}",
        p.u,
        cert.encoded_len(),
        t.elapsed()
    );
    let full = FullCert {
        votes: votes[..375].to_vec(),
    };
    let t = Instant::now();
    assert!(verify_full(&c, 0, &b, 375, &full));
    println!(
        "full cert (375 votes): size={} B verify={:?}",
        full.encoded_len(),
        t.elapsed()
    );
}
