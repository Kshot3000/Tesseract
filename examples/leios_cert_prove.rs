//! PROVE throughput of the Telescope short-vote Leios certificate at Leios
//! committee scales (issue #528, workstream 2 of board #514).
//!
//!     cargo run --release --example leios_cert_prove -- 900
//!
//! One committee scale per invocation (same strict pattern as
//! `examples/leios_certs.rs` / `examples/leios_cert_verify_batch.rs`).
//! #515 measured certificate sizes and #524 measured verify; this harness
//! measures the prove side: how long `prove_telescope` takes to construct
//! a Telescope short-vote certificate at committee scales 208 / 500 / 900 /
//! 1,500, at quorum, on the same configuration #515 measured.
//!
//! Design decisions:
//!
//! - **Distinct certificates, timed individually.** `prove_telescope` is
//!   deterministic for a given (round, block, vote set) — it scans starts
//!   in order — so re-proving the same certificate would only re-measure
//!   one start. The harness therefore proves `NPROVE` distinct
//!   certificates: rounds 0..NPROVE of the same committee, each round on
//!   its own target block (round 0 is the exact #515 configuration —
//!   target `[7u8; 32]`, deterministic seat seeds 0..n-1, exact quorum
//!   `n_f = 3n/4 - 1`, `choose_telescope` at 2^-128 / 2^-40 / cap 2^16).
//!   All rounds sit inside KES period 0 (1,024 rounds/period), so one
//!   period-0 anchor registration per seat covers every certificate.
//! - **Same certificate class as #515.** Every certificate is proven by
//!   `prove_telescope` over the full committee's short votes — the
//!   minimal-support construction #515 measured. The round-0 certificate's
//!   encoded size and distinct-vote count are asserted against the #515
//!   Measured table at the four packet scales; a mismatch dies loudly.
//! - **Every produced certificate is verified true** with
//!   `verify_telescope_short` — the #524 verify path — before its prove
//!   time is reported.
//! - **Timing.** `std::time::Instant` (monotonic), single-threaded
//!   sequential loop — the crate carries no parallel prove path and this
//!   example spawns no threads; the process is not CPU-pinned. Only the
//!   `prove_telescope` call itself is inside the timed region: casting,
//!   anchor derivation/registration, and verification are setup or
//!   cross-checks, timed and printed separately. Every observed prove
//!   time is printed; the median is computed from them, nothing is
//!   transcribed by hand.
//! - **No aggregated/shortcut prove path.** `prove_telescope` is the
//!   crate's sequential start-scan; this harness invents no faster
//!   construction. If proving is a sequential loop, that is what is
//!   measured here.
//! - **Period-1 anchor derivation (issue #538).** After the period-0
//!   certificate loop, each key is evolved once and its first
//!   period-1 anchor is derived (`anchor_for` at round `ROUNDS`).
//!   `evolve()` drops the cached bottom tree, so this first touch
//!   re-pays the `ensure_bottom` build exactly as the period-0
//!   derivation did. Evolve, first period-1 derivation, period-1
//!   registration, and a second period-1 touch (the once-per-period
//!   re-check) are each timed separately; the period-0 prove,
//!   register and cast timings above are untouched.
//! - **Period-2 anchor derivation (issue #542).** The period-1 phase
//!   is followed by a second `evolve()` and the first period-2 anchor
//!   derivation (`anchor_for` at round `2 * ROUNDS`), timed
//!   separately from the period-2 evolve, registration and re-touch,
//!   exactly as for period 1. The period-0 and period-1 timings above
//!   are untouched.
//!
// - **Period-3 and period-8 anchor derivation (issue #545).** A
//   third `evolve()` and the first period-3 derivation
//   (`anchor_for` at round `3 * ROUNDS`), then five further
//   evolves (periods 4-8, no derivation in between) and the first
//   period-8 derivation (`anchor_for` at round `8 * ROUNDS`), each
//   with its own evolve/derive/register/re-touch timings. The
//   period-0/1/2 timings above are untouched.
//
// - **Period-16 anchor derivation (issue #549).** Eight further
//   evolves (periods 9-16, no derivation in between), timed as one
//   total, then the first period-16 derivation
//   (`anchor_for` at round `16 * ROUNDS`) with its own
//   registration and re-touch. The period-0..8 timings above are
//   untouched.
// - **Period-64 anchor derivation (issue #565).** Thirty-two
//   further evolves (periods 33-64, no derivation in between),
//   timed as one total, then the first period-64 derivation
//   (`anchor_for` at round `64 * ROUNDS`) with its own
//   registration and re-touch. The period-0..32 timings above
//   are untouched. `PERIODS` is 65 because `evolve()` refuses
//   `period + 1 >= max_periods`.
// - **Period-128 anchor derivation (issue #572).** Sixty-four
//   further evolves (periods 65-128, no derivation in between),
//   timed as one total, then the first period-128 derivation
//   (`anchor_for` at round `128 * ROUNDS`) with its own
//   registration and re-touch. The period-0..64 timings above
//   are untouched. `PERIODS` is 129 here because `evolve()`
//   refuses `period + 1 >= max_periods`.
// - **Period-256 anchor derivation (issue #578).** One hundred
//   twenty-eight further evolves (periods 129-256, no derivation
//   in between), timed as one total, then the first period-256
//   derivation (`anchor_for` at round `256 * ROUNDS`) with its
//   own registration and re-touch. The period-0..128 timings
//   above are untouched. `PERIODS` is 257 here because `evolve()`
//   refuses `period + 1 >= max_periods`.
// - **Period-512 anchor derivation (issue #582).** Two hundred
//   fifty-six further evolves (periods 257-512, no derivation
//   in between), timed as one total, then the first period-512
//   derivation (`anchor_for` at round `512 * ROUNDS`) with its
//   own registration and re-touch. The period-0..256 timings
//   above are untouched. `PERIODS` is 513 here because `evolve()`
//   refuses `period + 1 >= max_periods`.
// - **Period-1024 anchor derivation (issue #587).** Five hundred
//   twelve further evolves (periods 513-1024, no derivation in
//   between), timed as one total, then the first period-1024
//   derivation (`anchor_for` at round `1024 * ROUNDS`) with its
//   own registration and re-touch. The period-0..512 timings
//   above are untouched. `PERIODS` is 1025 here because `evolve()`
//   refuses `period + 1 >= max_periods`.
// - **Lazy-first-touch at period 1024 (issue #590).** Fresh keys with
//   the same deterministic seed pattern, `evolve_to(1024)` with no
//   intermediate derivation, then a single first-touch `anchor_for`
//   at `1024 * ROUNDS`, registration in a fresh `AnchorBook`, and
//   re-touch, via the `lazy_first_touch` helper ported verbatim
//   from PR #579. The sequential timings above are untouched.
//   `PERIODS` is 1025 here.
//!
//! Research/test only: no fees, no real funds, no mainnet. Every number
//! this program prints is measured on the machine it runs on.
use std::time::{Duration, Instant};
use tesseract::hashkes::HashKesSecret;
use tesseract::vote::*;

/// KES parameters and security targets of `examples/leios_certs.rs`
/// (issue #515), kept identical so the certificates are the same class.
const ROUNDS: u64 = 1024;
const PERIODS: u32 = 1025;
const SEC_BITS: u32 = 128;
const REL_BITS: u32 = 40;
const R_CAP: u32 = 1 << 16;
/// Distinct certificates proved per invocation (rounds 0..NPROVE, all
/// inside KES period 0). Packet floor: >= 2 runs per scale.
const NPROVE: usize = 5;

/// #515 Measured round-0 short-vote table: (committee, size B, distinct
/// votes). Asserted, not copied into output by hand.
const EXPECTED_515: &[(usize, usize, usize)] = &[
    (208, 117_518, 161),
    (500, 171_976, 236),
    (900, 196_662, 270),
    (1500, 209_732, 288),
];

fn die(msg: &str) -> ! {
    eprintln!("leios_cert_prove: {msg}");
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

/// Lazy-first-touch anchor derivation (issue #548): fresh keys with the
/// same deterministic seed pattern, evolved directly to `period` with
/// `evolve_to` and no intermediate `anchor_for`, then a single first
/// touch at `period * ROUNDS`. Timed separately: keygen, evolve_to,
/// first derivation, registration, re-touch. A fresh AnchorBook is used
/// so the lazy registrations never collide with the sequential book.
/// Ported verbatim from PR #579 (hermes/lazy-first-touch-period128-574
/// @ 90dd66f, itself ported unchanged from the lazy chain 459bf79)
/// for issue #590, which stacks on the sequential period-1024 base.
fn lazy_first_touch(n: usize, c: &Committee, period: u32) {
    let t0 = Instant::now();
    let mut keys: Vec<HashKesSecret> = (0..n)
        .map(|i| {
            let mut s = [0u8; 32];
            s[..8].copy_from_slice(&(i as u64).to_le_bytes());
            HashKesSecret::generate(&s, PERIODS, ROUNDS)
        })
        .collect();
    println!(
        "lazy-period-{period}: keygen {n} fresh seats: {:?}",
        t0.elapsed()
    );
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        assert!(
            key.evolve_to(period),
            "lazy evolve_to period {period} failed"
        );
    }
    println!(
        "lazy-period-{period}: evolve_to {n} seats (no derivation in between): {:?}",
        t0.elapsed()
    );
    let t0 = Instant::now();
    let anchors: Vec<_> = (0..n)
        .map(|i| {
            let a = anchor_for(&mut keys[i], c, (period as u64) * ROUNDS)
                .unwrap_or_else(|| die(&format!("lazy-period-{period} anchor_for failed")));
            assert_eq!(a.period, period, "lazy anchor has wrong period");
            a
        })
        .collect();
    println!(
        "lazy-period-{period}: derive {n} anchors (first touch, after evolve_to): {:?}",
        t0.elapsed()
    );
    let mut book = AnchorBook::default();
    let t0 = Instant::now();
    for (i, a) in anchors.into_iter().enumerate() {
        book.register(c, i as u32, a).unwrap_or_else(|e| {
            die(&format!(
                "lazy-period-{period} anchor register failed: {e:?}"
            ))
        });
    }
    println!(
        "lazy-period-{period}: register {n} anchors: {:?}",
        t0.elapsed()
    );
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        assert_eq!(
            anchor_for(key, c, (period as u64) * ROUNDS)
                .unwrap_or_else(|| die(&format!("lazy-period-{period} re-touch anchor_for failed")))
                .period,
            period
        );
    }
    println!(
        "lazy-period-{period}: re-touch {n} anchors (cached bottom tree): {:?}",
        t0.elapsed()
    );
}

fn main() {
    let args = tesseract::cli::args();
    let n: usize = match args.as_slice() {
        [a] => match a.parse() {
            Ok(v) if v >= 8 => v,
            _ => die(&format!("committee size must be a number >= 8, got {a}")),
        },
        _ => die("usage: leios_cert_prove <committee-size>   (one scale per run, e.g. 900)"),
    };

    // Same quorum mapping as examples/leios_certs.rs: tau = 0.75 head-count
    // proxy, n_f = quorum - 1 (exact-quorum configuration).
    let q = n * 3 / 4;
    let nf = q - 1;
    println!(
        "leios_cert_prove: committee N_c = {n}, quorum = {q} (tau = 0.75 head-count proxy), n_p = {n}, n_f = {nf}"
    );
    println!(
        "security targets: soundness <= 2^-{SEC_BITS}, honest failure <= 2^-{REL_BITS}, attempts/starts cap {R_CAP}"
    );
    println!(
        "design: {NPROVE} distinct minimal short-vote certificates (rounds 0..{NPROVE}, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)"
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

    // Period-0 anchors: every certificate's round is inside period 0, so
    // one registration per seat covers all NPROVE certificates. Deriving
    // the period-0 anchor is each key's FIRST bottom-tree touch
    // (ensure_bottom: one WOTS+ leaf set per slot), so this step — not
    // round 0's cast — carries the first-build cost. Same total work as
    // examples/leios_certs.rs (which casts first, anchors after); the
    // round-0 cross-check below proves the certificate bytes are
    // unaffected by the ordering.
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

    // Prove NPROVE distinct short-vote certificates, one per round.
    // Round 0 is the exact #515 configuration (target [7u8; 32]); rounds
    // 1..NPROVE put the round index in block byte 31. Only the
    // prove_telescope call is timed; the cast is setup, the verify is
    // the #524-path cross-check (asserted true, printed untimed as a
    // sanity figure).
    let mut proves: Vec<Duration> = Vec::with_capacity(NPROVE);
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
        let shorts: Vec<ShortVote> = votes.iter().map(ShortVote::from).collect();

        let t0 = Instant::now();
        let cert = prove_telescope(&tp, round as u64, &block, &shorts)
            .unwrap_or_else(|| die(&format!("telescope-short prove failed, round {round}")));
        let pt = t0.elapsed();
        proves.push(pt);

        let t0 = Instant::now();
        let ok = verify_telescope_short(&c, &book, &tp, round as u64, &block, &cert);
        let vt = t0.elapsed();
        assert!(ok, "verify_telescope_short false, round {round}");
        println!(
            "round {round}: prove={pt:?} size={} B distinct votes={} start={} verify=true ({vt:?})",
            cert.encoded_len(),
            cert.votes.len(),
            cert.start
        );

        if round == 0 {
            if let Some(&(_, exp_size, exp_distinct)) =
                EXPECTED_515.iter().find(|(cn, _, _)| *cn == n)
            {
                assert_eq!(
                    cert.encoded_len(),
                    exp_size,
                    "round-0 size mismatch vs #515 at N_c={n}"
                );
                assert_eq!(
                    cert.votes.len(),
                    exp_distinct,
                    "round-0 distinct-vote mismatch vs #515 at N_c={n}"
                );
                println!(
                    "cross-check: round-0 size={exp_size} B, distinct={exp_distinct} — matches #515 Measured table at N_c={n}"
                );
            } else {
                println!(
                    "cross-check: N_c={n} not in the four packet scales; #515 table not asserted"
                );
            }
        }
    }

    println!(
        "prove median of {NPROVE}: {:?} (min {:?}, max {:?})",
        med_dur(&proves),
        proves.iter().min().unwrap(),
        proves.iter().max().unwrap()
    );

    // Period-1 anchor derivation (issue #538): the first period-1
    // touch after evolve(). `evolve()` sets `bottom = None`, so the
    // first `anchor_for` at round ROUNDS (period 1, the key's new
    // current period) re-runs `ensure_bottom` — the same build the
    // period-0 derivation paid. Evolve, first derivation, period-1
    // registration and a second touch are timed separately; the
    // period-0 timings above are untouched.
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        assert!(key.evolve(), "evolve into period 1 failed");
    }
    println!("period-1: evolve {n} seats: {:?}", t0.elapsed());

    let t0 = Instant::now();
    let anchors1: Vec<_> = (0..n)
        .map(|i| {
            let a = anchor_for(&mut keys[i], &c, ROUNDS)
                .unwrap_or_else(|| die("period-1 anchor_for failed"));
            assert_eq!(a.period, 1, "period-1 anchor has wrong period");
            a
        })
        .collect();
    println!(
        "period-1: derive {n} anchors (first bottom-tree build each, after evolve): {:?}",
        t0.elapsed()
    );
    let t0 = Instant::now();
    for (i, a) in anchors1.into_iter().enumerate() {
        book.register(&c, i as u32, a)
            .unwrap_or_else(|e| die(&format!("period-1 anchor register failed: {e:?}")));
    }
    println!("period-1: register {n} anchors: {:?}", t0.elapsed());

    // Once-per-period re-check: a second touch of the same period
    // must hit the cached bottom tree and cost no build.
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        assert_eq!(
            anchor_for(key, &c, ROUNDS)
                .unwrap_or_else(|| die("period-1 re-touch anchor_for failed"))
                .period,
            1
        );
    }
    println!(
        "period-1: re-touch {n} anchors (cached bottom tree): {:?}",
        t0.elapsed()
    );

    // Period-2 anchor derivation (issue #542): the first period-2
    // touch after a second evolve(). `evolve()` sets `bottom = None`
    // again, so the first `anchor_for` at round 2 * ROUNDS (period 2,
    // the key's new current period) re-runs `ensure_bottom` - the
    // same build periods 0 and 1 paid. Evolve, first derivation,
    // period-2 registration and a second touch are timed separately;
    // the period-0 and period-1 timings above are untouched.
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        assert!(key.evolve(), "evolve into period 2 failed");
    }
    println!("period-2: evolve {n} seats: {:?}", t0.elapsed());

    let t0 = Instant::now();
    let anchors2: Vec<_> = (0..n)
        .map(|i| {
            let a = anchor_for(&mut keys[i], &c, 2 * ROUNDS)
                .unwrap_or_else(|| die("period-2 anchor_for failed"));
            assert_eq!(a.period, 2, "period-2 anchor has wrong period");
            a
        })
        .collect();
    println!(
        "period-2: derive {n} anchors (first bottom-tree build each, after second evolve): {:?}",
        t0.elapsed()
    );
    let t0 = Instant::now();
    for (i, a) in anchors2.into_iter().enumerate() {
        book.register(&c, i as u32, a)
            .unwrap_or_else(|e| die(&format!("period-2 anchor register failed: {e:?}")));
    }
    println!("period-2: register {n} anchors: {:?}", t0.elapsed());

    // Once-per-period re-check for period 2: a second touch of the
    // same period must hit the cached bottom tree and cost no build.
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        assert_eq!(
            anchor_for(key, &c, 2 * ROUNDS)
                .unwrap_or_else(|| die("period-2 re-touch anchor_for failed"))
                .period,
            2
        );
    }
    println!(
        "period-2: re-touch {n} anchors (cached bottom tree): {:?}",
        t0.elapsed()
    );

    // Period-3 anchor derivation (issue #545): the first period-3
    // touch after a third evolve(). `evolve()` sets `bottom = None`
    // again, so the first `anchor_for` at round 3 * ROUNDS (period 3,
    // the key's new current period) re-runs `ensure_bottom` - the
    // same build periods 0, 1 and 2 paid. Evolve, first derivation,
    // period-3 registration and a second touch are timed separately;
    // the period-0, period-1 and period-2 timings above are
    // untouched.
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        assert!(key.evolve(), "evolve into period 3 failed");
    }
    println!("period-3: evolve {n} seats: {:?}", t0.elapsed());

    let t0 = Instant::now();
    let anchors3: Vec<_> = (0..n)
        .map(|i| {
            let a = anchor_for(&mut keys[i], &c, 3 * ROUNDS)
                .unwrap_or_else(|| die("period-3 anchor_for failed"));
            assert_eq!(a.period, 3, "period-3 anchor has wrong period");
            a
        })
        .collect();
    println!(
        "period-3: derive {n} anchors (first bottom-tree build each, after third evolve): {:?}",
        t0.elapsed()
    );
    let t0 = Instant::now();
    for (i, a) in anchors3.into_iter().enumerate() {
        book.register(&c, i as u32, a)
            .unwrap_or_else(|e| die(&format!("period-3 anchor register failed: {e:?}")));
    }
    println!("period-3: register {n} anchors: {:?}", t0.elapsed());

    // Once-per-period re-check for period 3: a second touch of the
    // same period must hit the cached bottom tree and cost no build.
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        assert_eq!(
            anchor_for(key, &c, 3 * ROUNDS)
                .unwrap_or_else(|| die("period-3 re-touch anchor_for failed"))
                .period,
            3
        );
    }
    println!(
        "period-3: re-touch {n} anchors (cached bottom tree): {:?}",
        t0.elapsed()
    );

    // Period-8 anchor derivation (issue #545): five further
    // evolves take the keys from period 3 to period 8, with no
    // anchor derivation in between. The evolves are untimed setup
    // (evolve itself was measured above and is negligible); the
    // first `anchor_for` at round 8 * ROUNDS (period 8, the key's
    // new current period) is the timed subject, with its own
    // registration and re-touch. This tests whether derive cost
    // depends on period index once several periods have passed
    // without a derivation.
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        for _ in 0..5 {
            assert!(key.evolve(), "evolve toward period 8 failed");
        }
    }
    println!(
        "period-8: evolve {n} seats five times (periods 4-8, no derivation in between): {:?}",
        t0.elapsed()
    );

    let t0 = Instant::now();
    let anchors8: Vec<_> = (0..n)
        .map(|i| {
            let a = anchor_for(&mut keys[i], &c, 8 * ROUNDS)
                .unwrap_or_else(|| die("period-8 anchor_for failed"));
            assert_eq!(a.period, 8, "period-8 anchor has wrong period");
            a
        })
        .collect();
    println!(
        "period-8: derive {n} anchors (first bottom-tree build each, after five evolves): {:?}",
        t0.elapsed()
    );
    let t0 = Instant::now();
    for (i, a) in anchors8.into_iter().enumerate() {
        book.register(&c, i as u32, a)
            .unwrap_or_else(|e| die(&format!("period-8 anchor register failed: {e:?}")));
    }
    println!("period-8: register {n} anchors: {:?}", t0.elapsed());

    // Once-per-period re-check for period 8: a second touch of the
    // same period must hit the cached bottom tree and cost no build.
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        assert_eq!(
            anchor_for(key, &c, 8 * ROUNDS)
                .unwrap_or_else(|| die("period-8 re-touch anchor_for failed"))
                .period,
            8
        );
    }
    println!(
        "period-8: re-touch {n} anchors (cached bottom tree): {:?}",
        t0.elapsed()
    );

    // Period-16 anchor derivation (issue #549): eight further
    // evolves take the keys from period 8 to period 16, with no
    // anchor derivation in between. The whole evolve sequence is
    // timed as one total; the first `anchor_for` at round
    // 16 * ROUNDS is the timed subject, with its own registration
    // and re-touch. Tests whether derive cost depends on period
    // index well beyond period 8.
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        for _ in 0..8 {
            assert!(key.evolve(), "evolve toward period 16 failed");
        }
    }
    println!(
        "period-16: evolve {n} seats eight times (periods 9-16, no derivation in between): {:?}",
        t0.elapsed()
    );

    let t0 = Instant::now();
    let anchors16: Vec<_> = (0..n)
        .map(|i| {
            let a = anchor_for(&mut keys[i], &c, 16 * ROUNDS)
                .unwrap_or_else(|| die("period-16 anchor_for failed"));
            assert_eq!(a.period, 16, "period-16 anchor has wrong period");
            a
        })
        .collect();
    println!(
        "period-16: derive {n} anchors (first bottom-tree build each, after eight evolves): {:?}",
        t0.elapsed()
    );
    let t0 = Instant::now();
    for (i, a) in anchors16.into_iter().enumerate() {
        book.register(&c, i as u32, a)
            .unwrap_or_else(|e| die(&format!("period-16 anchor register failed: {e:?}")));
    }
    println!("period-16: register {n} anchors: {:?}", t0.elapsed());

    // Once-per-period re-check for period 16: a second touch of the
    // same period must hit the cached bottom tree and cost no build.
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        assert_eq!(
            anchor_for(key, &c, 16 * ROUNDS)
                .unwrap_or_else(|| die("period-16 re-touch anchor_for failed"))
                .period,
            16
        );
    }
    println!(
        "period-16: re-touch {n} anchors (cached bottom tree): {:?}",
        t0.elapsed()
    );

    // Period-32 anchor derivation (issue #555): sixteen further
    // evolves take the keys from period 16 to period 32, with no
    // anchor derivation in between. The whole evolve sequence is
    // timed as one total; the first `anchor_for` at round
    // 32 * ROUNDS is the timed subject, with its own registration
    // and re-touch. Tests whether derive cost depends on period
    // index at the next doubling beyond period 16.
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        for _ in 0..16 {
            assert!(key.evolve(), "evolve toward period 32 failed");
        }
    }
    println!(
        "period-32: evolve {n} seats sixteen times (periods 17-32, no derivation in between): {:?}",
        t0.elapsed()
    );

    let t0 = Instant::now();
    let anchors32: Vec<_> = (0..n)
        .map(|i| {
            let a = anchor_for(&mut keys[i], &c, 32 * ROUNDS)
                .unwrap_or_else(|| die("period-32 anchor_for failed"));
            assert_eq!(a.period, 32, "period-32 anchor has wrong period");
            a
        })
        .collect();
    println!(
        "period-32: derive {n} anchors (first bottom-tree build each, after sixteen evolves): {:?}",
        t0.elapsed()
    );
    let t0 = Instant::now();
    for (i, a) in anchors32.into_iter().enumerate() {
        book.register(&c, i as u32, a)
            .unwrap_or_else(|e| die(&format!("period-32 anchor register failed: {e:?}")));
    }
    println!("period-32: register {n} anchors: {:?}", t0.elapsed());

    // Once-per-period re-check for period 32: a second touch of the
    // same period must hit the cached bottom tree and cost no build.
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        assert_eq!(
            anchor_for(key, &c, 32 * ROUNDS)
                .unwrap_or_else(|| die("period-32 re-touch anchor_for failed"))
                .period,
            32
        );
    }
    println!(
        "period-32: re-touch {n} anchors (cached bottom tree): {:?}",
        t0.elapsed()
    );

    // Period-64 anchor derivation (issue #565): thirty-two further
    // evolves take the keys from period 32 to period 64, with no
    // anchor derivation in between. The whole evolve sequence is
    // timed as one total; the first `anchor_for` at round
    // 64 * ROUNDS is the timed subject, with its own registration
    // and re-touch. Tests whether derive cost depends on period
    // index at the next doubling beyond period 32. (PERIODS is 65
    // here because `evolve()` refuses period + 1 >= max_periods.)
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        for _ in 0..32 {
            assert!(key.evolve(), "evolve toward period 64 failed");
        }
    }
    println!(
        "period-64: evolve {n} seats thirty-two times (periods 33-64, no derivation in between): {:?}",
        t0.elapsed()
    );

    let t0 = Instant::now();
    let anchors64: Vec<_> = (0..n)
        .map(|i| {
            let a = anchor_for(&mut keys[i], &c, 64 * ROUNDS)
                .unwrap_or_else(|| die("period-64 anchor_for failed"));
            assert_eq!(a.period, 64, "period-64 anchor has wrong period");
            a
        })
        .collect();
    println!(
        "period-64: derive {n} anchors (first bottom-tree build each, after thirty-two evolves): {:?}",
        t0.elapsed()
    );
    let t0 = Instant::now();
    for (i, a) in anchors64.into_iter().enumerate() {
        book.register(&c, i as u32, a)
            .unwrap_or_else(|e| die(&format!("period-64 anchor register failed: {e:?}")));
    }
    println!("period-64: register {n} anchors: {:?}", t0.elapsed());

    // Once-per-period re-check for period 64: a second touch of the
    // same period must hit the cached bottom tree and cost no build.
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        assert_eq!(
            anchor_for(key, &c, 64 * ROUNDS)
                .unwrap_or_else(|| die("period-64 re-touch anchor_for failed"))
                .period,
            64
        );
    }
    println!(
        "period-64: re-touch {n} anchors (cached bottom tree): {:?}",
        t0.elapsed()
    );

    // Period-128 anchor derivation (issue #572): sixty-four further
    // evolves take the keys from period 64 to period 128, with no
    // anchor derivation in between. The whole evolve sequence is
    // timed as one total; the first `anchor_for` at round
    // 128 * ROUNDS is the timed subject, with its own registration
    // and re-touch. Tests whether derive cost depends on period
    // index at the next doubling beyond period 64. (PERIODS is 129
    // here because `evolve()` refuses period + 1 >= max_periods.)
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        for _ in 0..64 {
            assert!(key.evolve(), "evolve toward period 128 failed");
        }
    }
    println!(
        "period-128: evolve {n} seats sixty-four times (periods 65-128, no derivation in between): {:?}",
        t0.elapsed()
    );

    let t0 = Instant::now();
    let anchors128: Vec<_> = (0..n)
        .map(|i| {
            let a = anchor_for(&mut keys[i], &c, 128 * ROUNDS)
                .unwrap_or_else(|| die("period-128 anchor_for failed"));
            assert_eq!(a.period, 128, "period-128 anchor has wrong period");
            a
        })
        .collect();
    println!(
        "period-128: derive {n} anchors (first bottom-tree build each, after sixty-four evolves): {:?}",
        t0.elapsed()
    );
    let t0 = Instant::now();
    for (i, a) in anchors128.into_iter().enumerate() {
        book.register(&c, i as u32, a)
            .unwrap_or_else(|e| die(&format!("period-128 anchor register failed: {e:?}")));
    }
    println!("period-128: register {n} anchors: {:?}", t0.elapsed());

    // Once-per-period re-check for period 128: a second touch of the
    // same period must hit the cached bottom tree and cost no build.
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        assert_eq!(
            anchor_for(key, &c, 128 * ROUNDS)
                .unwrap_or_else(|| die("period-128 re-touch anchor_for failed"))
                .period,
            128
        );
    }
    println!(
        "period-128: re-touch {n} anchors (cached bottom tree): {:?}",
        t0.elapsed()
    );

    // Period-256 anchor derivation (issue #578): one hundred
    // twenty-eight further evolves take the keys from period 128
    // to period 256, with no anchor derivation in between. The
    // whole evolve sequence is timed as one total; the first
    // `anchor_for` at round 256 * ROUNDS is the timed subject,
    // with its own registration and re-touch. Tests whether
    // derive cost depends on period index at the next doubling
    // beyond period 128. (PERIODS is 257 here because `evolve()`
    // refuses period + 1 >= max_periods.)
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        for _ in 0..128 {
            assert!(key.evolve(), "evolve toward period 256 failed");
        }
    }
    println!(
        "period-256: evolve {n} seats one hundred twenty-eight times (periods 129-256, no derivation in between): {:?}",
        t0.elapsed()
    );

    let t0 = Instant::now();
    let anchors256: Vec<_> = (0..n)
        .map(|i| {
            let a = anchor_for(&mut keys[i], &c, 256 * ROUNDS)
                .unwrap_or_else(|| die("period-256 anchor_for failed"));
            assert_eq!(a.period, 256, "period-256 anchor has wrong period");
            a
        })
        .collect();
    println!(
        "period-256: derive {n} anchors (first bottom-tree build each, after one hundred twenty-eight evolves): {:?}",
        t0.elapsed()
    );
    let t0 = Instant::now();
    for (i, a) in anchors256.into_iter().enumerate() {
        book.register(&c, i as u32, a)
            .unwrap_or_else(|e| die(&format!("period-256 anchor register failed: {e:?}")));
    }
    println!("period-256: register {n} anchors: {:?}", t0.elapsed());

    // Once-per-period re-check for period 256: a second touch of the
    // same period must hit the cached bottom tree and cost no build.
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        assert_eq!(
            anchor_for(key, &c, 256 * ROUNDS)
                .unwrap_or_else(|| die("period-256 re-touch anchor_for failed"))
                .period,
            256
        );
    }
    println!(
        "period-256: re-touch {n} anchors (cached bottom tree): {:?}",
        t0.elapsed()
    );

    // Period-512 anchor derivation (issue #582): two hundred
    // fifty-six further evolves take the keys from period 256
    // to period 512, with no anchor derivation in between. The
    // whole evolve sequence is timed as one total; the first
    // `anchor_for` at round 512 * ROUNDS is the timed subject,
    // with its own registration and re-touch. Tests whether
    // derive cost depends on period index at the next doubling
    // beyond period 256. (PERIODS is 513 here because `evolve()`
    // refuses period + 1 >= max_periods.)
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        for _ in 0..256 {
            assert!(key.evolve(), "evolve toward period 512 failed");
        }
    }
    println!(
        "period-512: evolve {n} seats two hundred fifty-six times (periods 257-512, no derivation in between): {:?}",
        t0.elapsed()
    );

    let t0 = Instant::now();
    let anchors512: Vec<_> = (0..n)
        .map(|i| {
            let a = anchor_for(&mut keys[i], &c, 512 * ROUNDS)
                .unwrap_or_else(|| die("period-512 anchor_for failed"));
            assert_eq!(a.period, 512, "period-512 anchor has wrong period");
            a
        })
        .collect();
    println!(
        "period-512: derive {n} anchors (first bottom-tree build each, after two hundred fifty-six evolves): {:?}",
        t0.elapsed()
    );
    let t0 = Instant::now();
    for (i, a) in anchors512.into_iter().enumerate() {
        book.register(&c, i as u32, a)
            .unwrap_or_else(|e| die(&format!("period-512 anchor register failed: {e:?}")));
    }
    println!("period-512: register {n} anchors: {:?}", t0.elapsed());

    // Once-per-period re-check for period 512: a second touch of the
    // same period must hit the cached bottom tree and cost no build.
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        assert_eq!(
            anchor_for(key, &c, 512 * ROUNDS)
                .unwrap_or_else(|| die("period-512 re-touch anchor_for failed"))
                .period,
            512
        );
    }
    println!(
        "period-512: re-touch {n} anchors (cached bottom tree): {:?}",
        t0.elapsed()
    );

    // Period-1024 anchor derivation (issue #587): five hundred
    // twelve further evolves take the keys from period 512
    // to period 1024, with no anchor derivation in between. The
    // whole evolve sequence is timed as one total; the first
    // `anchor_for` at round 1024 * ROUNDS is the timed subject,
    // with its own registration and re-touch. Tests whether
    // derive cost depends on period index at the next doubling
    // beyond period 512. (PERIODS is 1025 here because `evolve()`
    // refuses period + 1 >= max_periods.)
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        for _ in 0..512 {
            assert!(key.evolve(), "evolve toward period 1024 failed");
        }
    }
    println!(
        "period-1024: evolve {n} seats five hundred twelve times (periods 513-1024, no derivation in between): {:?}",
        t0.elapsed()
    );

    let t0 = Instant::now();
    let anchors1024: Vec<_> = (0..n)
        .map(|i| {
            let a = anchor_for(&mut keys[i], &c, 1024 * ROUNDS)
                .unwrap_or_else(|| die("period-1024 anchor_for failed"));
            assert_eq!(a.period, 1024, "period-1024 anchor has wrong period");
            a
        })
        .collect();
    println!(
        "period-1024: derive {n} anchors (first bottom-tree build each, after five hundred twelve evolves): {:?}",
        t0.elapsed()
    );
    let t0 = Instant::now();
    for (i, a) in anchors1024.into_iter().enumerate() {
        book.register(&c, i as u32, a)
            .unwrap_or_else(|e| die(&format!("period-1024 anchor register failed: {e:?}")));
    }
    println!("period-1024: register {n} anchors: {:?}", t0.elapsed());

    // Once-per-period re-check for period 1024: a second touch of the
    // same period must hit the cached bottom tree and cost no build.
    let t0 = Instant::now();
    for key in keys.iter_mut() {
        assert_eq!(
            anchor_for(key, &c, 1024 * ROUNDS)
                .unwrap_or_else(|| die("period-1024 re-touch anchor_for failed"))
                .period,
            1024
        );
    }
    println!(
        "period-1024: re-touch {n} anchors (cached bottom tree): {:?}",
        t0.elapsed()
    );

    // Lazy-first-touch at period 1024 (issue #590): same lazy path,
    // fresh keys evolved directly to period 1024, first touch only.
    // The sequential keys above are untouched and already at period 1024.
    lazy_first_touch(n, &c, 1024);

    println!(
        "done: N_c = {n} — every prove above measured on this machine, single-threaded; all {NPROVE} certificates verified true"
    );
}
