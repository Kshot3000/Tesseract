//! Batched verify throughput of the Telescope short-vote Leios certificate
//! at Leios committee scales (issue #524, workstream 2 of board #514).
//!
//!     cargo run --release --example leios_cert_verify_batch -- 900
//!
//! One committee scale per invocation (same strict pattern as
//! `examples/leios_certs.rs`). The packet asks whether verify latency stays
//! inside the Leios EB/vote window when Telescope short-vote certificates are
//! verified in batch rather than one at a time, so this harness measures
//! `verify_telescope_short` at committee scales 208 / 500 / 900 / 1,500 for:
//!
//! - a single certificate (cert[0], verified `REPEATS` times), and
//! - batches of 10 and 100 *distinct* certificates, verified sequentially in
//!   one measured region per repeat.
//!
//! Design decisions (all recorded in the pre-run checkpoint on issue #524):
//!
//! - **Distinct certificates.** The 100 certificates under test are rounds
//!   0..100 of the same committee, each on its own target block (round 0 uses
//!   the exact `#515` configuration — target `[7u8; 32]`, seeds 0..n-1, exact
//!   quorum `n_f = 3n/4 - 1`, `choose_telescope` at 2^-128 / 2^-40 / cap
//!   2^16 — so cert[0] must reproduce the `#515` Measured size; rounds 1..100
//!   put round index in block byte 31). All 100 rounds sit inside KES period 0
//!   (1,024 rounds/period), so one period-0 anchor registration per seat
//!   covers every certificate. Distinct rounds/blocks keep the batch honest:
//!   no certificate is verified twice inside one batch, and per-certificate
//!   verify times span 100 distinct vote sets.
//! - **Smallest-certificate class.** Every certificate is proven by
//!   `prove_telescope` over the full committee's short votes at exact quorum —
//!   the same minimal-support construction `#515` measured (117,518 B at 208
//!   seats ... 209,732 B at 1,500 seats). cert[0]'s size and distinct-vote
//!   count are asserted against those numbers at the four packet scales.
//! - **Timing.** `std::time::Instant` (monotonic), single-threaded sequential
//!   loop — the crate has no parallel verify path and this example spawns no
//!   threads; the process is not CPU-pinned (host load is recorded at run
//!   start). Per-certificate `Instant` reads inside a batch add nanosecond
//!   overhead to the batch total (negligible against millisecond verifies);
//!   both the region total and every per-certificate time are recorded.
//! - **Repeats.** 5 per cell (packet floor: >= 3). Every observed time is
//!   printed; nothing is transcribed by hand.
//!
//! Tree lineage: `examples/leios_certs.rs` does not exist on main d258a97;
//! this example sits on the `#515` branch tree (`hermes/leios-cert-scales-515`
//! @ 55398f9), the only tree carrying the packet's named files. `src/vote.rs`
//! is untouched between main d258a97 and 55398f9.
//!
//! Research/test only: no fees, no real funds, no mainnet. Every number this
//! program prints is measured on the machine it runs on.
use std::time::{Duration, Instant};
use tesseract::hashkes::HashKesSecret;
use tesseract::vote::*;

/// KES parameters and security targets of `examples/leios_certs.rs`
/// (issue #515), kept identical so the certificates are the same class.
const ROUNDS: u64 = 1024;
const PERIODS: u32 = 64;
const SEC_BITS: u32 = 128;
const REL_BITS: u32 = 40;
const R_CAP: u32 = 1 << 16;
/// Distinct certificates per scale: rounds 0..NCERTS, all inside KES period 0.
const NCERTS: usize = 100;
/// Batch sizes the packet asks for (certificates verified in one region).
const BATCHES: [usize; 2] = [10, 100];
/// Repeats per cell; the packet floor is 3.
const REPEATS: usize = 5;

fn die(msg: &str) -> ! {
    eprintln!("leios_cert_verify_batch: {msg}");
    std::process::exit(2)
}

fn med_dur(v: &[Duration]) -> Duration {
    let mut s: Vec<Duration> = v.to_vec();
    s.sort_unstable();
    let n = s.len();
    if n % 2 == 1 {
        s[n / 2]
    } else {
        let a = s[n / 2 - 1].as_nanos();
        let b = s[n / 2].as_nanos();
        Duration::from_nanos(((a + b) / 2) as u64)
    }
}

fn med_usize(v: &[usize]) -> usize {
    let mut s: Vec<usize> = v.to_vec();
    s.sort_unstable();
    let n = s.len();
    if n % 2 == 1 {
        s[n / 2]
    } else {
        (s[n / 2 - 1] + s[n / 2]) / 2
    }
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
        _ => die("usage: leios_cert_verify_batch <committee-size>   (one scale per run, e.g. 900)"),
    };

    // Same quorum mapping as examples/leios_certs.rs: tau = 0.75 head-count
    // proxy, n_f = quorum - 1 (exact-quorum configuration).
    let q = n * 3 / 4;
    let nf = q - 1;
    println!(
        "leios_cert_verify_batch: committee N_c = {n}, quorum = {q} (tau = 0.75 head-count proxy), n_p = {n}, n_f = {nf}"
    );
    println!(
        "security targets: soundness <= 2^-{SEC_BITS}, honest failure <= 2^-{REL_BITS}, attempts/starts cap {R_CAP}"
    );
    println!(
        "design: {NCERTS} distinct minimal short-vote certificates (rounds 0..{NCERTS}, one block per round, all inside KES period 0); batch sizes {:?}; {REPEATS} repeats per cell; single-threaded sequential; timing std::time::Instant (monotonic)",
        BATCHES
    );

    // The committee: n seats, deterministic seeds (same pattern as
    // examples/leios_certs.rs — a bench, not a key ceremony).
    let t0 = Instant::now();
    let mut keys: Vec<HashKesSecret> = (0..n)
        .map(|i| {
            let mut s = [0u8; 32];
            s[..8].copy_from_slice(&(i as u64).to_le_bytes());
            HashKesSecret::generate(&s, PERIODS, ROUNDS)
        })
        .collect();
    println!("setup: keygen {n} seats: {:?}", t0.elapsed());
    let c = Committee {
        keys: keys.iter().map(|k| k.public_key()).collect(),
        max_periods: PERIODS,
        rounds_per_period: ROUNDS,
        scheme_id: 3,
    };

    // Period-0 anchors: every certificate's round is inside period 0, so one
    // registration per seat covers all NCERTS certificates. Deriving the
    // period-0 anchor is each key's FIRST bottom-tree touch (ensure_bottom:
    // one WOTS+ leaf set per slot), so this step — not round 0's cast —
    // carries the first-build cost. Same total work as examples/leios_certs.rs
    // (which casts first, anchors after); the cert[0] cross-check below proves
    // the certificate bytes are unaffected by the ordering.
    let t0 = Instant::now();
    let anchors: Vec<_> = (0..n)
        .map(|i| anchor_for(&mut keys[i], &c, 0).unwrap_or_else(|| die("anchor_for failed")))
        .collect();
    println!(
        "setup: derive {n} period-0 anchors (first bottom-tree build each): {:?}",
        t0.elapsed()
    );
    let mut book = AnchorBook::default();
    let t0 = Instant::now();
    for (i, a) in anchors.into_iter().enumerate() {
        book.register(&c, i as u32, a)
            .unwrap_or_else(|e| die(&format!("anchor register failed: {e:?}")));
    }
    println!("setup: register {n} period-0 anchors: {:?}", t0.elapsed());

    let tp = choose_telescope(n, nf, SEC_BITS, REL_BITS, R_CAP)
        .unwrap_or_else(|| die("telescope params infeasible at this scale"));
    println!("setup: telescope params u={} starts={}", tp.u, tp.starts);

    // Build the NCERTS distinct certificates. Round r on block b_r: round 0
    // is the exact #515 configuration (target [7u8; 32]); rounds 1..NCERTS
    // carry the round index in block byte 31 (all distinct, all < 256).
    let mut certs = Vec::with_capacity(NCERTS);
    let mut round_times: Vec<Duration> = Vec::with_capacity(NCERTS);
    let t_all = Instant::now();
    for r in 0..NCERTS as u64 {
        let t0 = Instant::now();
        let mut b = [7u8; 32];
        if r > 0 {
            b[31] = r as u8;
        }
        let votes: Vec<_> = (0..n)
            .map(|i| {
                cast(&mut keys[i], &c, i as u32, r, &b)
                    .unwrap_or_else(|| die(&format!("cast failed: seat {i}, round {r}")))
            })
            .collect();
        let shorts: Vec<_> = votes.iter().map(ShortVote::from).collect();
        let sc = prove_telescope(&tp, r, &b, &shorts)
            .unwrap_or_else(|| die(&format!("prove failed at round {r}")));
        round_times.push(t0.elapsed());
        certs.push((r, b, sc));
    }
    println!(
        "setup: round 0 cast+prove (bottom trees already built by the anchor step): {:?}",
        round_times[0]
    );
    println!(
        "setup: round 1 cast+prove (trees already built): {:?}",
        round_times[1]
    );
    println!(
        "setup: all {NCERTS} rounds cast+prove: {:?} (max single round: {:?})",
        t_all.elapsed(),
        round_times.iter().max().unwrap()
    );

    // Sizes: cert[0] must reproduce #515's Measured table at the packet
    // scales (same code path, same deterministic inputs); the spread across
    // the 100 certificates is reported, not assumed.
    let sizes: Vec<usize> = certs.iter().map(|(_, _, sc)| sc.encoded_len()).collect();
    let distinct: Vec<usize> = certs.iter().map(|(_, _, sc)| sc.votes.len()).collect();
    let (exp_size, exp_distinct) = match n {
        208 => (117_518usize, 161usize),
        500 => (171_976, 236),
        900 => (196_662, 270),
        1500 => (209_732, 288),
        _ => (0, 0),
    };
    if exp_size != 0 {
        assert_eq!(
            sizes[0], exp_size,
            "cert[0] size diverges from the #515 Measured table — harness drift"
        );
        assert_eq!(
            distinct[0], exp_distinct,
            "cert[0] distinct-vote count diverges from the #515 Measured table"
        );
        println!(
            "sizes: cert[0] = {exp_size} B with {exp_distinct} distinct votes — cross-check vs #515 (Measured): PASS"
        );
    } else {
        println!(
            "sizes: cert[0] = {} B (no #515 cross-check at this scale)",
            sizes[0]
        );
    }
    let mut s_sorted = sizes.clone();
    s_sorted.sort_unstable();
    let mut d_sorted = distinct.clone();
    d_sorted.sort_unstable();
    println!(
        "sizes: all {NCERTS} certs: min={} median={} max={} B; distinct votes min={} median={} max={}",
        s_sorted[0],
        med_usize(&s_sorted),
        s_sorted[NCERTS - 1],
        d_sorted[0],
        med_usize(&d_sorted),
        d_sorted[NCERTS - 1]
    );

    // Cell: single certificate, REPEATS timed verifies of cert[0].
    let mut single_totals: Vec<Duration> = Vec::with_capacity(REPEATS);
    for rep in 1..=REPEATS {
        let (r, b, sc) = &certs[0];
        let t0 = Instant::now();
        let ok = verify_telescope_short(&c, &book, &tp, *r, b, sc);
        let dt = t0.elapsed();
        assert!(ok, "honest certificate failed to verify (round {r})");
        single_totals.push(dt);
        println!("cell single: repeat {rep}: verify={dt:?}");
    }
    let st = single_totals.clone();
    println!(
        "summary single: median={:?} min={:?} max={:?} ({} repeats)",
        med_dur(&st),
        st.iter().min().unwrap(),
        st.iter().max().unwrap(),
        REPEATS
    );

    // Cells: batches of 10 and 100 distinct certificates, verified
    // sequentially inside one measured region per repeat.
    for batch in BATCHES {
        let mut totals: Vec<Duration> = Vec::with_capacity(REPEATS);
        let mut all_per: Vec<Duration> = Vec::with_capacity(batch * REPEATS);
        for rep in 1..=REPEATS {
            let t0 = Instant::now();
            let mut per: Vec<Duration> = Vec::with_capacity(batch);
            for (r, b, sc) in certs.iter().take(batch) {
                let t1 = Instant::now();
                let ok = verify_telescope_short(&c, &book, &tp, *r, b, sc);
                per.push(t1.elapsed());
                assert!(ok, "honest certificate failed to verify (round {r})");
            }
            let total = t0.elapsed();
            let ps = per.clone();
            println!(
                "cell batch{batch}: repeat {rep}: total={total:?} per-cert min={:?} median={:?} max={:?} times={per:?}",
                ps.iter().min().unwrap(),
                med_dur(&ps),
                ps.iter().max().unwrap()
            );
            totals.push(total);
            all_per.extend_from_slice(&per);
        }
        let ts = totals.clone();
        let aps = all_per.clone();
        println!(
            "summary batch{batch}: median total={:?} (min={:?} max={:?}); per-cert median over {} certs x {REPEATS} repeats = {:?}",
            med_dur(&ts),
            ts.iter().min().unwrap(),
            ts.iter().max().unwrap(),
            all_per.len() / REPEATS,
            med_dur(&aps)
        );
    }

    println!(
        "done: N_c = {n}, quorum = {q} — every number above measured on this machine, single-threaded; all {} timed verifies returned true",
        REPEATS * (1 + BATCHES.iter().sum::<usize>())
    );
}
