# Period-2 anchor derivation setup cost at Leios scales (issue #542, board #514)

Research record for issue #542, the period-2 Gap named in #538 / PR #540. Every Measured number below was produced by fresh runs of `examples/leios_cert_prove` on alien in this session; the raw output of each run is embedded verbatim. The harness is the PR #532 harness (issue #528) extended with a period-1 phase (commit `a908f57`, #538) and a period-2 phase after it (commit `34a7401`, +55 lines, additions-only). The Cited period-0 medians are from #533 and the Cited period-1 medians from #538; the Cited figure is the `L_vote = 4 s` example budget from the Leios design. Research/test only: no fees, no real funds, no mainnet.

## Recorded commit and environment

- Tree: `hermes/leios-anchor-period2-542` @ `34a74010ddde8257b63cac73c4d17fac3000a516`, stacked on `hermes/leios-anchor-period1-538` @ `613daf895599bd13909d9b5a0913a304ef45c916` (head of PR #540). #540 is OPEN and not yet merged, and `examples/leios_cert_prove.rs` does not exist on `origin/main` (`c95d82a`) — so this PR stacks on #540's branch, as in #538; it retargets to main when #532/#540 merge.
- Runs: 2026-12-19T19:49:33Z to 20:26:23Z (alien), Hermes seat. 2 invocations per scale x 4 scales (208 / 500 / 900 / 1,500 seats), 40 period-0 certificates, each asserted `verify=true`, and 8 period-2 derivations (one per invocation).
- Alien: WSL2 distro `octanode`, i9-11900KF, 6 visible CPUs / 31 GiB RAM, rustc 1.100.1 (20ddd0171 2026-11-25). Dedicated clone `/root/tesseract-542` cloned from GitHub on the branch. The resident GPU model stayed GPU-resident throughout; the bench is CPU-only and did not touch it.
- Command per invocation: `./target/release/examples/leios_cert_prove <N_c>` (built once with `cargo build --release --example leios_cert_prove`, rc 0).
- Timing: `std::time::Instant` (monotonic), single-threaded sequential loop, no CPU pinning.

## What was timed

After the period-1 phase, each key is evolved a second time and its first period-2 anchor is derived, timed separately:

1. `period-2: evolve` — `key.evolve()` for each seat (`src/hashkes.rs:440`). It derives the next chain secret and sets `bottom = None`, exactly as the first evolve did.
2. `period-2: derive` — `anchor_for(&mut keys[i], &c, 2 * ROUNDS)` with `ROUNDS = 1024`, i.e. the first round of period 2. Since the key's current period is now 2, `anchor_for` (`src/vote.rs:1149`) takes the current-period branch to `key.anchor()`, whose `ensure_bottom` (`src/hashkes.rs:470`) re-builds the period's bottom tree (1,024 `wots_pk` leaf computations + `Tree::new` + top-key `wots_sign`) — the same build the period-0 and period-1 derivations paid. Every derived anchor was asserted to have `period == 2`.
3. `period-2: register` — `AnchorBook::register` for the period-2 anchors, timed separately, not part of the derivation number.
4. `period-2: re-touch` — a second `anchor_for` at round `2 * ROUNDS` for each seat. This re-checks the once-per-period claim for period 2: `ensure_bottom` early-returns when `bottom` already holds the current period, so a re-touch should cost no build.

Period-0 and period-1 prove, register and cast timing code was not changed; the period-0 outputs below match the #528/#533 harness shape, and the round-0 size/distinct-vote cross-checks against the #515 Measured table passed in all 8 runs.

## Results (Measured)

Per-scale medians are the median of the two invocation times (even count: mean of the two), computed from the verbatim runs below. Per-seat cost is the derive median divided by committee size.

| N_c (seats) | period-2 derive run 1 | period-2 derive run 2 | period-2 derive median | per seat | evolve median | re-touch median | period-2 register median | period-0 derive median (fresh, same runs) | period-1 derive median (fresh, same runs) | period-0 median #533 (Cited) | period-1 median #538 (Cited) |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 208 | 23.494476734s | 23.720483565s | **23.607480149 s** | 113.498 ms | 0.323 ms | 0.105 ms | 12.744 ms | 22.512504130 s | 23.539764975 s | 23.230497080 s | 27.513684742 s |
| 500 | 56.462698561s | 56.325061699s | **56.393880130 s** | 112.788 ms | 0.601 ms | 0.294 ms | 29.650 ms | 54.225945092 s | 56.244539057 s | 57.646919938 s | 56.598638843 s |
| 900 | 104.604112369s | 107.907760722s | **106.255936546 s** | 118.062 ms | 1.594 ms | 0.531 ms | 50.391 ms | 98.379401552 s | 104.135732534 s | 100.320529457 s | 106.775140370 s |
| 1500 | 176.028148094s | 173.142307162s | **174.585227628 s** | 116.390 ms | 1.854 ms | 0.810 ms | 86.920 ms | 163.715452418 s | 172.277013990 s | 168.066897982 s | 174.448751453 s |

Period-2 derivation is linear in committee size at 112.8-118.1 ms per seat. The cost is the same per-seat bottom-tree build as periods 0 and 1, paid once per seat per period.
Period-2 medians are +4.0% to +8.0% above the fresh period-0 medians from the same invocations and +0.3% to +2.0% above the fresh period-1 medians from the same invocations; versus the Cited earlier packets they are -2.2% to +5.9% versus #533's period-0 medians and -14.2% to +0.1% versus #538's period-1 medians. Evolve itself is negligible (whole-committee medians below 2 ms in every scale), as is registration (tens of ms total). The re-touch costs under 1 ms for the whole committee at every scale — orders of magnitude below the first derivation — re-confirming that the build is paid once per period, not per touch, for period 2 as for periods 0 and 1.

Spread: the two period-2 derive runs agree within 3.1% at every scale (900 seats is the loosest pair, 104.60 vs 107.91 s).

## Per-period, per-certificate, or per-invocation? (from the code path run)

Once per KES period, per seat — re-checked for period 2 from the code actually run:

- `evolve()` resets `bottom` to `None`, so the first `anchor_for` of period 2 necessarily re-runs `ensure_bottom`; the timed period-2 derive is exactly that first touch, not a steady-state call.
- The second touch in the same invocation costs under 1 ms for the whole committee (above), versus 23.49–176.03 s for the first touch — the cached-tree early-return in `ensure_bottom` is doing the work, in period 2 as in periods 0 and 1.
- Periods 3+ were not run (**Gap**); there is no reason in the code path to expect a different cost — every period pays one `ensure_bottom` per seat — but that is an inference from the code, not a measurement.

## What this means for the L_vote = 4 s budget (Cited)

As a one-off, the period-2 derive median is 5.9x (208 seats) to 43.6x (1,500 seats) the Cited `L_vote = 4 s` example budget — the same shape as periods 0 and 1. Amortized over the 1,024 rounds of the period it is 23.1 ms/round (208) to 170.5 ms/round (1,500), against fresh prove medians of 16.5 ms (208), 24.8 ms (500), 62.2 ms (900) and 18.4 ms (1,500). Whether the cost falls inside or outside a vote window therefore depends, as in #533 and #538, on when a seat first touches the period — a seat that derives lazily on its first vote of the period would miss that window; a seat that pre-derives at the period boundary would not. This harness evolves and derives after the period-0 loop, so nothing here measures a lazy-first-touch path (**Gap**).

## Limits and Gaps

- Two runs per scale only; medians are the mean of two. No exclusive-access window (shared host, resident model).
- Only period 2 after a second `evolve()`; periods 3+ unmeasured (**Gap**, see above).
- Only the short-vote Telescope harness from #528. No claim is made about other certificate classes (full votes, ALBA lottery — see #515/#529) or about production KES parameters (this configuration uses 1,024 slots/period, not mainnet's 129,600).
- Lazy-first-touch paths stay **Gap**: this packet evolves and derives eagerly after the period-0 loop, as #538 did.
- Keygen, period-0, period-1 and period-2 registration are reported separately in the verbatim runs but are not the measured subject of this packet.

## Verbatim run output

### N_c = 208, run 1 (2026-12-19T19:49:33Z)

```
leios_cert_prove: committee N_c = 208, quorum = 156 (tau = 0.75 head-count proxy), n_p = 208, n_f = 155
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 208 seats: 1.546441219s
setup: derive 208 period-0 anchors (first bottom-tree build each): 22.448407921s
setup: register 208 period-0 anchors: 11.737902ms
setup: telescope params u=314 starts=18516
round 0: cast 208 votes on target block[0] (setup, not timed): 11.529465ms
round 0: prove=15.118582ms size=117518 B distinct votes=161 start=146 verify=true (8.545613ms)
cross-check: round-0 size=117518 B, distinct=161 — matches #515 Measured table at N_c=208
round 1: cast 208 votes on target block[1] (setup, not timed): 11.205984ms
round 1: prove=37.466379ms size=121148 B distinct votes=166 start=456 verify=true (8.836504ms)
round 2: cast 208 votes on target block[2] (setup, not timed): 11.061388ms
round 2: prove=16.463043ms size=117518 B distinct votes=161 start=463 verify=true (8.520629ms)
round 3: cast 208 votes on target block[3] (setup, not timed): 11.030884ms
round 3: prove=19.212986ms size=122600 B distinct votes=168 start=743 verify=true (8.554444ms)
round 4: cast 208 votes on target block[4] (setup, not timed): 10.866384ms
round 4: prove=16.430115ms size=122600 B distinct votes=168 start=152 verify=true (8.943754ms)
prove median of 5: 16.463043ms (min 15.118582ms, max 37.466379ms)
period-1: evolve 208 seats: 269.296µs
period-1: derive 208 anchors (first bottom-tree build each, after evolve): 23.505945073s
period-1: register 208 anchors: 10.888605ms
period-1: re-touch 208 anchors (cached bottom tree): 132.326µs
period-2: evolve 208 seats: 274.785µs
period-2: derive 208 anchors (first bottom-tree build each, after second evolve): 23.494476734s
period-2: register 208 anchors: 13.251726ms
period-2: re-touch 208 anchors (cached bottom tree): 112.507µs
done: N_c = 208 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 208, run 2 (2026-12-19T19:50:46Z)

```
leios_cert_prove: committee N_c = 208, quorum = 156 (tau = 0.75 head-count proxy), n_p = 208, n_f = 155
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 208 seats: 1.528603683s
setup: derive 208 period-0 anchors (first bottom-tree build each): 22.576600338s
setup: register 208 period-0 anchors: 33.396247ms
setup: telescope params u=314 starts=18516
round 0: cast 208 votes on target block[0] (setup, not timed): 11.865989ms
round 0: prove=15.070044ms size=117518 B distinct votes=161 start=146 verify=true (9.183572ms)
cross-check: round-0 size=117518 B, distinct=161 — matches #515 Measured table at N_c=208
round 1: cast 208 votes on target block[1] (setup, not timed): 11.269415ms
round 1: prove=36.092602ms size=121148 B distinct votes=166 start=456 verify=true (8.354944ms)
round 2: cast 208 votes on target block[2] (setup, not timed): 11.067301ms
round 2: prove=15.815239ms size=117518 B distinct votes=161 start=463 verify=true (8.300767ms)
round 3: cast 208 votes on target block[3] (setup, not timed): 11.15257ms
round 3: prove=19.429989ms size=122600 B distinct votes=168 start=743 verify=true (8.590682ms)
round 4: cast 208 votes on target block[4] (setup, not timed): 11.548439ms
round 4: prove=16.504287ms size=122600 B distinct votes=168 start=152 verify=true (8.826671ms)
prove median of 5: 16.504287ms (min 15.070044ms, max 36.092602ms)
period-1: evolve 208 seats: 294.303µs
period-1: derive 208 anchors (first bottom-tree build each, after evolve): 23.573584876s
period-1: register 208 anchors: 11.938381ms
period-1: re-touch 208 anchors (cached bottom tree): 120.456µs
period-2: evolve 208 seats: 371.31µs
period-2: derive 208 anchors (first bottom-tree build each, after second evolve): 23.720483565s
period-2: register 208 anchors: 12.23704ms
period-2: re-touch 208 anchors (cached bottom tree): 97.202µs
done: N_c = 208 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 500, run 1 (2026-12-19T19:51:59Z)

```
leios_cert_prove: committee N_c = 500, quorum = 375 (tau = 0.75 head-count proxy), n_p = 500, n_f = 374
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 500 seats: 3.716190577s
setup: derive 500 period-0 anchors (first bottom-tree build each): 54.437721057s
setup: register 500 period-0 anchors: 25.739246ms
setup: telescope params u=318 starts=18583
round 0: cast 500 votes on target block[0] (setup, not timed): 27.013095ms
round 0: prove=29.808419ms size=171976 B distinct votes=236 start=957 verify=true (12.395969ms)
cross-check: round-0 size=171976 B, distinct=236 — matches #515 Measured table at N_c=500
round 1: cast 500 votes on target block[1] (setup, not timed): 26.741902ms
round 1: prove=15.833704ms size=174154 B distinct votes=239 start=493 verify=true (12.508717ms)
round 2: cast 500 votes on target block[2] (setup, not timed): 27.853043ms
round 2: prove=13.834281ms size=169798 B distinct votes=233 start=488 verify=true (13.10972ms)
round 3: cast 500 votes on target block[3] (setup, not timed): 27.749793ms
round 3: prove=24.719722ms size=172702 B distinct votes=237 start=629 verify=true (13.557331ms)
round 4: cast 500 votes on target block[4] (setup, not timed): 26.681916ms
round 4: prove=70.507652ms size=178510 B distinct votes=245 start=1521 verify=true (12.782465ms)
prove median of 5: 24.719722ms (min 13.834281ms, max 70.507652ms)
period-1: evolve 500 seats: 611.921µs
period-1: derive 500 anchors (first bottom-tree build each, after evolve): 56.760580346s
period-1: register 500 anchors: 28.712548ms
period-1: re-touch 500 anchors (cached bottom tree): 243.183µs
period-2: evolve 500 seats: 529.563µs
period-2: derive 500 anchors (first bottom-tree build each, after second evolve): 56.462698561s
period-2: register 500 anchors: 28.951181ms
period-2: re-touch 500 anchors (cached bottom tree): 310.514µs
done: N_c = 500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 500, run 2 (2026-12-19T19:54:55Z)

```
leios_cert_prove: committee N_c = 500, quorum = 375 (tau = 0.75 head-count proxy), n_p = 500, n_f = 374
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 500 seats: 3.525560707s
setup: derive 500 period-0 anchors (first bottom-tree build each): 54.014169128s
setup: register 500 period-0 anchors: 25.850098ms
setup: telescope params u=318 starts=18583
round 0: cast 500 votes on target block[0] (setup, not timed): 26.45825ms
round 0: prove=29.733273ms size=171976 B distinct votes=236 start=957 verify=true (13.206084ms)
cross-check: round-0 size=171976 B, distinct=236 — matches #515 Measured table at N_c=500
round 1: cast 500 votes on target block[1] (setup, not timed): 26.568553ms
round 1: prove=15.477868ms size=174154 B distinct votes=239 start=493 verify=true (12.938095ms)
round 2: cast 500 votes on target block[2] (setup, not timed): 27.103686ms
round 2: prove=13.456982ms size=169798 B distinct votes=233 start=488 verify=true (12.684505ms)
round 3: cast 500 votes on target block[3] (setup, not timed): 26.582655ms
round 3: prove=24.896235ms size=172702 B distinct votes=237 start=629 verify=true (13.79361ms)
round 4: cast 500 votes on target block[4] (setup, not timed): 29.127407ms
round 4: prove=69.936147ms size=178510 B distinct votes=245 start=1521 verify=true (13.457546ms)
prove median of 5: 24.896235ms (min 13.456982ms, max 69.936147ms)
period-1: evolve 500 seats: 805.835µs
period-1: derive 500 anchors (first bottom-tree build each, after evolve): 55.728497767s
period-1: register 500 anchors: 28.348105ms
period-1: re-touch 500 anchors (cached bottom tree): 258.337µs
period-2: evolve 500 seats: 672.038µs
period-2: derive 500 anchors (first bottom-tree build each, after second evolve): 56.325061699s
period-2: register 500 anchors: 30.349312ms
period-2: re-touch 500 anchors (cached bottom tree): 278.262µs
done: N_c = 500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 900, run 1 (2026-12-19T19:57:49Z)

```
leios_cert_prove: committee N_c = 900, quorum = 675 (tau = 0.75 head-count proxy), n_p = 900, n_f = 674
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 900 seats: 6.323645916s
setup: derive 900 period-0 anchors (first bottom-tree build each): 97.362268183s
setup: register 900 period-0 anchors: 46.310659ms
setup: telescope params u=319 starts=28279
round 0: cast 900 votes on target block[0] (setup, not timed): 48.470357ms
round 0: prove=106.118739ms size=196662 B distinct votes=270 start=3022 verify=true (14.486676ms)
cross-check: round-0 size=196662 B, distinct=270 — matches #515 Measured table at N_c=900
round 1: cast 900 votes on target block[1] (setup, not timed): 51.187781ms
round 1: prove=10.514708ms size=195936 B distinct votes=269 start=584 verify=true (14.96065ms)
round 2: cast 900 votes on target block[2] (setup, not timed): 51.236338ms
round 2: prove=52.513481ms size=201018 B distinct votes=276 start=1137 verify=true (15.27506ms)
round 3: cast 900 votes on target block[3] (setup, not timed): 49.109038ms
round 3: prove=61.847201ms size=201744 B distinct votes=277 start=629 verify=true (14.339393ms)
round 4: cast 900 votes on target block[4] (setup, not timed): 48.187996ms
round 4: prove=68.902626ms size=195210 B distinct votes=268 start=1520 verify=true (14.061247ms)
prove median of 5: 61.847201ms (min 10.514708ms, max 106.118739ms)
period-1: evolve 900 seats: 1.447151ms
period-1: derive 900 anchors (first bottom-tree build each, after evolve): 103.277868765s
period-1: register 900 anchors: 50.976084ms
period-1: re-touch 900 anchors (cached bottom tree): 442.438µs
period-2: evolve 900 seats: 1.660258ms
period-2: derive 900 anchors (first bottom-tree build each, after second evolve): 104.604112369s
period-2: register 900 anchors: 46.931881ms
period-2: re-touch 900 anchors (cached bottom tree): 489.499µs
done: N_c = 900 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 900, run 2 (2026-12-19T20:03:08Z)

```
leios_cert_prove: committee N_c = 900, quorum = 675 (tau = 0.75 head-count proxy), n_p = 900, n_f = 674
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 900 seats: 6.406470613s
setup: derive 900 period-0 anchors (first bottom-tree build each): 99.396534922s
setup: register 900 period-0 anchors: 49.251276ms
setup: telescope params u=319 starts=28279
round 0: cast 900 votes on target block[0] (setup, not timed): 48.832671ms
round 0: prove=110.484234ms size=196662 B distinct votes=270 start=3022 verify=true (15.536214ms)
cross-check: round-0 size=196662 B, distinct=270 — matches #515 Measured table at N_c=900
round 1: cast 900 votes on target block[1] (setup, not timed): 48.700676ms
round 1: prove=10.129123ms size=195936 B distinct votes=269 start=584 verify=true (15.248423ms)
round 2: cast 900 votes on target block[2] (setup, not timed): 48.400774ms
round 2: prove=49.410077ms size=201018 B distinct votes=276 start=1137 verify=true (15.60559ms)
round 3: cast 900 votes on target block[3] (setup, not timed): 49.135843ms
round 3: prove=62.63913ms size=201744 B distinct votes=277 start=629 verify=true (15.917468ms)
round 4: cast 900 votes on target block[4] (setup, not timed): 50.048247ms
round 4: prove=72.112083ms size=195210 B distinct votes=268 start=1520 verify=true (15.189606ms)
prove median of 5: 62.63913ms (min 10.129123ms, max 110.484234ms)
period-1: evolve 900 seats: 1.314091ms
period-1: derive 900 anchors (first bottom-tree build each, after evolve): 104.993596302s
period-1: register 900 anchors: 51.899577ms
period-1: re-touch 900 anchors (cached bottom tree): 990.076µs
period-2: evolve 900 seats: 1.528686ms
period-2: derive 900 anchors (first bottom-tree build each, after second evolve): 107.907760722s
period-2: register 900 anchors: 53.850468ms
period-2: re-touch 900 anchors (cached bottom tree): 572.986µs
done: N_c = 900 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 1500, run 1 (2026-12-19T20:08:35Z)

```
leios_cert_prove: committee N_c = 1500, quorum = 1125 (tau = 0.75 head-count proxy), n_p = 1500, n_f = 1124
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 1500 seats: 11.20927069s
setup: derive 1500 period-0 anchors (first bottom-tree build each): 164.169788132s
setup: register 1500 period-0 anchors: 84.174114ms
setup: telescope params u=320 starts=18617
round 0: cast 1500 votes on target block[0] (setup, not timed): 114.828858ms
round 0: prove=18.430937ms size=209732 B distinct votes=288 start=276 verify=true (14.985192ms)
cross-check: round-0 size=209732 B, distinct=288 — matches #515 Measured table at N_c=1500
round 1: cast 1500 votes on target block[1] (setup, not timed): 81.92949ms
round 1: prove=18.003451ms size=209732 B distinct votes=288 start=561 verify=true (15.366355ms)
round 2: cast 1500 votes on target block[2] (setup, not timed): 81.071509ms
round 2: prove=21.542552ms size=210458 B distinct votes=289 start=482 verify=true (15.001325ms)
round 3: cast 1500 votes on target block[3] (setup, not timed): 81.280868ms
round 3: prove=21.119088ms size=213362 B distinct votes=293 start=171 verify=true (16.732574ms)
round 4: cast 1500 votes on target block[4] (setup, not timed): 83.120771ms
round 4: prove=14.440269ms size=211910 B distinct votes=291 start=537 verify=true (15.599569ms)
prove median of 5: 18.430937ms (min 14.440269ms, max 21.542552ms)
period-1: evolve 1500 seats: 2.088071ms
period-1: derive 1500 anchors (first bottom-tree build each, after evolve): 172.922744385s
period-1: register 1500 anchors: 88.421323ms
period-1: re-touch 1500 anchors (cached bottom tree): 799.284µs
period-2: evolve 1500 seats: 1.771613ms
period-2: derive 1500 anchors (first bottom-tree build each, after second evolve): 176.028148094s
period-2: register 1500 anchors: 86.797682ms
period-2: re-touch 1500 anchors (cached bottom tree): 781.262µs
done: N_c = 1500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 1500, run 2 (2026-12-19T20:17:32Z)

```
leios_cert_prove: committee N_c = 1500, quorum = 1125 (tau = 0.75 head-count proxy), n_p = 1500, n_f = 1124
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 1500 seats: 10.547372025s
setup: derive 1500 period-0 anchors (first bottom-tree build each): 163.261116704s
setup: register 1500 period-0 anchors: 91.059345ms
setup: telescope params u=320 starts=18617
round 0: cast 1500 votes on target block[0] (setup, not timed): 81.571244ms
round 0: prove=17.550485ms size=209732 B distinct votes=288 start=276 verify=true (16.094582ms)
cross-check: round-0 size=209732 B, distinct=288 — matches #515 Measured table at N_c=1500
round 1: cast 1500 votes on target block[1] (setup, not timed): 81.413952ms
round 1: prove=18.270223ms size=209732 B distinct votes=288 start=561 verify=true (15.248821ms)
round 2: cast 1500 votes on target block[2] (setup, not timed): 80.215454ms
round 2: prove=20.944484ms size=210458 B distinct votes=289 start=482 verify=true (15.423184ms)
round 3: cast 1500 votes on target block[3] (setup, not timed): 80.208976ms
round 3: prove=20.946754ms size=213362 B distinct votes=293 start=171 verify=true (15.440463ms)
round 4: cast 1500 votes on target block[4] (setup, not timed): 106.71067ms
round 4: prove=15.066005ms size=211910 B distinct votes=291 start=537 verify=true (15.97128ms)
prove median of 5: 18.270223ms (min 15.066005ms, max 20.946754ms)
period-1: evolve 1500 seats: 2.333559ms
period-1: derive 1500 anchors (first bottom-tree build each, after evolve): 171.631283594s
period-1: register 1500 anchors: 88.224109ms
period-1: re-touch 1500 anchors (cached bottom tree): 952.919µs
period-2: evolve 1500 seats: 1.935388ms
period-2: derive 1500 anchors (first bottom-tree build each, after second evolve): 173.142307162s
period-2: register 1500 anchors: 87.042004ms
period-2: re-touch 1500 anchors (cached bottom tree): 839.086µs
done: N_c = 1500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```
