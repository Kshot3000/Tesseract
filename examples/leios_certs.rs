//! PQ Leios certificate cost at Leios committee scales (issue #515, board #514).
//!
//!     cargo run --release --example leios_certs -- 900
//!
//! One committee scale per invocation. Measures the hash-based certificate
//! machinery of `src/vote.rs` — the unaggregated full-vote baseline, the ALBA
//! lottery, Telescope, Telescope short votes with period anchors, and
//! descendant support — at the committee scales the Leios design reports
//! (CIP-164 Table 7: N_c = 900 seats at tau = 0.75; technical report 1's
//! k = 500 floor; simulation-observed 448 and 208), at quorum, using the
//! head-count proxy for Leios's stake-weighted threshold.
//!
//! Every timing and size printed is measured on the machine this runs on,
//! single-threaded. The BLS comparison point is NOT measured here — the
//! crate carries no BLS code — it is Cited in
//! `bench/results/leios-cert-scales.md`. No GPU-assisted vote-verification
//! path exists in the crate; the GPU probes (`bench/gpu-merkle`,
//! `bench/gpu-wots/`) cover other structures.
use std::time::Instant;
use tesseract::hashkes::HashKesSecret;
use tesseract::vote::*;

/// KES parameters of the existing certificate bench (`examples/certs.rs`):
/// a vote key lasts 1024 rounds x 64 periods = 65,536 rounds.
const ROUNDS: u64 = 1024;
const PERIODS: u32 = 64;
/// Security targets of `bench/results/vote-cert.md`, kept for comparability.
const SEC_BITS: u32 = 128;
const REL_BITS: u32 = 40;
const R_CAP: u32 = 1 << 16;

fn die(msg: &str) -> ! {
    eprintln!("leios_certs: {msg}");
    std::process::exit(2)
}

fn main() {
    // Strict CLI (issue #249 pattern): exactly one argument, the committee
    // size. A typo'd flag must not silently produce this bench's numbers.
    let args = tesseract::cli::args();
    let n: usize = match args.as_slice() {
        [a] => match a.parse() {
            Ok(v) if v >= 8 => v,
            _ => die(&format!("committee size must be a number >= 8, got {a}")),
        },
        _ => die("usage: leios_certs <committee-size>   (one scale per run, e.g. 900)"),
    };

    // Leios quorum: tau = 0.75 (CIP-164 Table 7) as a head-count proxy for
    // the stake-weighted threshold. A certificate proves *more than n_f*
    // valid votes exist (docs/vote-aggregation.md, "What a certificate
    // proves"), so n_f = quorum - 1 is the exact-quorum configuration.
    let q = n * 3 / 4;
    let nf = q - 1;
    println!(
        "leios_certs: committee N_c = {n}, quorum = {q} (tau = 0.75 head-count proxy), n_p = {n}, n_f = {nf}"
    );
    println!(
        "security targets: soundness <= 2^-{SEC_BITS}, honest failure <= 2^-{REL_BITS}, attempts/starts cap {R_CAP}"
    );

    // Vote and anchor sizes on this machine, re-measured (not copied from
    // vote-cert.md, which was produced on a different tree).
    let (vote, short, anchor) = {
        let mut k = HashKesSecret::generate(&[1; 32], PERIODS, ROUNDS);
        let c = Committee {
            keys: vec![k.public_key()],
            max_periods: PERIODS,
            rounds_per_period: ROUNDS,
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
    println!("vote size (hash KES, {ROUNDS} rounds/period x {PERIODS} periods): {vote} B");
    println!(
        "short vote (slot half only): {short} B; period anchor, once per seat per period: {anchor} B\n"
    );

    // The committee: n seats, deterministic seeds (same pattern as
    // examples/certs.rs — a bench, not a key ceremony).
    let t0 = Instant::now();
    let mut keys: Vec<HashKesSecret> = (0..n)
        .map(|i| {
            let mut s = [0u8; 32];
            s[..8].copy_from_slice(&(i as u64).to_le_bytes());
            HashKesSecret::generate(&s, PERIODS, ROUNDS)
        })
        .collect();
    println!("keygen {n} seats: {:?}", t0.elapsed());
    let c = Committee {
        keys: keys.iter().map(|k| k.public_key()).collect(),
        max_periods: PERIODS,
        rounds_per_period: ROUNDS,
        scheme_id: 3,
    };

    // The full committee votes on the target block, one vote per seat.
    let b = [7u8; 32];
    let t0 = Instant::now();
    let votes: Vec<Vote> = (0..n)
        .map(|i| cast(&mut keys[i], &c, i as u32, 0, &b).unwrap())
        .collect();
    println!(
        "cast {n} votes on target (incl. first bottom-tree build each): {:?}",
        t0.elapsed()
    );

    // Unaggregated baseline at quorum: the votes themselves on the wire.
    let full = FullCert {
        votes: votes[..q].to_vec(),
    };
    let t0 = Instant::now();
    assert!(verify_full(&c, 0, &b, q, &full));
    println!(
        "full cert ({q} votes): size={} B verify={:?}",
        full.encoded_len(),
        t0.elapsed()
    );

    // ALBA lottery at quorum.
    match choose_params(n, nf, SEC_BITS, REL_BITS, R_CAP) {
        None => println!(
            "lottery: INFEASIBLE at soundness 2^-{SEC_BITS}, failure 2^-{REL_BITS}, cap {R_CAP}"
        ),
        Some(p) => {
            let t0 = Instant::now();
            let cert = prove(&p, 0, &b, &votes)
                .unwrap_or_else(|| die("lottery prove failed on honest votes (modeled <= 2^-40)"));
            let pt = t0.elapsed();
            let t0 = Instant::now();
            assert!(verify_alba(&c, &p, 0, &b, &cert));
            println!(
                "lottery: u={} size={} B prove={pt:?} (attempt {}) verify={:?}",
                p.u,
                cert.encoded_len(),
                cert.attempt,
                t0.elapsed()
            );
        }
    }

    // Telescope at quorum.
    let tp = choose_telescope(n, nf, SEC_BITS, REL_BITS, R_CAP)
        .unwrap_or_else(|| die("telescope params infeasible at this scale"));
    let t0 = Instant::now();
    let tc = prove_telescope(&tp, 0, &b, &votes)
        .unwrap_or_else(|| die("telescope prove failed on honest votes"));
    let pt = t0.elapsed();
    let t0 = Instant::now();
    assert!(verify_telescope(&c, &tp, 0, &b, &tc));
    println!(
        "telescope: u={} starts={} distinct votes={} size={} B prove={pt:?} (start {}) verify={:?}",
        tp.u,
        tp.starts,
        tc.votes.len(),
        tc.encoded_len(),
        tc.start,
        t0.elapsed()
    );

    // Telescope, short votes: every seat registers its period-0 anchor once.
    let anchors: Vec<_> = (0..n)
        .map(|i| anchor_for(&mut keys[i], &c, 0).unwrap())
        .collect();
    let mut book = AnchorBook::default();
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
    let sc = prove_telescope(&tp, 0, &b, &shorts)
        .unwrap_or_else(|| die("telescope-short prove failed on honest votes"));
    let pt = t0.elapsed();
    let t0 = Instant::now();
    assert!(verify_telescope_short(&c, &book, &tp, 0, &b, &sc));
    println!(
        "telescope, short votes: distinct votes={} size={} B prove={pt:?} verify={:?}",
        sc.votes.len(),
        sc.encoded_len(),
        t0.elapsed()
    );
    let saved = tc.encoded_len() as i64 - sc.encoded_len() as i64;
    println!(
        "saved per certificate: {saved} B; anchors pay for themselves after {:.1} certificates per period seen by the same verifier",
        (n * anchor) as f64 / saved as f64
    );

    // Descendant support: the full committee votes on a descendant of the
    // target (GRANDPA's rule carried into the certificate); the verifier's
    // `descends` answers from its own block store. Here the descendant is
    // fixed by construction, so the closure is the store's answer. The vote
    // is cast in round 1: a one-time key signs once per round regardless of
    // block (src/vote.rs `one_vote_per_round_per_key`), and round 0 is
    // already spent on the target.
    let d = [8u8; 32];
    let t0 = Instant::now();
    let votes_d: Vec<Vote> = (0..n)
        .map(|i| cast(&mut keys[i], &c, i as u32, 1, &d).unwrap())
        .collect();
    println!(
        "cast {n} votes on descendant, round 1 (incl. first bottom-tree build each): {:?}",
        t0.elapsed()
    );
    let supports: Vec<Support> = votes_d
        .iter()
        .map(|v| Support {
            block: d,
            vote: v.clone(),
        })
        .collect();
    let t0 = Instant::now();
    let sup = prove_telescope(&tp, 1, &b, &supports)
        .unwrap_or_else(|| die("descendant-support prove failed on honest votes"));
    let pt = t0.elapsed();
    let t0 = Instant::now();
    assert!(verify_telescope_support(&c, &tp, 1, &b, &sup, |t, x| *x
        == *t
        || *x == d));
    println!(
        "descendant support: u={} distinct votes={} size={} B prove={:?} verify={:?}",
        tp.u,
        sup.votes.len(),
        sup.encoded_len(),
        pt,
        t0.elapsed()
    );

    println!(
        "\ndone: N_c = {n}, quorum = {q} — every number above measured on this machine, single-threaded"
    );
}
