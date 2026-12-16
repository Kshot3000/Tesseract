//! Vote-certificate sizes and costs (docs/vote-aggregation.md, SPEC §9).
//!
//!     cargo run --release --example certs
//!
//! Part 1 chooses parameters at 128-bit soundness and 2^-40 honest failure
//! (exact binomial tails for the lottery, the branching-process model for
//! Telescope) and runs the real Telescope search over seat ids for 20 rounds
//! to measure chain repeats, so certificate bytes are measured, not modelled.
//! Part 2 builds a real 500-seat committee and proves and verifies each
//! certificate, including Telescope over short votes with period anchors.
use std::time::Instant;
use tesseract::hashkes::HashKesSecret;
use tesseract::vote::*;

fn main() {
    // Strict CLI (issue #249): any argument used to be ignored, so a
    // typo'd or misremembered flag still produced this bench's numbers.
    if let Some(a) = tesseract::cli::args().into_iter().next() {
        eprintln!("unknown argument {a} — certs takes no arguments");
        std::process::exit(2);
    }
    // Rounds per KES period 2^10, 2^6 periods: a vote key lasts 65,536 rounds.
    let (rounds, periods) = (1024u64, 64u32);
    let (vote, short, anchor) = {
        let mut k = HashKesSecret::generate(&[1; 32], periods, rounds);
        let c = Committee {
            keys: vec![k.public_key()],
            max_periods: periods,
            rounds_per_period: rounds,
            scheme_id: 3,
        };
        let v = cast(&mut k, &c, 0, 0, &[0; 32]).unwrap();
        let a = anchor_for(&mut k, &c, 0).unwrap();
        (
            v.encoded_len(),
            ShortVote::from(&v).encoded_len(),
            a.encoded_len(),
        )
    };
    println!("vote size (hash KES, {rounds} rounds/period x {periods} periods): {vote} B");
    println!("short vote (slot half only): {short} B; period anchor, once per seat per period: {anchor} B\n");

    println!(
        "committee 500, 128-bit soundness, honest failure <= 2^-40, at most 2^16 attempts/starts"
    );
    println!("| n_p | n_f | full quorum (n_p votes) B | lottery: votes | lottery B | telescope: chain u | starts | distinct votes (mean of 20) | telescope B | telescope, short votes B | prover hashes (mean) |");
    println!("|---|---|---|---|---|---|---|---|---|---|---|");
    for (np, nf) in [
        (475, 250),
        (450, 250),
        (450, 300),
        (450, 350),
        (425, 300),
        (400, 250),
        (375, 125),
    ] {
        let l = choose_params(np, nf, 128, 40, 1 << 16).unwrap();
        let t = choose_telescope(np, nf, 128, 40, 1 << 16).unwrap();
        let seats: Vec<u32> = (0..np as u32).collect();
        let (mut distinct, mut work, mut ok) = (0usize, 0u64, 0usize);
        for r in 0..20u64 {
            let (res, w) = telescope_search(&t, r, &[7; 32], &seats);
            work += w;
            if let Some((_, mut chain)) = res {
                chain.sort_unstable();
                chain.dedup();
                distinct += chain.len();
                ok += 1;
            }
        }
        let d = distinct as f64 / ok as f64;
        let base = 4.0 + 2.0 * t.u as f64;
        println!(
            "| {np} | {nf} | {} | {} | {} | {} | {} | {:.0} | {:.0} | {:.0} | {:.0} |",
            np * vote,
            l.u,
            4 + l.u * vote,
            t.u,
            t.starts,
            d,
            base + d * vote as f64,
            base + d * short as f64,
            work as f64 / 20.0
        );
    }

    // Real run: 500 seats, 450 vote, assure more than 300 valid votes.
    let n = 500usize;
    let t0 = Instant::now();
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
    println!("\nkeygen {n} seats: {:?}", t0.elapsed());
    let b = [7u8; 32];
    let t0 = Instant::now();
    let votes: Vec<Vote> = (0..450)
        .map(|i| cast(&mut keys[i], &c, i as u32, 0, &b).unwrap())
        .collect();
    println!(
        "cast 450 votes (incl. first bottom-tree build each): {:?}",
        t0.elapsed()
    );

    let p = choose_params(450, 300, 128, 40, 1 << 16).unwrap();
    let t0 = Instant::now();
    let cert = prove(&p, 0, &b, &votes).unwrap();
    let pt = t0.elapsed();
    let t0 = Instant::now();
    assert!(verify_alba(&c, &p, 0, &b, &cert));
    println!(
        "lottery:   u={} size={} B prove={pt:?} (attempt {}) verify={:?}",
        p.u,
        cert.encoded_len(),
        cert.attempt,
        t0.elapsed()
    );

    let tp = choose_telescope(450, 300, 128, 40, 1 << 16).unwrap();
    let t0 = Instant::now();
    let tc = prove_telescope(&tp, 0, &b, &votes).unwrap();
    let pt = t0.elapsed();
    let t0 = Instant::now();
    assert!(verify_telescope(&c, &tp, 0, &b, &tc));
    println!(
        "telescope: u={} distinct votes={} size={} B prove={pt:?} (start {}) verify={:?}",
        tp.u,
        tc.votes.len(),
        tc.encoded_len(),
        tc.start,
        t0.elapsed()
    );

    // Short votes: every seat registers its period-0 anchor once.
    let mut book = AnchorBook::default();
    let anchors: Vec<_> = (0..n)
        .map(|i| anchor_for(&mut keys[i], &c, 0).unwrap())
        .collect();
    let t0 = Instant::now();
    for (i, a) in anchors.into_iter().enumerate() {
        book.register(&c, i as u32, a).unwrap();
    }
    println!(
        "register {n} anchors: {:?} ({} B each, {} B for the committee per period)",
        t0.elapsed(),
        anchor,
        n * anchor
    );
    let shorts: Vec<ShortVote> = votes.iter().map(ShortVote::from).collect();
    let t0 = Instant::now();
    let sc = prove_telescope(&tp, 0, &b, &shorts).unwrap();
    let pt = t0.elapsed();
    let t0 = Instant::now();
    assert!(verify_telescope_short(&c, &book, &tp, 0, &b, &sc));
    println!(
        "telescope, short votes: distinct votes={} size={} B prove={pt:?} verify={:?}",
        sc.votes.len(),
        sc.encoded_len(),
        t0.elapsed()
    );
    let saved = tc.encoded_len() - sc.encoded_len();
    println!(
        "saved per certificate: {saved} B; anchors pay for themselves after {:.1} certificates per period seen by the same verifier",
        (n * anchor) as f64 / saved as f64
    );

    let full = FullCert {
        votes: votes[..375].to_vec(),
    };
    let t0 = Instant::now();
    assert!(verify_full(&c, 0, &b, 375, &full));
    println!(
        "full cert (375 votes): size={} B verify={:?}",
        full.encoded_len(),
        t0.elapsed()
    );
}
