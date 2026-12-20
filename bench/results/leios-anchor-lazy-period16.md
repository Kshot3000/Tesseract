# Lazy-first-touch anchor derivation at period 16 at Leios scales (issue #553, board #514)

Research record for issue #553, the lazy-first-touch period-16 counterpart of PR #554 (issue #549). Every Measured number below was produced by fresh runs of `examples/leios_cert_prove` on alien in this session; the raw output of each run is embedded verbatim at the end. The harness is the PR #552 harness (issue #548, `lazy_first_touch(n, c, period)`) extended with one extra call, `lazy_first_touch(n, &c, 16)` (commit `2a9b704`, +3 lines, additions-only; sequential and period-3/period-8 lazy phases untouched): fresh keys with the same deterministic seed pattern, `evolve_to(16)` with no intermediate `anchor_for`, one first-touch `anchor_for` at `16 * ROUNDS`, registration in a fresh `AnchorBook`, re-touch. The first bottom-tree touch therefore happens directly at period 16, unlike the sequential path in #549 that derived at every period up to 8 and then evolved eight more times.

## Recorded commit and environment

- Tree: `hermes/lazy-first-touch-period16-553` @ `2a9b70428867ed5448014a555183adbe6e32b95a`, stacked on `hermes/lazy-first-touch-548` @ `75f1762` (head of PR #552, OPEN/unmerged). The packet offered PR #547 head `f1499ff`, but `lazy_first_touch` only exists on #548's head, so this PR stacks on #552 and retargets to main when the stack merges.
- Runs: 2026-12-20T05:14:17Z to 2026-12-20T05:17:57Z (alien), Hermes seat. 2 invocations per scale x 4 scales (208 / 500 / 900 / 1,500 seats), 40 period-0 certificates, each asserted `verify=true`, and 8 round-0 cross-checks vs #515; 8 lazy period-16 first touches, all rc 0.
- Alien: WSL2 distro `octanode`, i9-11900KF, 6 visible CPUs / 31 GiB RAM, rustc 1.100.1 (20ddd0171 2026-11-25). Dedicated clone `/root/tesseract-553h` cloned from GitHub on the branch, head verified before the build. The resident GPU model stayed GPU-resident throughout; the bench is CPU-only and did not touch it.
- Command per invocation: `./target/release/examples/leios_cert_prove <N_c>` (built once with `cargo build --release --example leios_cert_prove`, rc 0).
- Timing: `std::time::Instant` (monotonic), single-threaded sequential loop, no CPU pinning.

## Results (Measured)

Per-scale medians are the median of the two invocation times (even count: mean of the two), computed from the verbatim runs below. Per-seat cost is the derive median divided by committee size. Delta is lazy period-16 median vs the PR #554 sequential period-16 median at the same scale (23.338449326 / 59.432483295 / 105.616302400 / 171.135483421 s for 208 / 500 / 900 / 1,500).

| N_c (seats) | lazy P16 run 1 | lazy P16 run 2 | lazy P16 median | ms/seat | evolve_to med | keygen med | register med | re-touch med | sequential P16 median #549 (Cited) | delta vs sequential |
|---|---|---|---|---|---|---|---|---|---|---|
| 208 | 23.379973677s | 23.088841605s | **23.234407641s** | 111.704 ms | 0.420 ms | 1459.021 ms | 11.818 ms | 0.135 ms | 23.338449326s | -0.45% |
| 500 | 56.951777906s | 55.496076778s | **56.223927342s** | 112.448 ms | 1.102 ms | 3492.871 ms | 37.151 ms | 0.285 ms | 59.432483295s | -5.40% |
| 900 | 106.013699082s | 118.413994017s | **112.213846550s** | 124.682 ms | 1.936 ms | 6358.988 ms | 54.204 ms | 0.528 ms | 105.616302400s | +6.25% |
| 1500 | 177.403209754s | 175.553698616s | **176.478454185s** | 117.652 ms | 3.559 ms | 10165.784 ms | 88.631 ms | 0.982 ms | 171.135483421s | +3.12% |

Lazy first-touch at period 16 is -5.40% to +6.25% versus the sequential period-16 medians at every scale. The sign is not uniform across scales, so no premium is claimed; the cause of any residual spread is Gap.

`evolve_to` itself is negligible (under 4 ms for the whole committee at every scale), as is registration (tens of ms total). The period-16 lazy re-touches cost at most 0.98 ms for the whole committee at every scale — orders of magnitude below the first derivation — re-confirming that the build is paid once per period, not per touch, on the lazy path as in #548.

Spread: the two lazy period-16 derive runs agree within 11.7% at every scale.

## Limits and Gaps

- Two runs per scale only; medians are the mean of two. No exclusive-access window (shared host, resident model).
- Only period 16 on the lazy path; periods beyond 16 stay **Gap** on both the lazy and sequential paths.
- Only the short-vote Telescope harness from #528. No claim is made about other certificate classes (full votes, ALBA lottery — see #515/#529) or about production KES parameters (this configuration uses 1,024 slots/period, not mainnet's 129,600).
- Mechanism for any lazy-vs-sequential delta stays **Gap** (see above), as it did for #548's period-8 premium.

## Verbatim run output

### N_c = 208, run 1 (2026-12-20T05:14:39Z)

```
leios_cert_prove: committee N_c = 208, quorum = 156 (tau = 0.75 head-count proxy), n_p = 208, n_f = 155
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 208 seats: 1.480226152s
setup: derive 208 period-0 anchors (first bottom-tree build each): 22.049767962s
setup: register 208 period-0 anchors: 11.698901ms
setup: telescope params u=314 starts=18516
round 0: cast 208 votes on target block[0] (setup, not timed): 11.129862ms
round 0: prove=14.909769ms size=117518 B distinct votes=161 start=146 verify=true (8.575854ms)
cross-check: round-0 size=117518 B, distinct=161 — matches #515 Measured table at N_c=208
round 1: cast 208 votes on target block[1] (setup, not timed): 10.763338ms
round 1: prove=36.055273ms size=121148 B distinct votes=166 start=456 verify=true (8.196183ms)
round 2: cast 208 votes on target block[2] (setup, not timed): 10.622648ms
round 2: prove=15.829481ms size=117518 B distinct votes=161 start=463 verify=true (8.056486ms)
round 3: cast 208 votes on target block[3] (setup, not timed): 11.734053ms
round 3: prove=20.257351ms size=122600 B distinct votes=168 start=743 verify=true (8.575388ms)
round 4: cast 208 votes on target block[4] (setup, not timed): 10.839795ms
round 4: prove=15.717365ms size=122600 B distinct votes=168 start=152 verify=true (9.29781ms)
prove median of 5: 15.829481ms (min 14.909769ms, max 36.055273ms)
period-1: evolve 208 seats: 473.768µs
period-1: derive 208 anchors (first bottom-tree build each, after evolve): 23.168639321s
period-1: register 208 anchors: 10.460592ms
period-1: re-touch 208 anchors (cached bottom tree): 98.051µs
period-2: evolve 208 seats: 342.163µs
period-2: derive 208 anchors (first bottom-tree build each, after second evolve): 23.173927671s
period-2: register 208 anchors: 11.965935ms
period-2: re-touch 208 anchors (cached bottom tree): 96.038µs
period-3: evolve 208 seats: 230.614µs
period-3: derive 208 anchors (first bottom-tree build each, after third evolve): 22.938122708s
period-3: register 208 anchors: 11.386417ms
period-3: re-touch 208 anchors (cached bottom tree): 125.738µs
period-8: evolve 208 seats five times (periods 4-8, no derivation in between): 615.641µs
period-8: derive 208 anchors (first bottom-tree build each, after five evolves): 22.557566102s
period-8: register 208 anchors: 10.626654ms
period-8: re-touch 208 anchors (cached bottom tree): 103.271µs
lazy-period-3: keygen 208 fresh seats: 1.460474128s
lazy-period-3: evolve_to 208 seats (no derivation in between): 81.771µs
lazy-period-3: derive 208 anchors (first touch, after evolve_to): 22.393266491s
lazy-period-3: register 208 anchors: 12.776112ms
lazy-period-3: re-touch 208 anchors (cached bottom tree): 111.587µs
lazy-period-8: keygen 208 fresh seats: 1.385777437s
lazy-period-8: evolve_to 208 seats (no derivation in between): 207.359µs
lazy-period-8: derive 208 anchors (first touch, after evolve_to): 23.529035062s
lazy-period-8: register 208 anchors: 11.155657ms
lazy-period-8: re-touch 208 anchors (cached bottom tree): 111.047µs
lazy-period-16: keygen 208 fresh seats: 1.409019856s
lazy-period-16: evolve_to 208 seats (no derivation in between): 427.019µs
lazy-period-16: derive 208 anchors (first touch, after evolve_to): 23.379973677s
lazy-period-16: register 208 anchors: 11.707357ms
lazy-period-16: re-touch 208 anchors (cached bottom tree): 112.986µs
done: N_c = 208 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 208, run 2 (2026-12-20T05:17:57Z)

```
leios_cert_prove: committee N_c = 208, quorum = 156 (tau = 0.75 head-count proxy), n_p = 208, n_f = 155
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 208 seats: 1.465932641s
setup: derive 208 period-0 anchors (first bottom-tree build each): 21.952676295s
setup: register 208 period-0 anchors: 11.720467ms
setup: telescope params u=314 starts=18516
round 0: cast 208 votes on target block[0] (setup, not timed): 11.446042ms
round 0: prove=14.739511ms size=117518 B distinct votes=161 start=146 verify=true (8.708835ms)
cross-check: round-0 size=117518 B, distinct=161 — matches #515 Measured table at N_c=208
round 1: cast 208 votes on target block[1] (setup, not timed): 10.969102ms
round 1: prove=36.232677ms size=121148 B distinct votes=166 start=456 verify=true (8.817199ms)
round 2: cast 208 votes on target block[2] (setup, not timed): 11.063835ms
round 2: prove=16.111692ms size=117518 B distinct votes=161 start=463 verify=true (8.275106ms)
round 3: cast 208 votes on target block[3] (setup, not timed): 11.020374ms
round 3: prove=36.134925ms size=122600 B distinct votes=168 start=743 verify=true (11.785694ms)
round 4: cast 208 votes on target block[4] (setup, not timed): 11.204621ms
round 4: prove=15.930603ms size=122600 B distinct votes=168 start=152 verify=true (8.702765ms)
prove median of 5: 16.111692ms (min 14.739511ms, max 36.232677ms)
period-1: evolve 208 seats: 379.626µs
period-1: derive 208 anchors (first bottom-tree build each, after evolve): 23.48942152s
period-1: register 208 anchors: 12.692497ms
period-1: re-touch 208 anchors (cached bottom tree): 110.609µs
period-2: evolve 208 seats: 284.913µs
period-2: derive 208 anchors (first bottom-tree build each, after second evolve): 23.621363093s
period-2: register 208 anchors: 10.466321ms
period-2: re-touch 208 anchors (cached bottom tree): 118.529µs
period-3: evolve 208 seats: 239.505µs
period-3: derive 208 anchors (first bottom-tree build each, after third evolve): 22.566748597s
period-3: register 208 anchors: 10.991926ms
period-3: re-touch 208 anchors (cached bottom tree): 111.541µs
period-8: evolve 208 seats five times (periods 4-8, no derivation in between): 357.744µs
period-8: derive 208 anchors (first bottom-tree build each, after five evolves): 22.71957143s
period-8: register 208 anchors: 10.805268ms
period-8: re-touch 208 anchors (cached bottom tree): 129.494µs
lazy-period-3: keygen 208 fresh seats: 1.429494649s
lazy-period-3: evolve_to 208 seats (no derivation in between): 174.573µs
lazy-period-3: derive 208 anchors (first touch, after evolve_to): 22.220891406s
lazy-period-3: register 208 anchors: 11.554518ms
lazy-period-3: re-touch 208 anchors (cached bottom tree): 133.189µs
lazy-period-8: keygen 208 fresh seats: 1.4105196s
lazy-period-8: evolve_to 208 seats (no derivation in between): 220.632µs
lazy-period-8: derive 208 anchors (first touch, after evolve_to): 23.475545079s
lazy-period-8: register 208 anchors: 11.516788ms
lazy-period-8: re-touch 208 anchors (cached bottom tree): 112.938µs
lazy-period-16: keygen 208 fresh seats: 1.50902152s
lazy-period-16: evolve_to 208 seats (no derivation in between): 413.353µs
lazy-period-16: derive 208 anchors (first touch, after evolve_to): 23.088841605s
lazy-period-16: register 208 anchors: 11.928008ms
lazy-period-16: re-touch 208 anchors (cached bottom tree): 157.963µs
done: N_c = 208 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 500, run 1 (2026-12-20T05:21:13Z)

```
leios_cert_prove: committee N_c = 500, quorum = 375 (tau = 0.75 head-count proxy), n_p = 500, n_f = 374
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 500 seats: 3.663500325s
setup: derive 500 period-0 anchors (first bottom-tree build each): 52.500293963s
setup: register 500 period-0 anchors: 25.051888ms
setup: telescope params u=318 starts=18583
round 0: cast 500 votes on target block[0] (setup, not timed): 26.189613ms
round 0: prove=28.891524ms size=171976 B distinct votes=236 start=957 verify=true (12.156562ms)
cross-check: round-0 size=171976 B, distinct=236 — matches #515 Measured table at N_c=500
round 1: cast 500 votes on target block[1] (setup, not timed): 26.006057ms
round 1: prove=14.845524ms size=174154 B distinct votes=239 start=493 verify=true (12.623724ms)
round 2: cast 500 votes on target block[2] (setup, not timed): 31.908179ms
round 2: prove=27.037522ms size=169798 B distinct votes=233 start=488 verify=true (11.957056ms)
round 3: cast 500 votes on target block[3] (setup, not timed): 25.597935ms
round 3: prove=23.624651ms size=172702 B distinct votes=237 start=629 verify=true (12.473554ms)
round 4: cast 500 votes on target block[4] (setup, not timed): 26.643248ms
round 4: prove=68.949206ms size=178510 B distinct votes=245 start=1521 verify=true (12.660856ms)
prove median of 5: 27.037522ms (min 14.845524ms, max 68.949206ms)
period-1: evolve 500 seats: 779.678µs
period-1: derive 500 anchors (first bottom-tree build each, after evolve): 55.237878919s
period-1: register 500 anchors: 28.608546ms
period-1: re-touch 500 anchors (cached bottom tree): 226.291µs
period-2: evolve 500 seats: 986.624µs
period-2: derive 500 anchors (first bottom-tree build each, after second evolve): 54.870171989s
period-2: register 500 anchors: 28.584373ms
period-2: re-touch 500 anchors (cached bottom tree): 256.918µs
period-3: evolve 500 seats: 541.992µs
period-3: derive 500 anchors (first bottom-tree build each, after third evolve): 54.883525691s
period-3: register 500 anchors: 29.094614ms
period-3: re-touch 500 anchors (cached bottom tree): 244.589µs
period-8: evolve 500 seats five times (periods 4-8, no derivation in between): 769.771µs
period-8: derive 500 anchors (first bottom-tree build each, after five evolves): 54.615276292s
period-8: register 500 anchors: 26.731232ms
period-8: re-touch 500 anchors (cached bottom tree): 335.888µs
lazy-period-3: keygen 500 fresh seats: 3.443207542s
lazy-period-3: evolve_to 500 seats (no derivation in between): 193.611µs
lazy-period-3: derive 500 anchors (first touch, after evolve_to): 53.017328105s
lazy-period-3: register 500 anchors: 27.177514ms
lazy-period-3: re-touch 500 anchors (cached bottom tree): 297.542µs
lazy-period-8: keygen 500 fresh seats: 3.481143356s
lazy-period-8: evolve_to 500 seats (no derivation in between): 517.831µs
lazy-period-8: derive 500 anchors (first touch, after evolve_to): 56.465585033s
lazy-period-8: register 500 anchors: 28.341981ms
lazy-period-8: re-touch 500 anchors (cached bottom tree): 256.018µs
lazy-period-16: keygen 500 fresh seats: 3.428591484s
lazy-period-16: evolve_to 500 seats (no derivation in between): 1.018968ms
lazy-period-16: derive 500 anchors (first touch, after evolve_to): 56.951777906s
lazy-period-16: register 500 anchors: 46.453408ms
lazy-period-16: re-touch 500 anchors (cached bottom tree): 277.332µs
done: N_c = 500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 500, run 2 (2026-12-20T05:29:07Z)

```
leios_cert_prove: committee N_c = 500, quorum = 375 (tau = 0.75 head-count proxy), n_p = 500, n_f = 374
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 500 seats: 3.458589806s
setup: derive 500 period-0 anchors (first bottom-tree build each): 54.084064741s
setup: register 500 period-0 anchors: 24.721394ms
setup: telescope params u=318 starts=18583
round 0: cast 500 votes on target block[0] (setup, not timed): 26.274714ms
round 0: prove=29.227784ms size=171976 B distinct votes=236 start=957 verify=true (12.082931ms)
cross-check: round-0 size=171976 B, distinct=236 — matches #515 Measured table at N_c=500
round 1: cast 500 votes on target block[1] (setup, not timed): 26.3841ms
round 1: prove=15.643854ms size=174154 B distinct votes=239 start=493 verify=true (12.611025ms)
round 2: cast 500 votes on target block[2] (setup, not timed): 26.659906ms
round 2: prove=14.166257ms size=169798 B distinct votes=233 start=488 verify=true (12.253558ms)
round 3: cast 500 votes on target block[3] (setup, not timed): 25.840368ms
round 3: prove=23.981594ms size=172702 B distinct votes=237 start=629 verify=true (12.378039ms)
round 4: cast 500 votes on target block[4] (setup, not timed): 26.582551ms
round 4: prove=69.114132ms size=178510 B distinct votes=245 start=1521 verify=true (12.534152ms)
prove median of 5: 23.981594ms (min 14.166257ms, max 69.114132ms)
period-1: evolve 500 seats: 641.449µs
period-1: derive 500 anchors (first bottom-tree build each, after evolve): 55.58816782s
period-1: register 500 anchors: 27.989282ms
period-1: re-touch 500 anchors (cached bottom tree): 250.675µs
period-2: evolve 500 seats: 717.579µs
period-2: derive 500 anchors (first bottom-tree build each, after second evolve): 55.169657728s
period-2: register 500 anchors: 28.990194ms
period-2: re-touch 500 anchors (cached bottom tree): 247.86µs
period-3: evolve 500 seats: 549.843µs
period-3: derive 500 anchors (first bottom-tree build each, after third evolve): 56.799102274s
period-3: register 500 anchors: 25.459407ms
period-3: re-touch 500 anchors (cached bottom tree): 272.384µs
period-8: evolve 500 seats five times (periods 4-8, no derivation in between): 890.6µs
period-8: derive 500 anchors (first bottom-tree build each, after five evolves): 55.212614319s
period-8: register 500 anchors: 25.188501ms
period-8: re-touch 500 anchors (cached bottom tree): 263.756µs
lazy-period-3: keygen 500 fresh seats: 3.599684474s
lazy-period-3: evolve_to 500 seats (no derivation in between): 205.147µs
lazy-period-3: derive 500 anchors (first touch, after evolve_to): 52.551789317s
lazy-period-3: register 500 anchors: 26.168219ms
lazy-period-3: re-touch 500 anchors (cached bottom tree): 360.25µs
lazy-period-8: keygen 500 fresh seats: 3.534803494s
lazy-period-8: evolve_to 500 seats (no derivation in between): 658.272µs
lazy-period-8: derive 500 anchors (first touch, after evolve_to): 55.712206796s
lazy-period-8: register 500 anchors: 29.443787ms
lazy-period-8: re-touch 500 anchors (cached bottom tree): 286.957µs
lazy-period-16: keygen 500 fresh seats: 3.557150794s
lazy-period-16: evolve_to 500 seats (no derivation in between): 1.185747ms
lazy-period-16: derive 500 anchors (first touch, after evolve_to): 55.496076778s
lazy-period-16: register 500 anchors: 27.849515ms
lazy-period-16: re-touch 500 anchors (cached bottom tree): 292.104µs
done: N_c = 500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 900, run 1 (2026-12-20T05:37:01Z)

```
leios_cert_prove: committee N_c = 900, quorum = 675 (tau = 0.75 head-count proxy), n_p = 900, n_f = 674
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 900 seats: 6.19585073s
setup: derive 900 period-0 anchors (first bottom-tree build each): 97.948852699s
setup: register 900 period-0 anchors: 48.966461ms
setup: telescope params u=319 starts=28279
round 0: cast 900 votes on target block[0] (setup, not timed): 54.956147ms
round 0: prove=109.877495ms size=196662 B distinct votes=270 start=3022 verify=true (14.277812ms)
cross-check: round-0 size=196662 B, distinct=270 — matches #515 Measured table at N_c=900
round 1: cast 900 votes on target block[1] (setup, not timed): 47.603415ms
round 1: prove=9.992644ms size=195936 B distinct votes=269 start=584 verify=true (14.10386ms)
round 2: cast 900 votes on target block[2] (setup, not timed): 48.582195ms
round 2: prove=49.439827ms size=201018 B distinct votes=276 start=1137 verify=true (14.325121ms)
round 3: cast 900 votes on target block[3] (setup, not timed): 48.412728ms
round 3: prove=67.919213ms size=201744 B distinct votes=277 start=629 verify=true (18.156634ms)
round 4: cast 900 votes on target block[4] (setup, not timed): 48.48149ms
round 4: prove=74.885068ms size=195210 B distinct votes=268 start=1520 verify=true (21.185338ms)
prove median of 5: 67.919213ms (min 9.992644ms, max 109.877495ms)
period-1: evolve 900 seats: 1.353005ms
period-1: derive 900 anchors (first bottom-tree build each, after evolve): 101.991889126s
period-1: register 900 anchors: 52.953991ms
period-1: re-touch 900 anchors (cached bottom tree): 678.138µs
period-2: evolve 900 seats: 1.339963ms
period-2: derive 900 anchors (first bottom-tree build each, after second evolve): 103.47848857s
period-2: register 900 anchors: 51.473539ms
period-2: re-touch 900 anchors (cached bottom tree): 512.722µs
period-3: evolve 900 seats: 1.040318ms
period-3: derive 900 anchors (first bottom-tree build each, after third evolve): 100.823003297s
period-3: register 900 anchors: 52.453832ms
period-3: re-touch 900 anchors (cached bottom tree): 572.627µs
period-8: evolve 900 seats five times (periods 4-8, no derivation in between): 1.825625ms
period-8: derive 900 anchors (first bottom-tree build each, after five evolves): 99.92798034s
period-8: register 900 anchors: 46.29703ms
period-8: re-touch 900 anchors (cached bottom tree): 559.101µs
lazy-period-3: keygen 900 fresh seats: 6.179895092s
lazy-period-3: evolve_to 900 seats (no derivation in between): 404.493µs
lazy-period-3: derive 900 anchors (first touch, after evolve_to): 99.239993461s
lazy-period-3: register 900 anchors: 48.64069ms
lazy-period-3: re-touch 900 anchors (cached bottom tree): 584.152µs
lazy-period-8: keygen 900 fresh seats: 6.164487744s
lazy-period-8: evolve_to 900 seats (no derivation in between): 1.002762ms
lazy-period-8: derive 900 anchors (first touch, after evolve_to): 103.254219968s
lazy-period-8: register 900 anchors: 52.561103ms
lazy-period-8: re-touch 900 anchors (cached bottom tree): 648.054µs
lazy-period-16: keygen 900 fresh seats: 6.212021255s
lazy-period-16: evolve_to 900 seats (no derivation in between): 1.967811ms
lazy-period-16: derive 900 anchors (first touch, after evolve_to): 106.013699082s
lazy-period-16: register 900 anchors: 48.761902ms
lazy-period-16: re-touch 900 anchors (cached bottom tree): 613.594µs
done: N_c = 900 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 900, run 2 (2026-12-20T05:51:36Z)

```
leios_cert_prove: committee N_c = 900, quorum = 675 (tau = 0.75 head-count proxy), n_p = 900, n_f = 674
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 900 seats: 6.443181651s
setup: derive 900 period-0 anchors (first bottom-tree build each): 98.24467526s
setup: register 900 period-0 anchors: 46.517637ms
setup: telescope params u=319 starts=28279
round 0: cast 900 votes on target block[0] (setup, not timed): 47.380984ms
round 0: prove=124.288359ms size=196662 B distinct votes=270 start=3022 verify=true (14.252051ms)
cross-check: round-0 size=196662 B, distinct=270 — matches #515 Measured table at N_c=900
round 1: cast 900 votes on target block[1] (setup, not timed): 48.769681ms
round 1: prove=10.387024ms size=195936 B distinct votes=269 start=584 verify=true (13.890527ms)
round 2: cast 900 votes on target block[2] (setup, not timed): 48.35256ms
round 2: prove=48.740507ms size=201018 B distinct votes=276 start=1137 verify=true (15.294675ms)
round 3: cast 900 votes on target block[3] (setup, not timed): 47.441975ms
round 3: prove=60.449481ms size=201744 B distinct votes=277 start=629 verify=true (14.426217ms)
round 4: cast 900 votes on target block[4] (setup, not timed): 47.358936ms
round 4: prove=89.245747ms size=195210 B distinct votes=268 start=1520 verify=true (13.659359ms)
prove median of 5: 60.449481ms (min 10.387024ms, max 124.288359ms)
period-1: evolve 900 seats: 1.402672ms
period-1: derive 900 anchors (first bottom-tree build each, after evolve): 103.036768146s
period-1: register 900 anchors: 52.773042ms
period-1: re-touch 900 anchors (cached bottom tree): 433.353µs
period-2: evolve 900 seats: 1.027427ms
period-2: derive 900 anchors (first bottom-tree build each, after second evolve): 105.696819159s
period-2: register 900 anchors: 55.025359ms
period-2: re-touch 900 anchors (cached bottom tree): 552.248µs
period-3: evolve 900 seats: 1.061084ms
period-3: derive 900 anchors (first bottom-tree build each, after third evolve): 109.108892664s
period-3: register 900 anchors: 46.518048ms
period-3: re-touch 900 anchors (cached bottom tree): 486.653µs
period-8: evolve 900 seats five times (periods 4-8, no derivation in between): 1.61142ms
period-8: derive 900 anchors (first bottom-tree build each, after five evolves): 110.289163363s
period-8: register 900 anchors: 75.430897ms
period-8: re-touch 900 anchors (cached bottom tree): 724.57µs
lazy-period-3: keygen 900 fresh seats: 6.574935575s
lazy-period-3: evolve_to 900 seats (no derivation in between): 350.089µs
lazy-period-3: derive 900 anchors (first touch, after evolve_to): 109.060254659s
lazy-period-3: register 900 anchors: 50.486567ms
lazy-period-3: re-touch 900 anchors (cached bottom tree): 507.074µs
lazy-period-8: keygen 900 fresh seats: 6.564791488s
lazy-period-8: evolve_to 900 seats (no derivation in between): 1.134017ms
lazy-period-8: derive 900 anchors (first touch, after evolve_to): 112.570186424s
lazy-period-8: register 900 anchors: 48.532424ms
lazy-period-8: re-touch 900 anchors (cached bottom tree): 678.432µs
lazy-period-16: keygen 900 fresh seats: 6.505954909s
lazy-period-16: evolve_to 900 seats (no derivation in between): 1.903622ms
lazy-period-16: derive 900 anchors (first touch, after evolve_to): 118.413994017s
lazy-period-16: register 900 anchors: 59.645784ms
lazy-period-16: re-touch 900 anchors (cached bottom tree): 442.412µs
done: N_c = 900 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 1500, run 1 (2026-12-20T06:07:10Z)

```
leios_cert_prove: committee N_c = 1500, quorum = 1125 (tau = 0.75 head-count proxy), n_p = 1500, n_f = 1124
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 1500 seats: 11.470054684s
setup: derive 1500 period-0 anchors (first bottom-tree build each): 171.85965861s
setup: register 1500 period-0 anchors: 100.846411ms
setup: telescope params u=320 starts=18617
round 0: cast 1500 votes on target block[0] (setup, not timed): 87.862658ms
round 0: prove=19.058691ms size=209732 B distinct votes=288 start=276 verify=true (15.499073ms)
cross-check: round-0 size=209732 B, distinct=288 — matches #515 Measured table at N_c=1500
round 1: cast 1500 votes on target block[1] (setup, not timed): 79.273706ms
round 1: prove=18.455342ms size=209732 B distinct votes=288 start=561 verify=true (15.008476ms)
round 2: cast 1500 votes on target block[2] (setup, not timed): 78.528927ms
round 2: prove=35.36353ms size=210458 B distinct votes=289 start=482 verify=true (15.011656ms)
round 3: cast 1500 votes on target block[3] (setup, not timed): 78.189237ms
round 3: prove=37.505943ms size=213362 B distinct votes=293 start=171 verify=true (35.550824ms)
round 4: cast 1500 votes on target block[4] (setup, not timed): 79.859284ms
round 4: prove=14.786726ms size=211910 B distinct votes=291 start=537 verify=true (15.617631ms)
prove median of 5: 19.058691ms (min 14.786726ms, max 37.505943ms)
period-1: evolve 1500 seats: 1.826672ms
period-1: derive 1500 anchors (first bottom-tree build each, after evolve): 173.625256833s
period-1: register 1500 anchors: 88.465378ms
period-1: re-touch 1500 anchors (cached bottom tree): 965.459µs
period-2: evolve 1500 seats: 2.163284ms
period-2: derive 1500 anchors (first bottom-tree build each, after second evolve): 196.663840299s
period-2: register 1500 anchors: 88.154659ms
period-2: re-touch 1500 anchors (cached bottom tree): 870.558µs
period-3: evolve 1500 seats: 1.933624ms
period-3: derive 1500 anchors (first bottom-tree build each, after third evolve): 181.168302356s
period-3: register 1500 anchors: 89.559057ms
period-3: re-touch 1500 anchors (cached bottom tree): 1.074958ms
period-8: evolve 1500 seats five times (periods 4-8, no derivation in between): 3.184824ms
period-8: derive 1500 anchors (first bottom-tree build each, after five evolves): 225.481373156s
period-8: register 1500 anchors: 89.697693ms
period-8: re-touch 1500 anchors (cached bottom tree): 888.079µs
lazy-period-3: keygen 1500 fresh seats: 10.673107381s
lazy-period-3: evolve_to 1500 seats (no derivation in between): 622.403µs
lazy-period-3: derive 1500 anchors (first touch, after evolve_to): 161.759888364s
lazy-period-3: register 1500 anchors: 74.713633ms
lazy-period-3: re-touch 1500 anchors (cached bottom tree): 1.120275ms
lazy-period-8: keygen 1500 fresh seats: 10.153238733s
lazy-period-8: evolve_to 1500 seats (no derivation in between): 2.083231ms
lazy-period-8: derive 1500 anchors (first touch, after evolve_to): 174.756527167s
lazy-period-8: register 1500 anchors: 88.57604ms
lazy-period-8: re-touch 1500 anchors (cached bottom tree): 744.748µs
lazy-period-16: keygen 1500 fresh seats: 10.050327237s
lazy-period-16: evolve_to 1500 seats (no derivation in between): 3.585554ms
lazy-period-16: derive 1500 anchors (first touch, after evolve_to): 177.403209754s
lazy-period-16: register 1500 anchors: 80.947384ms
lazy-period-16: re-touch 1500 anchors (cached bottom tree): 1.084323ms
done: N_c = 1500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

### N_c = 1500, run 2 (2026-12-20T06:33:23Z)

```
leios_cert_prove: committee N_c = 1500, quorum = 1125 (tau = 0.75 head-count proxy), n_p = 1500, n_f = 1124
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 1500 seats: 10.660085098s
setup: derive 1500 period-0 anchors (first bottom-tree build each): 160.222632694s
setup: register 1500 period-0 anchors: 83.026621ms
setup: telescope params u=320 starts=18617
round 0: cast 1500 votes on target block[0] (setup, not timed): 78.251416ms
round 0: prove=18.274945ms size=209732 B distinct votes=288 start=276 verify=true (14.735308ms)
cross-check: round-0 size=209732 B, distinct=288 — matches #515 Measured table at N_c=1500
round 1: cast 1500 votes on target block[1] (setup, not timed): 78.506709ms
round 1: prove=21.736665ms size=209732 B distinct votes=288 start=561 verify=true (15.42751ms)
round 2: cast 1500 votes on target block[2] (setup, not timed): 79.113412ms
round 2: prove=21.226867ms size=210458 B distinct votes=289 start=482 verify=true (14.533214ms)
round 3: cast 1500 votes on target block[3] (setup, not timed): 78.7108ms
round 3: prove=21.699575ms size=213362 B distinct votes=293 start=171 verify=true (15.387159ms)
round 4: cast 1500 votes on target block[4] (setup, not timed): 79.324056ms
round 4: prove=14.951711ms size=211910 B distinct votes=291 start=537 verify=true (14.745313ms)
prove median of 5: 21.226867ms (min 14.951711ms, max 21.736665ms)
period-1: evolve 1500 seats: 2.18934ms
period-1: derive 1500 anchors (first bottom-tree build each, after evolve): 169.245545159s
period-1: register 1500 anchors: 87.605094ms
period-1: re-touch 1500 anchors (cached bottom tree): 825.81µs
period-2: evolve 1500 seats: 2.24974ms
period-2: derive 1500 anchors (first bottom-tree build each, after second evolve): 169.648910397s
period-2: register 1500 anchors: 87.058753ms
period-2: re-touch 1500 anchors (cached bottom tree): 829.88µs
period-3: evolve 1500 seats: 2.639394ms
period-3: derive 1500 anchors (first bottom-tree build each, after third evolve): 172.470494902s
period-3: register 1500 anchors: 75.040633ms
period-3: re-touch 1500 anchors (cached bottom tree): 1.159971ms
period-8: evolve 1500 seats five times (periods 4-8, no derivation in between): 3.454895ms
period-8: derive 1500 anchors (first bottom-tree build each, after five evolves): 167.353080234s
period-8: register 1500 anchors: 78.551379ms
period-8: re-touch 1500 anchors (cached bottom tree): 861.644µs
lazy-period-3: keygen 1500 fresh seats: 10.433528732s
lazy-period-3: evolve_to 1500 seats (no derivation in between): 670.865µs
lazy-period-3: derive 1500 anchors (first touch, after evolve_to): 162.513281213s
lazy-period-3: register 1500 anchors: 77.339486ms
lazy-period-3: re-touch 1500 anchors (cached bottom tree): 950.414µs
lazy-period-8: keygen 1500 fresh seats: 10.595005243s
lazy-period-8: evolve_to 1500 seats (no derivation in between): 1.818909ms
lazy-period-8: derive 1500 anchors (first touch, after evolve_to): 174.118422684s
lazy-period-8: register 1500 anchors: 124.928885ms
lazy-period-8: re-touch 1500 anchors (cached bottom tree): 1.09333ms
lazy-period-16: keygen 1500 fresh seats: 10.281241409s
lazy-period-16: evolve_to 1500 seats (no derivation in between): 3.532428ms
lazy-period-16: derive 1500 anchors (first touch, after evolve_to): 175.553698616s
lazy-period-16: register 1500 anchors: 96.314892ms
lazy-period-16: re-touch 1500 anchors (cached bottom tree): 880.464µs
done: N_c = 1500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
```

