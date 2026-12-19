# Period-0 anchor derivation setup cost at Leios scales (issue #533, board #514)

Research record for issue #533. Every Measured number below was produced by
fresh runs of `examples/leios_cert_prove` on alien in this session; the raw
output of each run is embedded verbatim. The harness is the one from PR #532
(issue #528), unmodified. The Cited figure is the `L_vote = 4 s` example
budget from the Leios design. Research/test only: no fees, no real funds,
no mainnet.

## Recorded commit and environment

- Tree: `hermes/leios-anchor-setup-533` @ `5645528ff4dbbe2b9c3128aa133da3603a38359d`
  (head of PR #532's `hermes/leios-cert-prove-528`, off origin/main `c95d82a`).
  #532 is OPEN and not yet merged, so this record stacks on #532's branch and
  retargets to main when #532 merges. No own code commits: the harness is
  unchanged; this file is the only addition.
- Runs: 2026-12-19T17:04:42Z to 17:17:59Z (alien), Hermes seat. 2 invocations
  per scale x 4 scales (208 / 500 / 900 / 1,500 seats), 40 certificates total.
- Alien: WSL2 distro `octanode`, i9-11900KF, 6 visible CPUs / 31 GiB RAM
  (re-checked this session), rustc 1.100.1. Dedicated clone
  `/root/tesseract-533` (the shared `/root/tesseract-57` was restored to its
  as-found state by a concurrent session; the dedicated clone was used for
  all runs). The resident GPU model stayed GPU-resident throughout; the
  bench is CPU-only and did not touch it.
- Command per invocation:
  `cargo run --release --example leios_cert_prove -- <N_c>`
  (built once with `cargo build --release --example leios_cert_prove`).
- Timing: `std::time::Instant` (monotonic), single-threaded sequential loop,
  no CPU pinning. The anchor-derivation block is timed alone (see call site
  below); keygen, registration, casting, proving and verification are timed
  and printed separately in the verbatim runs.

## What was timed

The harness derives one period-0 anchor per seat before the certificate
loop (`examples/leios_cert_prove.rs:140-147`):

    let t0 = Instant::now();
    let anchors: Vec<_> = (0..n)
        .map(|i| anchor_for(&mut keys[i], &c, 0).unwrap_or_else(|| die("anchor_for failed")))
        .collect();
    println!("setup: derive {n} period-0 anchors (first bottom-tree build each): {:?}", t0.elapsed());

Registration (`AnchorBook::register`, lines 148-154) is a separate timed
block and is NOT part of the derivation number. The anchor step is each
key's FIRST bottom-tree touch: `anchor_for` (`src/vote.rs:1149`) for the
current period (round 0, fresh key) calls `key.anchor()`, which builds the
period's bottom tree via `ensure_bottom` (`src/hashkes.rs:470`) — one WOTS+
leaf public key per slot (1,024 slots/period at this configuration) plus
the top-key certification of the tree root. `ensure_bottom` early-returns
when `self.bottom` already holds the current period, so the cost is paid
once per seat per period, not per certificate.

## Results (Measured)

Per-scale setup medians are the median of the two invocation derive times
(even count: mean of the two). Register medians likewise.

| N_c (seats) | derive run 1 | derive run 2 | derive median | per seat | register median | prove median (run 1 / run 2) |
|---|---|---|---|---|---|---|
| 208 | 23.288734759 s | 23.172259400 s | **23.230497080 s** | 111.685 ms | 11.954 ms | 19.223 ms / 17.142 ms |
| 500 | 55.748112193 s | 59.545727682 s | **57.646919938 s** | 115.294 ms | 26.506 ms | 24.906 ms / 24.547 ms |
| 900 | 100.291772393 s | 100.349286521 s | **100.320529457 s** | 111.467 ms | 56.890 ms | 62.766 ms / 63.354 ms |
| 1500 | 167.232137203 s | 168.901658761 s | **168.066897982 s** | 112.045 ms | 87.270 ms | 19.258 ms / 18.266 ms |

The derive cost is linear in committee size: ~112 ms per seat at every
scale (111.5-115.3 ms), because each seat independently builds a
1,024-slot bottom tree. Registration is 3 orders of magnitude cheaper
(12-88 ms total). Keygen (also separate) ran 1.54-11.26 s per invocation.

Cross-checks (all runs): every certificate verified true with
`verify_telescope_short` (40/40), and every round-0 size/distinct-vote
count matched the #515 Measured table (208: 117,518 B / 161; 500: 171,976 B /
236; 900: 196,662 B / 270; 1,500: 209,732 B / 288). The fresh derive
medians reproduce #528's separately-reported figures (23.2 s at 208 to
168.3 s at 1,500) within 0.2%.

## Per-period, per-certificate, or per-invocation? (from the code path run)

Once per KES period, per seat — not per certificate, and not per harness
invocation in the abstract. Evidence from the code actually run:

- The derive block runs exactly once per invocation, BEFORE the
  certificate loop (`examples/leios_cert_prove.rs:140-147` vs the loop at
  lines 167-222), and all 5 certificates (rounds 0..5) sit inside KES
  period 0 (1,024 rounds/period, lines 54, 23-24), so one derivation per
  seat covers all of them.
- `anchor_for` (`src/vote.rs:1149`) derives the anchor for the period
  containing the round without evolving the key; for the current period
  it returns `key.anchor()`.
- `ensure_bottom` (`src/hashkes.rs:470`) returns immediately when
  `self.bottom` already holds the current period — the expensive build
  (1,024 `wots_pk` leaf computations + `Tree::new` + top-key `wots_sign`)
  happens on the first touch of each period only.
- Caveat: the harness uses fresh keys per invocation, so each invocation
  re-pays the first-touch cost for all seats. A long-lived seat process
  would pay it once per KES period (every 1,024 rounds), not once per
  vote. The harness does not model a second period — period-1 derivation
  after evolution is unmeasured here (Gap).

## What this means for the L_vote = 4 s budget (Cited)

The derive median is 5.8x (208 seats) to 42.0x (1,500 seats) the Cited
`L_vote = 4 s` example budget. But derivation is a per-period-per-seat
setup, not per-certificate work: amortized over the 1,024 rounds of a
period it is ~23 ms/round at 208 seats to ~164 ms/round at 1,500 seats
(median / 1024), against prove medians of ~17-63 ms per certificate.
Whether setup falls inside or outside the vote window therefore depends
on when a seat first touches a period — a seat that derives its anchor
lazily on its first vote of the period would miss that window entirely;
a seat that pre-derives at period boundaries would not. The harness
pre-derives before any casting, so its prove numbers exclude setup by
construction; nothing here measures a lazy-first-touch path (Gap).

## Limits and Gaps

- Two runs per scale only; medians are the mean of two. No exclusive-access
  window (shared host, resident model).
- Only period 0, only fresh keys, only the short-vote Telescope harness
  from #528. Period-1+ derivation after `evolve()` is unmeasured.
- Keygen and registration are reported separately in the verbatim runs
  but are not the measured subject of this packet.
- No claim is made about any other certificate class (full votes, ALBA
  lottery — see #515/#529) or about production KES parameters.

## Verbatim run output

### N_c = 208, run 1

```
leios_cert_prove: committee N_c = 208, quorum = 156 (tau = 0.75 head-count proxy), n_p = 208, n_f = 155
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 208 seats: 1.54899258s
setup: derive 208 period-0 anchors (first bottom-tree build each): 23.288734759s
setup: register 208 period-0 anchors: 12.052109ms
setup: telescope params u=314 starts=18516
round 0: cast 208 votes on target block[0] (setup, not timed): 11.753898ms
round 0: prove=16.889858ms size=117518 B distinct votes=161 start=146 verify=true (9.107068ms)
cross-check: round-0 size=117518 B, distinct=161 — matches #515 Measured table at N_c=208
round 1: cast 208 votes on target block[1] (setup, not timed): 11.832606ms
round 1: prove=41.625571ms size=121148 B distinct votes=166 start=456 verify=true (9.368829ms)
round 2: cast 208 votes on target block[2] (setup, not timed): 12.696692ms
round 2: prove=19.223315ms size=117518 B distinct votes=161 start=463 verify=true (9.973638ms)
round 3: cast 208 votes on target block[3] (setup, not timed): 12.461897ms
round 3: prove=22.344369ms size=122600 B distinct votes=168 start=743 verify=true (9.382726ms)
round 4: cast 208 votes on target block[4] (setup, not timed): 11.94298ms
round 4: prove=17.823811ms size=122600 B distinct votes=168 start=152 verify=true (9.730609ms)
prove median of 5: 19.223315ms (min 16.889858ms, max 41.625571ms)
done: N_c = 208 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 208, run 2

```
leios_cert_prove: committee N_c = 208, quorum = 156 (tau = 0.75 head-count proxy), n_p = 208, n_f = 155
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 208 seats: 1.535256318s
setup: derive 208 period-0 anchors (first bottom-tree build each): 23.1722594s
setup: register 208 period-0 anchors: 11.855681ms
setup: telescope params u=314 starts=18516
round 0: cast 208 votes on target block[0] (setup, not timed): 11.361247ms
round 0: prove=15.732277ms size=117518 B distinct votes=161 start=146 verify=true (9.040464ms)
cross-check: round-0 size=117518 B, distinct=161 — matches #515 Measured table at N_c=208
round 1: cast 208 votes on target block[1] (setup, not timed): 11.637276ms
round 1: prove=37.350189ms size=121148 B distinct votes=166 start=456 verify=true (9.128077ms)
round 2: cast 208 votes on target block[2] (setup, not timed): 11.726659ms
round 2: prove=17.142237ms size=117518 B distinct votes=161 start=463 verify=true (8.886607ms)
round 3: cast 208 votes on target block[3] (setup, not timed): 11.863493ms
round 3: prove=20.01292ms size=122600 B distinct votes=168 start=743 verify=true (9.405498ms)
round 4: cast 208 votes on target block[4] (setup, not timed): 11.516953ms
round 4: prove=16.550318ms size=122600 B distinct votes=168 start=152 verify=true (9.056697ms)
prove median of 5: 17.142237ms (min 15.732277ms, max 37.350189ms)
done: N_c = 208 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 500, run 1

```
leios_cert_prove: committee N_c = 500, quorum = 375 (tau = 0.75 head-count proxy), n_p = 500, n_f = 374
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 500 seats: 3.577946925s
setup: derive 500 period-0 anchors (first bottom-tree build each): 55.748112193s
setup: register 500 period-0 anchors: 26.116126ms
setup: telescope params u=318 starts=18583
round 0: cast 500 votes on target block[0] (setup, not timed): 27.009018ms
round 0: prove=30.29166ms size=171976 B distinct votes=236 start=957 verify=true (12.100757ms)
cross-check: round-0 size=171976 B, distinct=236 — matches #515 Measured table at N_c=500
round 1: cast 500 votes on target block[1] (setup, not timed): 27.190789ms
round 1: prove=16.460501ms size=174154 B distinct votes=239 start=493 verify=true (12.672494ms)
round 2: cast 500 votes on target block[2] (setup, not timed): 28.113909ms
round 2: prove=13.906314ms size=169798 B distinct votes=233 start=488 verify=true (12.709676ms)
round 3: cast 500 votes on target block[3] (setup, not timed): 26.801158ms
round 3: prove=24.906003ms size=172702 B distinct votes=237 start=629 verify=true (13.404265ms)
round 4: cast 500 votes on target block[4] (setup, not timed): 27.514779ms
round 4: prove=72.725071ms size=178510 B distinct votes=245 start=1521 verify=true (13.030893ms)
prove median of 5: 24.906003ms (min 13.906314ms, max 72.725071ms)
done: N_c = 500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 500, run 2

```
leios_cert_prove: committee N_c = 500, quorum = 375 (tau = 0.75 head-count proxy), n_p = 500, n_f = 374
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 500 seats: 3.634340318s
setup: derive 500 period-0 anchors (first bottom-tree build each): 59.545727682s
setup: register 500 period-0 anchors: 26.895336ms
setup: telescope params u=318 starts=18583
round 0: cast 500 votes on target block[0] (setup, not timed): 27.591401ms
round 0: prove=30.073286ms size=171976 B distinct votes=236 start=957 verify=true (12.6334ms)
cross-check: round-0 size=171976 B, distinct=236 — matches #515 Measured table at N_c=500
round 1: cast 500 votes on target block[1] (setup, not timed): 27.145559ms
round 1: prove=16.010113ms size=174154 B distinct votes=239 start=493 verify=true (12.917529ms)
round 2: cast 500 votes on target block[2] (setup, not timed): 30.142212ms
round 2: prove=14.780809ms size=169798 B distinct votes=233 start=488 verify=true (12.841829ms)
round 3: cast 500 votes on target block[3] (setup, not timed): 27.105806ms
round 3: prove=24.547314ms size=172702 B distinct votes=237 start=629 verify=true (25.728961ms)
round 4: cast 500 votes on target block[4] (setup, not timed): 33.282438ms
round 4: prove=71.431249ms size=178510 B distinct votes=245 start=1521 verify=true (12.975089ms)
prove median of 5: 24.547314ms (min 14.780809ms, max 71.431249ms)
done: N_c = 500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 900, run 1

```
leios_cert_prove: committee N_c = 900, quorum = 675 (tau = 0.75 head-count proxy), n_p = 900, n_f = 674
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 900 seats: 6.505675649s
setup: derive 900 period-0 anchors (first bottom-tree build each): 100.291772393s
setup: register 900 period-0 anchors: 66.279244ms
setup: telescope params u=319 starts=28279
round 0: cast 900 votes on target block[0] (setup, not timed): 48.763269ms
round 0: prove=110.059114ms size=196662 B distinct votes=270 start=3022 verify=true (14.991456ms)
cross-check: round-0 size=196662 B, distinct=270 — matches #515 Measured table at N_c=900
round 1: cast 900 votes on target block[1] (setup, not timed): 49.118159ms
round 1: prove=10.195671ms size=195936 B distinct votes=269 start=584 verify=true (14.575358ms)
round 2: cast 900 votes on target block[2] (setup, not timed): 50.029159ms
round 2: prove=51.533276ms size=201018 B distinct votes=276 start=1137 verify=true (15.09962ms)
round 3: cast 900 votes on target block[3] (setup, not timed): 48.6412ms
round 3: prove=62.765969ms size=201744 B distinct votes=277 start=629 verify=true (14.875961ms)
round 4: cast 900 votes on target block[4] (setup, not timed): 49.130652ms
round 4: prove=73.125011ms size=195210 B distinct votes=268 start=1520 verify=true (14.755972ms)
prove median of 5: 62.765969ms (min 10.195671ms, max 110.059114ms)
done: N_c = 900 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 900, run 2

```
leios_cert_prove: committee N_c = 900, quorum = 675 (tau = 0.75 head-count proxy), n_p = 900, n_f = 674
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 900 seats: 6.731782222s
setup: derive 900 period-0 anchors (first bottom-tree build each): 100.349286521s
setup: register 900 period-0 anchors: 47.500995ms
setup: telescope params u=319 starts=28279
round 0: cast 900 votes on target block[0] (setup, not timed): 50.652841ms
round 0: prove=112.518127ms size=196662 B distinct votes=270 start=3022 verify=true (14.404839ms)
cross-check: round-0 size=196662 B, distinct=270 — matches #515 Measured table at N_c=900
round 1: cast 900 votes on target block[1] (setup, not timed): 50.626804ms
round 1: prove=10.306902ms size=195936 B distinct votes=269 start=584 verify=true (14.504265ms)
round 2: cast 900 votes on target block[2] (setup, not timed): 55.207515ms
round 2: prove=52.964574ms size=201018 B distinct votes=276 start=1137 verify=true (15.401409ms)
round 3: cast 900 votes on target block[3] (setup, not timed): 51.428639ms
round 3: prove=63.354366ms size=201744 B distinct votes=277 start=629 verify=true (15.213617ms)
round 4: cast 900 votes on target block[4] (setup, not timed): 50.811931ms
round 4: prove=71.733907ms size=195210 B distinct votes=268 start=1520 verify=true (15.012056ms)
prove median of 5: 63.354366ms (min 10.306902ms, max 112.518127ms)
done: N_c = 900 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 1500, run 1

```
leios_cert_prove: committee N_c = 1500, quorum = 1125 (tau = 0.75 head-count proxy), n_p = 1500, n_f = 1124
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 1500 seats: 10.972344169s
setup: derive 1500 period-0 anchors (first bottom-tree build each): 167.232137203s
setup: register 1500 period-0 anchors: 87.805487ms
setup: telescope params u=320 starts=18617
round 0: cast 1500 votes on target block[0] (setup, not timed): 85.236389ms
round 0: prove=19.258447ms size=209732 B distinct votes=288 start=276 verify=true (15.773984ms)
cross-check: round-0 size=209732 B, distinct=288 — matches #515 Measured table at N_c=1500
round 1: cast 1500 votes on target block[1] (setup, not timed): 82.763946ms
round 1: prove=18.176714ms size=209732 B distinct votes=288 start=561 verify=true (15.840813ms)
round 2: cast 1500 votes on target block[2] (setup, not timed): 82.789392ms
round 2: prove=21.235242ms size=210458 B distinct votes=289 start=482 verify=true (15.640387ms)
round 3: cast 1500 votes on target block[3] (setup, not timed): 82.75924ms
round 3: prove=21.528685ms size=213362 B distinct votes=293 start=171 verify=true (16.063827ms)
round 4: cast 1500 votes on target block[4] (setup, not timed): 81.593762ms
round 4: prove=14.948028ms size=211910 B distinct votes=291 start=537 verify=true (15.557401ms)
prove median of 5: 19.258447ms (min 14.948028ms, max 21.528685ms)
done: N_c = 1500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 1500, run 2

```
leios_cert_prove: committee N_c = 1500, quorum = 1125 (tau = 0.75 head-count proxy), n_p = 1500, n_f = 1124
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 1500 seats: 11.258560271s
setup: derive 1500 period-0 anchors (first bottom-tree build each): 168.901658761s
setup: register 1500 period-0 anchors: 86.733695ms
setup: telescope params u=320 starts=18617
round 0: cast 1500 votes on target block[0] (setup, not timed): 83.262138ms
round 0: prove=18.110362ms size=209732 B distinct votes=288 start=276 verify=true (15.861743ms)
cross-check: round-0 size=209732 B, distinct=288 — matches #515 Measured table at N_c=1500
round 1: cast 1500 votes on target block[1] (setup, not timed): 83.721495ms
round 1: prove=18.26569ms size=209732 B distinct votes=288 start=561 verify=true (15.610286ms)
round 2: cast 1500 votes on target block[2] (setup, not timed): 83.627989ms
round 2: prove=21.276961ms size=210458 B distinct votes=289 start=482 verify=true (15.459807ms)
round 3: cast 1500 votes on target block[3] (setup, not timed): 82.377066ms
round 3: prove=21.585365ms size=213362 B distinct votes=293 start=171 verify=true (15.998567ms)
round 4: cast 1500 votes on target block[4] (setup, not timed): 82.004839ms
round 4: prove=14.966648ms size=211910 B distinct votes=291 start=537 verify=true (16.077028ms)
prove median of 5: 18.26569ms (min 14.966648ms, max 21.585365ms)
done: N_c = 1500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

