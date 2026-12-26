//! ALBA lottery certificate size + prove + verify at Leios committee
//! scales (issue #529, workstream 2 of board #514).
//!
//!     cargo run --release --example leios_alba_cert -- 900
//!
//! One committee scale per invocation (same strict pattern as
//! `examples/leios_certs.rs` and `examples/leios_cert_prove.rs`). This is
//! route B of `docs/vote-aggregation.md` — the ALBA certificate over
//! hash-KES votes, `choose_params` / `prove` / `verify_alba` in
//! `src/vote.rs`. #515 measured the lottery once per scale (single-shot);
//! this harness measures size, prove and verify as medians over distinct
//! certificates, at the same committee scales 208 / 500 / 900 / 1,500 and
//! quorum mapping as #515, so the ALBA numbers can be compared head-to-head
//! with the Telescope short-vote numbers of #515 (size), #524 (verify)
//! and #528 (prove).
//!
//! Design decisions:
//!
//! - **Full votes, not short votes.** `prove`/`verify_alba` operate on
//!   `Vote`, not `ShortVote`; there is no short-vote ALBA path in the
//!   crate. Sizes here are therefore the full-vote ALBA sizes, compared
//!   against Telescope-short sizes in the results file with that
//!   difference stated, not hidden.
//! - **Distinct certificates, prove and verify timed separately.**
//!   `prove` scans lottery attempts in order, so the same (round, block,
//!   vote set) always yields the same attempt; the harness proves
//!   `NPROVE` distinct certificates — rounds 0..NPROVE of the same
//!   committee, each on its own target block (round 0 is the exact #515
//!   configuration: target `[7u8; 32]`, deterministic seat seeds 0..n-1,
//!   exact quorum `n_f = 3n/4 - 1`, `choose_params` at 2^-128 / 2^-40 /
//!   cap 2^16). Only the `prove` and `verify_alba` calls themselves are
//!   inside timed regions; casting is setup. Every observed time is
//!   printed; medians are computed from them.
//! - **Cross-check.** Round-0 certificate size is asserted against the
//!   #515 Measured lottery table at the three feasible packet scales
//!   (500: 492,804 B; 900: 758,916 B; 1,500: 1,030,660 B). Every produced
//!   certificate is asserted to verify true with `verify_alba`.
//! - **Infeasibility is a finding, not a failure to force.** If
//!   `choose_params` returns `None` at a scale (as #515 observed at 208
//!   seats inside the 2^16 cap), the harness reports INFEASIBLE and
//!   exits 0 with no proves — the results file records it as a Gap.
//! - **Timing.** `std::time::Instant` (monotonic), single-threaded
//!   sequential loop; the crate carries no parallel prove/verify path
//!   for ALBA and this example spawns no threads; the process is not
//!   CPU-pinned. No aggregated/shortcut path was invented: `prove`'s
//!   attempt scan is what is measured.
//!
//! Research/test only: no fees, no real funds, no mainnet. Every number
//! this program prints is measured on the machine it runs on.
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
/// Distinct certificates per invocation (rounds 0..NPROVE, one block per
/// round). Packet floor: >= 2 runs per scale.
const NPROVE: usize = 5;

/// #515 Measured round-0 lottery sizes: (committee, size B). 208 seats is
/// absent because the chooser returned None there.
const EXPECTED_515: &[(usize, usize)] = &[(500, 492_804), (900, 758_916), (1500, 1_030_660)];

fn die(msg: &str) -> ! {
    eprintln!("leios_alba_cert: {msg}");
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
    let args = tesseract::cli::args();
    let n: usize = match args.as_slice() {
        [a] => match a.parse() {
            Ok(v) if v >= 8 => v,
            _ => die(&format!("committee size must be a number >= 8, got {a}")),
        },
        _ => die("usage: leios_alba_cert <committee-size>   (one scale per run, e.g. 900)"),
    };

    // Same quorum mapping as examples/leios_certs.rs: tau = 0.75 head-count
    // proxy, n_f = quorum - 1 (exact-quorum configuration).
    let q = n * 3 / 4;
    let nf = q - 1;
    println!(
        "leios_alba_cert: committee N_c = {n}, quorum = {q} (tau = 0.75 head-count proxy), n_p = {n}, n_f = {nf}"
    );
    println!(
        "security targets: soundness <= 2^-{SEC_BITS}, honest failure <= 2^-{REL_BITS}, attempts/starts cap {R_CAP}"
    );
    println!(
        "design: {NPROVE} distinct ALBA lottery certificates (rounds 0..{NPROVE}, one block per round, full votes); prove and verify_alba timed separately; single-threaded sequential; timing std::time::Instant (monotonic)"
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

    let Some(p) = choose_params(n, nf, SEC_BITS, REL_BITS, R_CAP) else {
        println!(
            "lottery: INFEASIBLE at soundness 2^-{SEC_BITS}, failure 2^-{REL_BITS}, cap {R_CAP} (choose_params returned None) — Gap: no ALBA certificate can be driven at N_c={n} under these targets"
        );
        println!("done: N_c = {n} — INFEASIBLE, no proves measured");
        return;
    };
    println!(
        "setup: ALBA params u={} threshold={:#x} r_max={}",
        p.u, p.threshold, p.r_max
    );

    // Prove NPROVE distinct ALBA certificates, one per round. Round 0 is
    // the exact #515 configuration (target [7u8; 32]); rounds 1..NPROVE put
    // the round index in block byte 31.
    let mut proves: Vec<Duration> = Vec::with_capacity(NPROVE);
    let mut verifies: Vec<Duration> = Vec::with_capacity(NPROVE);
    let mut sizes: Vec<usize> = Vec::with_capacity(NPROVE);
    for round in 0..NPROVE {
        let mut block = [7u8; 32];
        if round > 0 {
            block[31] = round as u8;
        }
        let t0 = Instant::now();
        let votes: Vec<Vote> = (0..n)
            .map(|i| cast(&mut keys[i], &c, i as u32, round as u64, &block).unwrap())
            .collect();
        println!(
            "round {round}: cast {n} votes on target block[{round}] (setup, not timed): {:?}",
            t0.elapsed()
        );

        let t0 = Instant::now();
        let cert = prove(&p, round as u64, &block, &votes).unwrap_or_else(|| {
            die(&format!(
                "lottery prove failed, round {round} (honest votes, modeled <= 2^-{REL_BITS})"
            ))
        });
        let pt = t0.elapsed();
        proves.push(pt);
        sizes.push(cert.encoded_len());

        let t0 = Instant::now();
        let ok = verify_alba(&c, &p, round as u64, &block, &cert);
        let vt = t0.elapsed();
        verifies.push(vt);
        assert!(ok, "verify_alba false, round {round}");
        println!(
            "round {round}: prove={pt:?} size={} B attempt={} revealed={} verify=true ({vt:?})",
            cert.encoded_len(),
            cert.attempt,
            cert.votes.len()
        );

        if round == 0 {
            if let Some(&(_, exp_size)) = EXPECTED_515.iter().find(|(cn, _)| *cn == n) {
                assert_eq!(
                    cert.encoded_len(),
                    exp_size,
                    "round-0 size mismatch vs #515 at N_c={n}"
                );
                println!(
                    "cross-check: round-0 size={exp_size} B — matches #515 Measured lottery table at N_c={n}"
                );
            } else {
                println!("cross-check: N_c={n} not in the feasible packet scales; #515 table not asserted");
            }
        }
    }

    println!(
        "prove median of {NPROVE}: {:?} (min {:?}, max {:?})",
        med_dur(&proves),
        proves.iter().min().unwrap(),
        proves.iter().max().unwrap()
    );
    println!(
        "verify median of {NPROVE}: {:?} (min {:?}, max {:?})",
        med_dur(&verifies),
        verifies.iter().min().unwrap(),
        verifies.iter().max().unwrap()
    );
    println!(
        "size median of {NPROVE}: {} B (min {} B, max {} B)",
        med_usize(&sizes),
        sizes.iter().min().unwrap(),
        sizes.iter().max().unwrap()
    );
    println!(
        "done: N_c = {n} — every prove/verify above measured on this machine, single-threaded; all {NPROVE} certificates verified true"
    );
}
