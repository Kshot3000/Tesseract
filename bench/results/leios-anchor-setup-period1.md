# Period-1 anchor derivation setup cost at Leios scales (issue #538, board #514)

Research record for issue #538, the period-1 Gap named in #533 / PR #536. Every Measured number below was produced by fresh runs of `examples/leios_cert_prove` on alien in this session; the raw output of each run is embedded verbatim. The harness is the PR #532 harness (issue #528) extended with a period-1 phase after the period-0 certificate loop (commit `a908f57`, +56 lines, additions-only). The Cited period-0 medians are from #533 and the Cited figure is the `L_vote = 4 s` example budget from the Leios design. Research/test only: no fees, no real funds, no mainnet.

## Recorded commit and environment

- Tree: `hermes/leios-anchor-period1-538` @ `a908f57b8f5be55b276123272e1e4f48ee19e021`, stacked on `hermes/leios-cert-prove-528` @ `5645528ff4dbbe2b9c3128aa133da3603a38359d` (head of PR #532). #532 is OPEN and not yet merged, so `examples/leios_cert_prove.rs` does not exist on `origin/main` (`c95d82a`) and this PR stacks on #532's branch, as in #533; it retargets to main when #532 merges.
- Runs: 2026-12-19T18:24:08Z to 18:49:26Z (alien), Hermes seat. 2 invocations per scale x 4 scales (208 / 500 / 900 / 1,500 seats), 40 period-0 certificates, each asserted `verify=true`, and 8 period-1 derivations (one per invocation).
- Alien: WSL2 distro `octanode`, i9-11900KF, 6 visible CPUs / 31 GiB RAM, rustc 1.100.1 (20ddd0171 2026-11-25). Dedicated clone `/root/tesseract-538` cloned from GitHub on the branch. The resident GPU model stayed GPU-resident throughout; the bench is CPU-only and did not touch it.
- Command per invocation: `./target/release/examples/leios_cert_prove <N_c>` (built once with `cargo build --release --example leios_cert_prove`, rc 0).
- Timing: `std::time::Instant` (monotonic), single-threaded sequential loop, no CPU pinning.

## What was timed

After the period-0 certificate loop, each key is evolved once and its first period-1 anchor is derived, timed separately:

1. `period-1: evolve` — `key.evolve()` for each seat (`src/hashkes.rs:440`). It derives the next chain secret and sets `bottom = None`.
2. `period-1: derive` — `anchor_for(&mut keys[i], &c, ROUNDS)` with `ROUNDS = 1024`, i.e. the first round of period 1. Since the key's current period is now 1, `anchor_for` (`src/vote.rs:1149`) takes the current-period branch to `key.anchor()`, whose `ensure_bottom` (`src/hashkes.rs:470`) re-builds the period's bottom tree (1,024 `wots_pk` leaf computations + `Tree::new` + top-key `wots_sign`) — the same build the period-0 derivation paid on a fresh key. Every derived anchor was asserted to have `period == 1`.
3. `period-1: register` — `AnchorBook::register` for the period-1 anchors, timed separately, not part of the derivation number.
4. `period-1: re-touch` — a second `anchor_for` at round `ROUNDS` for each seat. This re-checks the once-per-period claim for period 1: `ensure_bottom` early-returns when `bottom` already holds the current period, so a re-touch should cost no build.

Period-0 prove, register and cast timing code was not changed; the period-0 outputs below match the #528/#533 harness shape, and the round-0 size/distinct-vote cross-checks against the #515 Measured table passed in all 8 runs.

## Results (Measured)

Per-scale medians are the median of the two invocation times (even count: mean of the two), computed from the verbatim runs below. Per-seat cost is the derive median divided by committee size.

| N_c (seats) | period-1 derive run 1 | period-1 derive run 2 | period-1 derive median | per seat | evolve median | re-touch median | period-1 register median | period-0 derive median (fresh, same runs) | period-0 median #533 (Cited) |
|---|---|---|---|---|---|---|---|---|---|
| 208 | 23.986040465s | 31.041329018s | **27.513684742 s** | 132.277 ms | 274.928 ms | 109.717 ms | 14.806 ms | 25.147238653 s | 23.230497080 s |
| 500 | 56.45221087s | 56.745066815s | **56.598638843 s** | 113.197 ms | 634.900 ms | 282.039 ms | 28.756 ms | 54.418872640 s | 57.646919938 s |
| 900 | 109.622452821s | 103.92782792s | **106.775140370 s** | 118.639 ms | 1.304 ms | 437.902 ms | 53.131 ms | 100.734691590 s | 100.320529457 s |
| 1500 | 174.041417523s | 174.856085382s | **174.448751453 s** | 116.299 ms | 1.999 ms | 1.119 ms | 92.647 ms | 164.157579209 s | 168.066897982 s |

Period-1 derivation is linear in committee size at 113.2-132.3 ms per seat (the 208-seat figure is pulled up by run 2; see spread below). The cost is the same per-seat bottom-tree build as period 0, paid once per seat per period: period-1 medians are 4.0-9.4% above the fresh period-0 medians from the same invocations, and -1.8% to +18.5% versus the #533 period-0 medians (208: +18.5%, 500: -1.8%, 900: +6.5%, 1,500: +3.8%). Evolve itself is negligible (0.27-2.00 ms for the whole committee), as is registration (14.8-92.6 ms total). The re-touch costs 0.11-1.12 ms for the whole committee — three to five orders of magnitude below the first derivation — re-confirming that the build is paid once per period, not per touch, for period 1 as for period 0.

Spread: at 500, 900 and 1,500 seats the two period-1 derive runs agree within 6% (500: 56.45/56.75 s; 900: 103.93/109.62 s; 1,500: 174.04/174.86 s). At 208 seats they differ by 29% (23.99 s vs 31.04 s), and the period-0 derives in the same two invocations differ by the same direction (23.02 s vs 27.28 s) — a slow window for that invocation, not a period-1 effect: the paired period-1/period-0 ratio in run 2 is 1.14, versus 1.04-1.06 in the other seven runs.

## Per-period, per-certificate, or per-invocation? (from the code path run)

Once per KES period, per seat — re-checked for period 1 from the code actually run:

- `evolve()` resets `bottom` to `None`, so the first `anchor_for` of the new period necessarily re-runs `ensure_bottom`; the timed period-1 derive is exactly that first touch, not a steady-state call.
- The second touch in the same invocation costs 0.11-1.12 ms for the whole committee (above), versus 24.0-174.9 s for the first touch — the cached-tree early-return in `ensure_bottom` is doing the work, in period 1 as in period 0.
- Caveat: the harness uses fresh keys per invocation and evolves only once. Periods 2+ were not run (**Gap**); there is no reason in the code path to expect a different cost — every period pays one `ensure_bottom` per seat — but that is an inference from the code, not a measurement.

## What this means for the L_vote = 4 s budget (Cited)

As a one-off, the period-1 derive median is 6.9x (208 seats) to 43.6x (1,500 seats) the Cited `L_vote = 4 s` example budget — the same shape as period 0 in #533. Amortized over the 1,024 rounds of the period it is 26.9 ms/round (208) to 170.4 ms/round (1,500), against fresh prove medians of 16.6-17.6 ms (208), 23.8-24.2 ms (500), 62.0-63.0 ms (900) and 18.3-18.6 ms (1,500). Whether the cost falls inside or outside a vote window therefore depends, as in #533, on when a seat first touches the period — a seat that derives lazily on its first vote of the period would miss that window; a seat that pre-derives at the period boundary would not. This harness evolves and derives after the period-0 loop, so nothing here measures a lazy-first-touch path (**Gap**).

## Limits and Gaps

- Two runs per scale only; medians are the mean of two. No exclusive-access window (shared host, resident model).
- Only period 1 after a single `evolve()`; periods 2+ unmeasured (**Gap**, see above).
- Only the short-vote Telescope harness from #528. No claim is made about other certificate classes (full votes, ALBA lottery — see #515/#529) or about production KES parameters (this configuration uses 1,024 slots/period, not mainnet's 129,600).
- Keygen, period-0 and period-1 registration are reported separately in the verbatim runs but are not the measured subject of this packet.

## Verbatim run output

### N_c = 208, run 1 (2026-12-19T18:25:18Z)

```
leios_cert_prove: committee N_c = 208, quorum = 156 (tau = 0.75 head-count proxy), n_p = 208, n_f = 155
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 208 seats: 1.479395467s
setup: derive 208 period-0 anchors (first bottom-tree build each): 23.016131601s
setup: register 208 period-0 anchors: 11.696028ms
setup: telescope params u=314 starts=18516
round 0: cast 208 votes on target block[0] (setup, not timed): 11.39271ms
round 0: prove=15.855684ms size=117518 B distinct votes=161 start=146 verify=true (8.772445ms)
cross-check: round-0 size=117518 B, distinct=161 — matches #515 Measured table at N_c=208
round 1: cast 208 votes on target block[1] (setup, not timed): 11.423454ms
round 1: prove=39.017738ms size=121148 B distinct votes=166 start=456 verify=true (8.437798ms)
round 2: cast 208 votes on target block[2] (setup, not timed): 11.481851ms
round 2: prove=16.992164ms size=117518 B distinct votes=161 start=463 verify=true (8.81347ms)
round 3: cast 208 votes on target block[3] (setup, not timed): 10.917416ms
round 3: prove=21.197373ms size=122600 B distinct votes=168 start=743 verify=true (9.526401ms)
round 4: cast 208 votes on target block[4] (setup, not timed): 11.179302ms
round 4: prove=17.647162ms size=122600 B distinct votes=168 start=152 verify=true (9.682753ms)
prove median of 5: 17.647162ms (min 15.855684ms, max 39.017738ms)
period-1: evolve 208 seats: 300.175µs
period-1: derive 208 anchors (first bottom-tree build each, after evolve): 23.986040465s
period-1: register 208 anchors: 12.949147ms
period-1: re-touch 208 anchors (cached bottom tree): 119.987µs
done: N_c = 208 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 208, run 2 (2026-12-19T18:26:20Z)

```
leios_cert_prove: committee N_c = 208, quorum = 156 (tau = 0.75 head-count proxy), n_p = 208, n_f = 155
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 208 seats: 1.984654423s
setup: derive 208 period-0 anchors (first bottom-tree build each): 27.278345704s
setup: register 208 period-0 anchors: 14.752822ms
setup: telescope params u=314 starts=18516
round 0: cast 208 votes on target block[0] (setup, not timed): 12.829217ms
round 0: prove=15.136966ms size=117518 B distinct votes=161 start=146 verify=true (10.017318ms)
cross-check: round-0 size=117518 B, distinct=161 — matches #515 Measured table at N_c=208
round 1: cast 208 votes on target block[1] (setup, not timed): 30.969955ms
round 1: prove=50.547274ms size=121148 B distinct votes=166 start=456 verify=true (16.810455ms)
round 2: cast 208 votes on target block[2] (setup, not timed): 12.825232ms
round 2: prove=16.59246ms size=117518 B distinct votes=161 start=463 verify=true (9.4885ms)
round 3: cast 208 votes on target block[3] (setup, not timed): 12.51801ms
round 3: prove=19.525573ms size=122600 B distinct votes=168 start=743 verify=true (10.01679ms)
round 4: cast 208 votes on target block[4] (setup, not timed): 12.586712ms
round 4: prove=16.089894ms size=122600 B distinct votes=168 start=152 verify=true (10.343955ms)
prove median of 5: 16.59246ms (min 15.136966ms, max 50.547274ms)
period-1: evolve 208 seats: 249.681µs
period-1: derive 208 anchors (first bottom-tree build each, after evolve): 31.041329018s
period-1: register 208 anchors: 16.663552ms
period-1: re-touch 208 anchors (cached bottom tree): 99.447µs
done: N_c = 208 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 500, run 1 (2026-12-19T18:28:17Z)

```
leios_cert_prove: committee N_c = 500, quorum = 375 (tau = 0.75 head-count proxy), n_p = 500, n_f = 374
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 500 seats: 3.599493747s
setup: derive 500 period-0 anchors (first bottom-tree build each): 54.301918445s
setup: register 500 period-0 anchors: 26.331294ms
setup: telescope params u=318 starts=18583
round 0: cast 500 votes on target block[0] (setup, not timed): 27.515519ms
round 0: prove=29.786798ms size=171976 B distinct votes=236 start=957 verify=true (12.930594ms)
cross-check: round-0 size=171976 B, distinct=236 — matches #515 Measured table at N_c=500
round 1: cast 500 votes on target block[1] (setup, not timed): 27.380144ms
round 1: prove=15.842604ms size=174154 B distinct votes=239 start=493 verify=true (13.103179ms)
round 2: cast 500 votes on target block[2] (setup, not timed): 27.904642ms
round 2: prove=13.766771ms size=169798 B distinct votes=233 start=488 verify=true (12.473215ms)
round 3: cast 500 votes on target block[3] (setup, not timed): 26.695228ms
round 3: prove=23.812377ms size=172702 B distinct votes=237 start=629 verify=true (12.847076ms)
round 4: cast 500 votes on target block[4] (setup, not timed): 26.72729ms
round 4: prove=70.848478ms size=178510 B distinct votes=245 start=1521 verify=true (12.758477ms)
prove median of 5: 23.812377ms (min 13.766771ms, max 70.848478ms)
period-1: evolve 500 seats: 640.204µs
period-1: derive 500 anchors (first bottom-tree build each, after evolve): 56.45221087s
period-1: register 500 anchors: 29.459261ms
period-1: re-touch 500 anchors (cached bottom tree): 284.042µs
done: N_c = 500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 500, run 2 (2026-12-19T18:30:14Z)

```
leios_cert_prove: committee N_c = 500, quorum = 375 (tau = 0.75 head-count proxy), n_p = 500, n_f = 374
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 500 seats: 3.61752419s
setup: derive 500 period-0 anchors (first bottom-tree build each): 54.535826836s
setup: register 500 period-0 anchors: 26.011217ms
setup: telescope params u=318 starts=18583
round 0: cast 500 votes on target block[0] (setup, not timed): 26.996947ms
round 0: prove=29.333717ms size=171976 B distinct votes=236 start=957 verify=true (12.545899ms)
cross-check: round-0 size=171976 B, distinct=236 — matches #515 Measured table at N_c=500
round 1: cast 500 votes on target block[1] (setup, not timed): 28.267699ms
round 1: prove=15.594399ms size=174154 B distinct votes=239 start=493 verify=true (12.803502ms)
round 2: cast 500 votes on target block[2] (setup, not timed): 26.917862ms
round 2: prove=13.882166ms size=169798 B distinct votes=233 start=488 verify=true (12.33068ms)
round 3: cast 500 votes on target block[3] (setup, not timed): 26.549325ms
round 3: prove=24.211539ms size=172702 B distinct votes=237 start=629 verify=true (13.084138ms)
round 4: cast 500 votes on target block[4] (setup, not timed): 40.467651ms
round 4: prove=77.636569ms size=178510 B distinct votes=245 start=1521 verify=true (12.791743ms)
prove median of 5: 24.211539ms (min 13.882166ms, max 77.636569ms)
period-1: evolve 500 seats: 629.597µs
period-1: derive 500 anchors (first bottom-tree build each, after evolve): 56.745066815s
period-1: register 500 anchors: 28.051927ms
period-1: re-touch 500 anchors (cached bottom tree): 280.036µs
done: N_c = 500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 900, run 1 (2026-12-19T18:33:58Z)

```
leios_cert_prove: committee N_c = 900, quorum = 675 (tau = 0.75 head-count proxy), n_p = 900, n_f = 674
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 900 seats: 6.555292415s
setup: derive 900 period-0 anchors (first bottom-tree build each): 102.706303322s
setup: register 900 period-0 anchors: 50.635234ms
setup: telescope params u=319 starts=28279
round 0: cast 900 votes on target block[0] (setup, not timed): 49.620101ms
round 0: prove=110.249742ms size=196662 B distinct votes=270 start=3022 verify=true (14.52052ms)
cross-check: round-0 size=196662 B, distinct=270 — matches #515 Measured table at N_c=900
round 1: cast 900 votes on target block[1] (setup, not timed): 49.387574ms
round 1: prove=10.414398ms size=195936 B distinct votes=269 start=584 verify=true (14.533822ms)
round 2: cast 900 votes on target block[2] (setup, not timed): 49.074156ms
round 2: prove=50.03409ms size=201018 B distinct votes=276 start=1137 verify=true (15.587147ms)
round 3: cast 900 votes on target block[3] (setup, not timed): 49.73253ms
round 3: prove=63.042519ms size=201744 B distinct votes=277 start=629 verify=true (15.483714ms)
round 4: cast 900 votes on target block[4] (setup, not timed): 50.202651ms
round 4: prove=72.020418ms size=195210 B distinct votes=268 start=1520 verify=true (14.434623ms)
prove median of 5: 63.042519ms (min 10.414398ms, max 110.249742ms)
period-1: evolve 900 seats: 1.344452ms
period-1: derive 900 anchors (first bottom-tree build each, after evolve): 109.622452821s
period-1: register 900 anchors: 52.586954ms
period-1: re-touch 900 anchors (cached bottom tree): 439.191µs
done: N_c = 900 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 900, run 2 (2026-12-19T18:37:32Z)

```
leios_cert_prove: committee N_c = 900, quorum = 675 (tau = 0.75 head-count proxy), n_p = 900, n_f = 674
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 900 seats: 6.39883546s
setup: derive 900 period-0 anchors (first bottom-tree build each): 98.763079858s
setup: register 900 period-0 anchors: 46.969052ms
setup: telescope params u=319 starts=28279
round 0: cast 900 votes on target block[0] (setup, not timed): 49.88125ms
round 0: prove=109.105886ms size=196662 B distinct votes=270 start=3022 verify=true (14.278063ms)
cross-check: round-0 size=196662 B, distinct=270 — matches #515 Measured table at N_c=900
round 1: cast 900 votes on target block[1] (setup, not timed): 48.637799ms
round 1: prove=10.254086ms size=195936 B distinct votes=269 start=584 verify=true (14.272399ms)
round 2: cast 900 votes on target block[2] (setup, not timed): 49.605938ms
round 2: prove=48.75364ms size=201018 B distinct votes=276 start=1137 verify=true (14.851727ms)
round 3: cast 900 votes on target block[3] (setup, not timed): 69.637054ms
round 3: prove=62.012559ms size=201744 B distinct votes=277 start=629 verify=true (15.049054ms)
round 4: cast 900 votes on target block[4] (setup, not timed): 48.154612ms
round 4: prove=69.104385ms size=195210 B distinct votes=268 start=1520 verify=true (14.171192ms)
prove median of 5: 62.012559ms (min 10.254086ms, max 109.105886ms)
period-1: evolve 900 seats: 1.264098ms
period-1: derive 900 anchors (first bottom-tree build each, after evolve): 103.92782792s
period-1: register 900 anchors: 53.675178ms
period-1: re-touch 900 anchors (cached bottom tree): 436.613µs
done: N_c = 900 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 1500, run 1 (2026-12-19T18:43:28Z)

```
leios_cert_prove: committee N_c = 1500, quorum = 1125 (tau = 0.75 head-count proxy), n_p = 1500, n_f = 1124
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 1500 seats: 10.79086236s
setup: derive 1500 period-0 anchors (first bottom-tree build each): 164.035000343s
setup: register 1500 period-0 anchors: 91.582302ms
setup: telescope params u=320 starts=18617
round 0: cast 1500 votes on target block[0] (setup, not timed): 80.649015ms
round 0: prove=18.296956ms size=209732 B distinct votes=288 start=276 verify=true (15.378759ms)
cross-check: round-0 size=209732 B, distinct=288 — matches #515 Measured table at N_c=1500
round 1: cast 1500 votes on target block[1] (setup, not timed): 79.890547ms
round 1: prove=18.266497ms size=209732 B distinct votes=288 start=561 verify=true (15.058577ms)
round 2: cast 1500 votes on target block[2] (setup, not timed): 79.254571ms
round 2: prove=20.752162ms size=210458 B distinct votes=289 start=482 verify=true (15.286289ms)
round 3: cast 1500 votes on target block[3] (setup, not timed): 81.762606ms
round 3: prove=21.200836ms size=213362 B distinct votes=293 start=171 verify=true (15.778421ms)
round 4: cast 1500 votes on target block[4] (setup, not timed): 82.05735ms
round 4: prove=14.793955ms size=211910 B distinct votes=291 start=537 verify=true (15.522285ms)
prove median of 5: 18.296956ms (min 14.793955ms, max 21.200836ms)
period-1: evolve 1500 seats: 1.863424ms
period-1: derive 1500 anchors (first bottom-tree build each, after evolve): 174.041417523s
period-1: register 1500 anchors: 91.87905ms
period-1: re-touch 1500 anchors (cached bottom tree): 1.097628ms
done: N_c = 1500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 1500, run 2 (2026-12-19T18:49:26Z)

```
leios_cert_prove: committee N_c = 1500, quorum = 1125 (tau = 0.75 head-count proxy), n_p = 1500, n_f = 1124
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 1500 seats: 11.450510127s
setup: derive 1500 period-0 anchors (first bottom-tree build each): 164.280158075s
setup: register 1500 period-0 anchors: 85.172762ms
setup: telescope params u=320 starts=18617
round 0: cast 1500 votes on target block[0] (setup, not timed): 80.893503ms
round 0: prove=17.76285ms size=209732 B distinct votes=288 start=276 verify=true (15.417687ms)
cross-check: round-0 size=209732 B, distinct=288 — matches #515 Measured table at N_c=1500
round 1: cast 1500 votes on target block[1] (setup, not timed): 102.774623ms
round 1: prove=18.62751ms size=209732 B distinct votes=288 start=561 verify=true (15.261682ms)
round 2: cast 1500 votes on target block[2] (setup, not timed): 100.817985ms
round 2: prove=21.155967ms size=210458 B distinct votes=289 start=482 verify=true (15.03208ms)
round 3: cast 1500 votes on target block[3] (setup, not timed): 81.877942ms
round 3: prove=26.221155ms size=213362 B distinct votes=293 start=171 verify=true (17.3383ms)
round 4: cast 1500 votes on target block[4] (setup, not timed): 81.487581ms
round 4: prove=14.384956ms size=211910 B distinct votes=291 start=537 verify=true (16.29352ms)
prove median of 5: 18.62751ms (min 14.384956ms, max 26.221155ms)
period-1: evolve 1500 seats: 2.134551ms
period-1: derive 1500 anchors (first bottom-tree build each, after evolve): 174.856085382s
period-1: register 1500 anchors: 93.415012ms
period-1: re-touch 1500 anchors (cached bottom tree): 1.139621ms
done: N_c = 1500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```
