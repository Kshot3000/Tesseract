# Period-3 and period-8 anchor derivation setup cost at Leios scales (issue #545, board #514)

Research record for issue #545, the periods-3+ Gap named in #538 / PR #540 and #542 / PR #544. Every Measured number below was produced by fresh runs of `examples/leios_cert_prove` on alien in this session; the raw output of each run is embedded verbatim. The harness is the PR #532 harness (issue #528) extended with period-1 (commit `a908f57`, #538), period-2 (commit `34a7401`, #542) and period-3/period-8 phases after it (commit `2e76429`, #545, +114 lines, additions-only). The Cited period-0 medians are from #533, the Cited period-1 medians from #538, and the Cited period-2 medians from #542; the Cited figure is the `L_vote = 4 s` example budget from the Leios design. Research/test only: no fees, no real funds, no mainnet.

## Recorded commit and environment

- Tree: `hermes/leios-anchor-period3plus-545` @ `2e76429c812f0af402b91094390021e0690d4381`, stacked on `hermes/leios-anchor-period2-542` @ `45b86e38a5fa16f1cf528585038cc580e387b5ec` (head of PR #544). PRs #532, #540 and #544 are OPEN and not yet merged, and `examples/leios_cert_prove.rs` does not exist on `origin/main` (`c95d82a`) — so this PR stacks on #544's branch, as in #538 and #542; it retargets to main when the stack merges.
- Runs: 2026-12-19T20:58:08Z to 2026-12-19T21:59:21Z (alien), Hermes seat. 2 invocations per scale x 4 scales (208 / 500 / 900 / 1,500 seats), 40 period-0 certificates, each asserted `verify=true`, and 8 round-0 cross-checks vs #515; 8 period-3 and 8 period-8 derivations (one pair per invocation), all rc 0.
- Alien: WSL2 distro `octanode`, i9-11900KF, 6 visible CPUs / 31 GiB RAM, rustc 1.100.1 (20ddd0171 2026-11-25). Dedicated clone `/root/tesseract-545` cloned from GitHub on the branch. The resident GPU model stayed GPU-resident throughout; the bench is CPU-only and did not touch it.
- Command per invocation: `./target/release/examples/leios_cert_prove <N_c>` (built once with `cargo build --release --example leios_cert_prove`, rc 0).
- Timing: `std::time::Instant` (monotonic), single-threaded sequential loop, no CPU pinning.

## What was timed

After the period-2 phase, each key is evolved a third time and its first period-3 anchor is derived, timed separately:

1. `period-3: evolve` — `key.evolve()` for each seat. It derives the next chain secret and sets `bottom = None`, exactly as the first and second evolves did.
2. `period-3: derive` — `anchor_for(&mut keys[i], &c, 3 * ROUNDS)` with `ROUNDS = 1024`, i.e. the first round of period 3. Since the key's current period is now 3, `anchor_for` takes the current-period branch to `key.anchor()`, whose `ensure_bottom` re-builds the period's bottom tree (1,024 `wots_pk` leaf computations + `Tree::new` + top-key `wots_sign`) — the same build periods 0, 1 and 2 paid. Every derived anchor was asserted to have `period == 3`.
3. `period-3: register` — `AnchorBook::register` for the period-3 anchors, timed separately, not part of the derivation number.
4. `period-3: re-touch` — a second `anchor_for` at round `3 * ROUNDS` for each seat. This re-checks the once-per-period claim for period 3: `ensure_bottom` early-returns when `bottom` already holds the current period, so a re-touch should cost no build.

Then five further evolves take the keys from period 3 to period 8, with no anchor derivation in between; the evolves are timed as one setup block (`period-8: evolve`, five per seat), and the first period-8 derivation is timed the same way:

5. `period-8: derive` — `anchor_for(&mut keys[i], &c, 8 * ROUNDS)`, the first round of period 8. Every derived anchor was asserted to have `period == 8`.
6. `period-8: register` and `period-8: re-touch` — as for period 3, timed separately.

Period-0, period-1 and period-2 prove, register and cast timing code was not changed; the period-0 outputs below match the #528/#533 harness shape, and the round-0 size/distinct-vote cross-checks against the #515 Measured table passed in all 8 runs.

## Results (Measured)

Per-scale medians are the median of the two invocation times (even count: mean of the two), computed from the verbatim runs below. Per-seat cost is the derive median divided by committee size.

| N_c (seats) | period-3 derive run 1 | period-3 derive run 2 | period-3 derive median | per seat | period-3 evolve median | period-3 re-touch median | period-3 register median | period-8 derive run 1 | period-8 derive run 2 | period-8 derive median | per seat | period-8 evolve (5x) median | period-8 re-touch median | period-8 register median | period-0 derive median (fresh) | period-1 derive median (fresh) | period-2 derive median (fresh) | period-0 median #533 (Cited) | period-1 median #538 (Cited) | period-2 median #542 (Cited) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 208 | 23.499208931s | 23.540809026s | **23.520008979s** | 113.077 ms | 0.327 ms | 0.099 ms | 12.411 ms | 23.365356203s | 22.630499880s | **22.997928041s** | 110.567 ms | 0.548 ms | 0.118 ms | 11.044 ms | 22.437108594s | 24.061003764s | 24.110304972s | 23.230497080s | 27.513684742s | 23.607480149s |
| 500 | 56.298472302s | 57.022037575s | **56.660254939s** | 113.321 ms | 0.538 ms | 0.289 ms | 26.370 ms | 56.071193939s | 57.771537273s | **56.921365606s** | 113.843 ms | 0.867 ms | 0.368 ms | 27.283 ms | 53.772385634s | 56.146610430s | 55.965211077s | 57.646919938s | 56.598638843s | 56.393880130s |
| 900 | 105.378787103s | 106.838798224s | **106.108792663s** | 117.899 ms | 1.172 ms | 0.600 ms | 48.741 ms | 102.218588344s | 101.556603605s | **101.887595975s** | 113.208 ms | 1.713 ms | 0.664 ms | 52.096 ms | 97.778063556s | 103.728003829s | 103.655053612s | 100.320529457s | 106.775140370s | 106.255936546s |
| 1500 | 172.155117605s | 176.824470171s | **174.489793888s** | 116.327 ms | 2.913 ms | 1.069 ms | 86.155 ms | 169.733967619s | 170.324936987s | **170.029452303s** | 113.353 ms | 3.344 ms | 0.880 ms | 96.743 ms | 161.216332101s | 174.360627554s | 175.740349989s | 168.066897982s | 174.448751453s | 174.585227628s |

Period-3 derivation is linear in committee size at 113.1-117.9 ms/seat. Period-8 derivation is linear at 110.6-113.8 ms/seat — indistinguishable from period 3 and from periods 0-2. Derive cost does not grow with period index: period 8, reached after five periods with no derivation in between, costs the same per seat as period 3 (fresh period-3 vs fresh period-8 medians differ by -2.2% at 208 seats, +0.5% at 500, -4.0% at 900, -2.6% at 1,500).

Versus the fresh medians from the same invocations, period-3 is +4.8% to +8.5% above period 0 and -2.2% to +2.3% above period 1; period-8 is +2.5% to +5.9% above fresh period 0. Versus the Cited earlier packets, period-3 is -1.7% to +5.8% versus #533's period-0 medians and -14.5% to +0.1% versus #538's period-1 medians; period-8 is -4.1% to +0.9% versus #542's period-2 medians — all within run noise of the earlier packets.

Evolve itself is negligible (period-3 whole-committee medians under 3 ms at every scale; the five period-8 evolves together under 4 ms), as is registration (tens of ms total). The period-3 and period-8 re-touches cost at most 1.07 ms for the whole committee at every scale — orders of magnitude below the first derivation — re-confirming that the build is paid once per period, not per touch, for periods 3 and 8 as for periods 0, 1 and 2.

Spread: the two period-3 derive runs agree within 2.7% at every scale; the two period-8 derive runs agree within 3.2% at every scale.

## Per-period, per-certificate, or per-invocation? (from the code path run)

Once per KES period, per seat — re-checked for periods 3 and 8 from the code actually run:

- `evolve()` resets `bottom` to `None`, so the first `anchor_for` of each new period necessarily re-runs `ensure_bottom`; the timed period-3 and period-8 derives are exactly those first touches, not steady-state calls.
- The second touch in the same invocation costs at most 1.07 ms for the whole committee at every scale, versus 23.499208931s-170.324936987s for the first touch — the cached-tree early-return in `ensure_bottom` is doing the work, in periods 3 and 8 as in periods 0, 1 and 2.
- Periods beyond 8 were not run (**Gap**); there is no reason in the code path to expect a different cost — every period pays one `ensure_bottom` per seat — but that is an inference from the code, not a measurement.

## What this means for the L_vote = 4 s budget (Cited)

As a one-off, the period-3 derive median is 5.9x (208 seats) to 43.6x (1,500 seats) the Cited `L_vote = 4 s` example budget, and the period-8 median is 5.7x to 42.5x — the same shape as periods 0, 1 and 2. Amortized over the 1,024 rounds of the period, period-3 is 23.0 ms/round (208) to 170.4 ms/round (1,500). Whether the cost falls inside or outside a vote window therefore depends, as in #533, #538 and #542, on when a seat first touches the period — a seat that derives lazily on its first vote of the period would miss that window; a seat that pre-derives at the period boundary would not. This harness evolves and derives eagerly after the period-0 loop, so nothing here measures a lazy-first-touch path (**Gap**).

## Limits and Gaps

- Two runs per scale only; medians are the mean of two. No exclusive-access window (shared host, resident model).
- Only periods 3 and 8 after repeated `evolve()`; periods beyond 8 unmeasured (**Gap**, see above). Periods 4-7 were evolved through but not derived in this packet — the period-8 measurement shows the skipped periods do not add cost, but it does not measure a first derivation in each of them.
- Only the short-vote Telescope harness from #528. No claim is made about other certificate classes (full votes, ALBA lottery — see #515/#529) or about production KES parameters (this configuration uses 1,024 slots/period, not mainnet's 129,600).
- Lazy-first-touch paths stay **Gap**: this packet evolves and derives eagerly after the period-0 loop, as #538, #542 did.
- Keygen, period-0, period-1, period-2 and period-3/period-8 registration are reported separately in the verbatim runs but are not the measured subject of this packet.

## Verbatim run output

### N_c = 208, run 1 (2026-12-19T20:58:08Z)

```
leios_cert_prove: committee N_c = 208, quorum = 156 (tau = 0.75 head-count proxy), n_p = 208, n_f = 155
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 208 seats: 1.497412993s
setup: derive 208 period-0 anchors (first bottom-tree build each): 22.322413097s
setup: register 208 period-0 anchors: 12.176038ms
setup: telescope params u=314 starts=18516
round 0: cast 208 votes on target block[0] (setup, not timed): 10.928098ms
round 0: prove=15.068797ms size=117518 B distinct votes=161 start=146 verify=true (8.633443ms)
cross-check: round-0 size=117518 B, distinct=161 — matches #515 Measured table at N_c=208
round 1: cast 208 votes on target block[1] (setup, not timed): 10.594371ms
round 1: prove=36.656617ms size=121148 B distinct votes=166 start=456 verify=true (8.620259ms)
round 2: cast 208 votes on target block[2] (setup, not timed): 11.406321ms
round 2: prove=16.499036ms size=117518 B distinct votes=161 start=463 verify=true (8.649313ms)
round 3: cast 208 votes on target block[3] (setup, not timed): 11.320027ms
round 3: prove=19.52899ms size=122600 B distinct votes=168 start=743 verify=true (8.546508ms)
round 4: cast 208 votes on target block[4] (setup, not timed): 11.078989ms
round 4: prove=15.902274ms size=122600 B distinct votes=168 start=152 verify=true (8.915512ms)
prove median of 5: 16.499036ms (min 15.068797ms, max 36.656617ms)
period-1: evolve 208 seats: 303.692µs
period-1: derive 208 anchors (first bottom-tree build each, after evolve): 23.976980453s
period-1: register 208 anchors: 12.254866ms
period-1: re-touch 208 anchors (cached bottom tree): 99.156µs
period-2: evolve 208 seats: 210.519µs
period-2: derive 208 anchors (first bottom-tree build each, after second evolve): 23.821403453s
period-2: register 208 anchors: 10.82381ms
period-2: re-touch 208 anchors (cached bottom tree): 112.736µs
period-3: evolve 208 seats: 238.105µs
period-3: derive 208 anchors (first bottom-tree build each, after third evolve): 23.499208931s
period-3: register 208 anchors: 11.959384ms
period-3: re-touch 208 anchors (cached bottom tree): 102.235µs
period-8: evolve 208 seats five times (periods 4-8, no derivation in between): 506.702µs
period-8: derive 208 anchors (first bottom-tree build each, after five evolves): 23.365356203s
period-8: register 208 anchors: 11.185835ms
period-8: re-touch 208 anchors (cached bottom tree): 125.028µs
done: N_c = 208 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 208, run 2 (2026-12-19T21:00:09Z)

```
leios_cert_prove: committee N_c = 208, quorum = 156 (tau = 0.75 head-count proxy), n_p = 208, n_f = 155
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 208 seats: 1.471694849s
setup: derive 208 period-0 anchors (first bottom-tree build each): 22.551804092s
setup: register 208 period-0 anchors: 12.123666ms
setup: telescope params u=314 starts=18516
round 0: cast 208 votes on target block[0] (setup, not timed): 10.998112ms
round 0: prove=14.793694ms size=117518 B distinct votes=161 start=146 verify=true (8.534836ms)
cross-check: round-0 size=117518 B, distinct=161 — matches #515 Measured table at N_c=208
round 1: cast 208 votes on target block[1] (setup, not timed): 10.810747ms
round 1: prove=36.355176ms size=121148 B distinct votes=166 start=456 verify=true (8.299053ms)
round 2: cast 208 votes on target block[2] (setup, not timed): 10.847065ms
round 2: prove=15.862291ms size=117518 B distinct votes=161 start=463 verify=true (8.137708ms)
round 3: cast 208 votes on target block[3] (setup, not timed): 10.979597ms
round 3: prove=19.337522ms size=122600 B distinct votes=168 start=743 verify=true (8.481909ms)
round 4: cast 208 votes on target block[4] (setup, not timed): 10.902438ms
round 4: prove=16.002162ms size=122600 B distinct votes=168 start=152 verify=true (8.351644ms)
prove median of 5: 16.002162ms (min 14.793694ms, max 36.355176ms)
period-1: evolve 208 seats: 400.828µs
period-1: derive 208 anchors (first bottom-tree build each, after evolve): 24.145027075s
period-1: register 208 anchors: 12.40498ms
period-1: re-touch 208 anchors (cached bottom tree): 108.841µs
period-2: evolve 208 seats: 234.376µs
period-2: derive 208 anchors (first bottom-tree build each, after second evolve): 24.399206492s
period-2: register 208 anchors: 11.193099ms
period-2: re-touch 208 anchors (cached bottom tree): 204.159µs
period-3: evolve 208 seats: 416.72µs
period-3: derive 208 anchors (first bottom-tree build each, after third evolve): 23.540809026s
period-3: register 208 anchors: 12.862341ms
period-3: re-touch 208 anchors (cached bottom tree): 96.123µs
period-8: evolve 208 seats five times (periods 4-8, no derivation in between): 590.261µs
period-8: derive 208 anchors (first bottom-tree build each, after five evolves): 22.63049988s
period-8: register 208 anchors: 10.902225ms
period-8: re-touch 208 anchors (cached bottom tree): 111.65µs
done: N_c = 208 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 500, run 1 (2026-12-19T21:02:11Z)

```
leios_cert_prove: committee N_c = 500, quorum = 375 (tau = 0.75 head-count proxy), n_p = 500, n_f = 374
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 500 seats: 3.547282227s
setup: derive 500 period-0 anchors (first bottom-tree build each): 53.810716048s
setup: register 500 period-0 anchors: 25.60782ms
setup: telescope params u=318 starts=18583
round 0: cast 500 votes on target block[0] (setup, not timed): 26.665883ms
round 0: prove=30.782683ms size=171976 B distinct votes=236 start=957 verify=true (12.711722ms)
cross-check: round-0 size=171976 B, distinct=236 — matches #515 Measured table at N_c=500
round 1: cast 500 votes on target block[1] (setup, not timed): 26.744025ms
round 1: prove=15.762771ms size=174154 B distinct votes=239 start=493 verify=true (12.196972ms)
round 2: cast 500 votes on target block[2] (setup, not timed): 26.49507ms
round 2: prove=13.683687ms size=169798 B distinct votes=233 start=488 verify=true (12.413451ms)
round 3: cast 500 votes on target block[3] (setup, not timed): 26.018483ms
round 3: prove=44.149109ms size=172702 B distinct votes=237 start=629 verify=true (12.157548ms)
round 4: cast 500 votes on target block[4] (setup, not timed): 26.622572ms
round 4: prove=69.736748ms size=178510 B distinct votes=245 start=1521 verify=true (12.362723ms)
prove median of 5: 30.782683ms (min 13.683687ms, max 69.736748ms)
period-1: evolve 500 seats: 785.413µs
period-1: derive 500 anchors (first bottom-tree build each, after evolve): 55.914751814s
period-1: register 500 anchors: 28.650123ms
period-1: re-touch 500 anchors (cached bottom tree): 317.22µs
period-2: evolve 500 seats: 666.927µs
period-2: derive 500 anchors (first bottom-tree build each, after second evolve): 55.549949191s
period-2: register 500 anchors: 28.797388ms
period-2: re-touch 500 anchors (cached bottom tree): 305.667µs
period-3: evolve 500 seats: 555.48µs
period-3: derive 500 anchors (first bottom-tree build each, after third evolve): 56.298472302s
period-3: register 500 anchors: 26.095813ms
period-3: re-touch 500 anchors (cached bottom tree): 271.997µs
period-8: evolve 500 seats five times (periods 4-8, no derivation in between): 844.373µs
period-8: derive 500 anchors (first bottom-tree build each, after five evolves): 56.071193939s
period-8: register 500 anchors: 26.042629ms
period-8: re-touch 500 anchors (cached bottom tree): 287.909µs
done: N_c = 500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 500, run 2 (2026-12-19T21:07:00Z)

```
leios_cert_prove: committee N_c = 500, quorum = 375 (tau = 0.75 head-count proxy), n_p = 500, n_f = 374
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 500 seats: 3.532175344s
setup: derive 500 period-0 anchors (first bottom-tree build each): 53.73405522s
setup: register 500 period-0 anchors: 26.205335ms
setup: telescope params u=318 starts=18583
round 0: cast 500 votes on target block[0] (setup, not timed): 27.0724ms
round 0: prove=30.405657ms size=171976 B distinct votes=236 start=957 verify=true (13.639552ms)
cross-check: round-0 size=171976 B, distinct=236 — matches #515 Measured table at N_c=500
round 1: cast 500 votes on target block[1] (setup, not timed): 32.088403ms
round 1: prove=19.685784ms size=174154 B distinct votes=239 start=493 verify=true (13.30334ms)
round 2: cast 500 votes on target block[2] (setup, not timed): 27.521848ms
round 2: prove=13.740345ms size=169798 B distinct votes=233 start=488 verify=true (12.681625ms)
round 3: cast 500 votes on target block[3] (setup, not timed): 26.555896ms
round 3: prove=23.340193ms size=172702 B distinct votes=237 start=629 verify=true (12.971157ms)
round 4: cast 500 votes on target block[4] (setup, not timed): 26.869713ms
round 4: prove=69.808763ms size=178510 B distinct votes=245 start=1521 verify=true (12.432379ms)
prove median of 5: 23.340193ms (min 13.740345ms, max 69.808763ms)
period-1: evolve 500 seats: 689.826µs
period-1: derive 500 anchors (first bottom-tree build each, after evolve): 56.378469046s
period-1: register 500 anchors: 29.721694ms
period-1: re-touch 500 anchors (cached bottom tree): 255.678µs
period-2: evolve 500 seats: 548.242µs
period-2: derive 500 anchors (first bottom-tree build each, after second evolve): 56.380472963s
period-2: register 500 anchors: 29.279993ms
period-2: re-touch 500 anchors (cached bottom tree): 266.548µs
period-3: evolve 500 seats: 521.473µs
period-3: derive 500 anchors (first bottom-tree build each, after third evolve): 57.022037575s
period-3: register 500 anchors: 26.644338ms
period-3: re-touch 500 anchors (cached bottom tree): 305.512µs
period-8: evolve 500 seats five times (periods 4-8, no derivation in between): 889.67µs
period-8: derive 500 anchors (first bottom-tree build each, after five evolves): 57.771537273s
period-8: register 500 anchors: 28.523096ms
period-8: re-touch 500 anchors (cached bottom tree): 447.899µs
done: N_c = 500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 900, run 1 (2026-12-19T21:11:53Z)

```
leios_cert_prove: committee N_c = 900, quorum = 675 (tau = 0.75 head-count proxy), n_p = 900, n_f = 674
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 900 seats: 6.564471022s
setup: derive 900 period-0 anchors (first bottom-tree build each): 98.604566793s
setup: register 900 period-0 anchors: 46.909439ms
setup: telescope params u=319 starts=28279
round 0: cast 900 votes on target block[0] (setup, not timed): 54.38377ms
round 0: prove=115.933767ms size=196662 B distinct votes=270 start=3022 verify=true (14.419651ms)
cross-check: round-0 size=196662 B, distinct=270 — matches #515 Measured table at N_c=900
round 1: cast 900 votes on target block[1] (setup, not timed): 48.939079ms
round 1: prove=10.186734ms size=195936 B distinct votes=269 start=584 verify=true (14.941229ms)
round 2: cast 900 votes on target block[2] (setup, not timed): 50.060226ms
round 2: prove=51.193835ms size=201018 B distinct votes=276 start=1137 verify=true (14.72325ms)
round 3: cast 900 votes on target block[3] (setup, not timed): 48.55945ms
round 3: prove=63.517237ms size=201744 B distinct votes=277 start=629 verify=true (14.729294ms)
round 4: cast 900 votes on target block[4] (setup, not timed): 48.834121ms
round 4: prove=73.814364ms size=195210 B distinct votes=268 start=1520 verify=true (14.346255ms)
prove median of 5: 63.517237ms (min 10.186734ms, max 115.933767ms)
period-1: evolve 900 seats: 1.195436ms
period-1: derive 900 anchors (first bottom-tree build each, after evolve): 103.786350106s
period-1: register 900 anchors: 53.014174ms
period-1: re-touch 900 anchors (cached bottom tree): 439.758µs
period-2: evolve 900 seats: 1.084514ms
period-2: derive 900 anchors (first bottom-tree build each, after second evolve): 103.945791628s
period-2: register 900 anchors: 53.587112ms
period-2: re-touch 900 anchors (cached bottom tree): 505.215µs
period-3: evolve 900 seats: 1.071341ms
period-3: derive 900 anchors (first bottom-tree build each, after third evolve): 105.378787103s
period-3: register 900 anchors: 51.049306ms
period-3: re-touch 900 anchors (cached bottom tree): 653.281µs
period-8: evolve 900 seats five times (periods 4-8, no derivation in between): 1.806676ms
period-8: derive 900 anchors (first bottom-tree build each, after five evolves): 102.218588344s
period-8: register 900 anchors: 51.995958ms
period-8: re-touch 900 anchors (cached bottom tree): 740.407µs
done: N_c = 900 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 900, run 2 (2026-12-19T21:20:47Z)

```
leios_cert_prove: committee N_c = 900, quorum = 675 (tau = 0.75 head-count proxy), n_p = 900, n_f = 674
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 900 seats: 6.365785167s
setup: derive 900 period-0 anchors (first bottom-tree build each): 96.951560319s
setup: register 900 period-0 anchors: 46.491501ms
setup: telescope params u=319 starts=28279
round 0: cast 900 votes on target block[0] (setup, not timed): 68.449954ms
round 0: prove=107.53633ms size=196662 B distinct votes=270 start=3022 verify=true (14.048921ms)
cross-check: round-0 size=196662 B, distinct=270 — matches #515 Measured table at N_c=900
round 1: cast 900 votes on target block[1] (setup, not timed): 50.846428ms
round 1: prove=10.047713ms size=195936 B distinct votes=269 start=584 verify=true (14.022294ms)
round 2: cast 900 votes on target block[2] (setup, not timed): 50.917779ms
round 2: prove=73.550588ms size=201018 B distinct votes=276 start=1137 verify=true (14.634079ms)
round 3: cast 900 votes on target block[3] (setup, not timed): 50.853529ms
round 3: prove=60.910974ms size=201744 B distinct votes=277 start=629 verify=true (14.660959ms)
round 4: cast 900 votes on target block[4] (setup, not timed): 52.295189ms
round 4: prove=68.839193ms size=195210 B distinct votes=268 start=1520 verify=true (13.563104ms)
prove median of 5: 68.839193ms (min 10.047713ms, max 107.53633ms)
period-1: evolve 900 seats: 1.430124ms
period-1: derive 900 anchors (first bottom-tree build each, after evolve): 103.669657552s
period-1: register 900 anchors: 52.447947ms
period-1: re-touch 900 anchors (cached bottom tree): 953.231µs
period-2: evolve 900 seats: 2.542512ms
period-2: derive 900 anchors (first bottom-tree build each, after second evolve): 103.364315596s
period-2: register 900 anchors: 52.594486ms
period-2: re-touch 900 anchors (cached bottom tree): 498.18µs
period-3: evolve 900 seats: 1.272739ms
period-3: derive 900 anchors (first bottom-tree build each, after third evolve): 106.838798224s
period-3: register 900 anchors: 46.43325ms
period-3: re-touch 900 anchors (cached bottom tree): 546.934µs
period-8: evolve 900 seats five times (periods 4-8, no derivation in between): 1.619416ms
period-8: derive 900 anchors (first bottom-tree build each, after five evolves): 101.556603605s
period-8: register 900 anchors: 52.196ms
period-8: re-touch 900 anchors (cached bottom tree): 588.471µs
done: N_c = 900 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 1500, run 1 (2026-12-19T21:29:41Z)

```
leios_cert_prove: committee N_c = 1500, quorum = 1125 (tau = 0.75 head-count proxy), n_p = 1500, n_f = 1124
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 1500 seats: 10.701855557s
setup: derive 1500 period-0 anchors (first bottom-tree build each): 160.930797809s
setup: register 1500 period-0 anchors: 83.576569ms
setup: telescope params u=320 starts=18617
round 0: cast 1500 votes on target block[0] (setup, not timed): 84.982437ms
round 0: prove=17.779292ms size=209732 B distinct votes=288 start=276 verify=true (15.599409ms)
cross-check: round-0 size=209732 B, distinct=288 — matches #515 Measured table at N_c=1500
round 1: cast 1500 votes on target block[1] (setup, not timed): 79.615404ms
round 1: prove=18.4183ms size=209732 B distinct votes=288 start=561 verify=true (15.068441ms)
round 2: cast 1500 votes on target block[2] (setup, not timed): 80.43835ms
round 2: prove=22.693831ms size=210458 B distinct votes=289 start=482 verify=true (15.202745ms)
round 3: cast 1500 votes on target block[3] (setup, not timed): 95.540071ms
round 3: prove=23.257236ms size=213362 B distinct votes=293 start=171 verify=true (15.830852ms)
round 4: cast 1500 votes on target block[4] (setup, not timed): 82.545901ms
round 4: prove=14.152192ms size=211910 B distinct votes=291 start=537 verify=true (15.432148ms)
prove median of 5: 18.4183ms (min 14.152192ms, max 23.257236ms)
period-1: evolve 1500 seats: 2.357581ms
period-1: derive 1500 anchors (first bottom-tree build each, after evolve): 174.432244778s
period-1: register 1500 anchors: 89.531432ms
period-1: re-touch 1500 anchors (cached bottom tree): 1.124564ms
period-2: evolve 1500 seats: 2.147894ms
period-2: derive 1500 anchors (first bottom-tree build each, after second evolve): 174.233451826s
period-2: register 1500 anchors: 88.716248ms
period-2: re-touch 1500 anchors (cached bottom tree): 1.076648ms
period-3: evolve 1500 seats: 2.948308ms
period-3: derive 1500 anchors (first bottom-tree build each, after third evolve): 172.155117605s
period-3: register 1500 anchors: 80.003834ms
period-3: re-touch 1500 anchors (cached bottom tree): 1.022188ms
period-8: evolve 1500 seats five times (periods 4-8, no derivation in between): 3.721407ms
period-8: derive 1500 anchors (first bottom-tree build each, after five evolves): 169.733967619s
period-8: register 1500 anchors: 84.44042ms
period-8: re-touch 1500 anchors (cached bottom tree): 913.846µs
done: N_c = 1500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 1500, run 2 (2026-12-19T21:44:27Z)

```
leios_cert_prove: committee N_c = 1500, quorum = 1125 (tau = 0.75 head-count proxy), n_p = 1500, n_f = 1124
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 1500 seats: 10.549492309s
setup: derive 1500 period-0 anchors (first bottom-tree build each): 161.501866393s
setup: register 1500 period-0 anchors: 83.849ms
setup: telescope params u=320 starts=18617
round 0: cast 1500 votes on target block[0] (setup, not timed): 80.220743ms
round 0: prove=17.5922ms size=209732 B distinct votes=288 start=276 verify=true (16.581075ms)
cross-check: round-0 size=209732 B, distinct=288 — matches #515 Measured table at N_c=1500
round 1: cast 1500 votes on target block[1] (setup, not timed): 80.034462ms
round 1: prove=17.982186ms size=209732 B distinct votes=288 start=561 verify=true (15.167822ms)
round 2: cast 1500 votes on target block[2] (setup, not timed): 79.575359ms
round 2: prove=43.2499ms size=210458 B distinct votes=289 start=482 verify=true (16.032243ms)
round 3: cast 1500 votes on target block[3] (setup, not timed): 83.106828ms
round 3: prove=21.103237ms size=213362 B distinct votes=293 start=171 verify=true (15.168007ms)
round 4: cast 1500 votes on target block[4] (setup, not timed): 80.031282ms
round 4: prove=15.342946ms size=211910 B distinct votes=291 start=537 verify=true (15.024349ms)
prove median of 5: 17.982186ms (min 15.342946ms, max 43.2499ms)
period-1: evolve 1500 seats: 1.818362ms
period-1: derive 1500 anchors (first bottom-tree build each, after evolve): 174.28901033s
period-1: register 1500 anchors: 87.193139ms
period-1: re-touch 1500 anchors (cached bottom tree): 763.965µs
period-2: evolve 1500 seats: 1.847676ms
period-2: derive 1500 anchors (first bottom-tree build each, after second evolve): 177.247248152s
period-2: register 1500 anchors: 97.458688ms
period-2: re-touch 1500 anchors (cached bottom tree): 975.807µs
period-3: evolve 1500 seats: 2.876775ms
period-3: derive 1500 anchors (first bottom-tree build each, after third evolve): 176.824470171s
period-3: register 1500 anchors: 92.306072ms
period-3: re-touch 1500 anchors (cached bottom tree): 1.115568ms
period-8: evolve 1500 seats five times (periods 4-8, no derivation in between): 2.965829ms
period-8: derive 1500 anchors (first bottom-tree build each, after five evolves): 170.324936987s
period-8: register 1500 anchors: 109.045795ms
period-8: re-touch 1500 anchors (cached bottom tree): 846.41µs
done: N_c = 1500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```
