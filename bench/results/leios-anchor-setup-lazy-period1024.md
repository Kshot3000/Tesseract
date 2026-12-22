# Lazy-first-touch anchor derivation at period 1024 at Leios scales (issue #590)

Measured on alien (WSL2 `octanode`, host i9-11900KF), Hermes seat. Branch `hermes/leios-anchor-lazy-period1024-590` @ 7ada919c22b086499982221049b2a44623d53c0d, stacked on PR #594 (`hermes/leios-anchor-period1024-587` @ c0c5161). Adds `lazy_first_touch(n, &c, 1024)` to `examples/leios_cert_prove.rs` (additions only): fresh keys with the same deterministic seed pattern, `evolve_to(1024)` with no intermediate `anchor_for`, one first-touch `anchor_for` at `1024 * ROUNDS`, registration in a fresh `AnchorBook`, re-touch. The function is ported verbatim from PR #579 (`hermes/lazy-first-touch-period128-574` @ 90dd66f, itself ported unchanged from the lazy chain 459bf79); sequential phases are untouched. `PERIODS` is already 1025 on this base, so period 1024 is reachable.

- Runs: probe at N_c=208 (`/root/590-probe-208.log`, lazy-period-1024 derive 21.86702179s, all 5 certificates verified true), then 2 invocations per scale x 4 scales (208 / 500 / 900 / 1,500 seats), 2026-12-21T21:00:39Z to 2026-12-22T00:01:33Z, dedicated clone `/root/tesseract-590z-hermes` at 7ada919. Every sweep invocation RC 0 recorded in `/root/590-master.log` (SWEEP_DONE, closing head 7ada919), every run ends with its `done:` line reporting all 5 certificates verified true, every run carries a round-0 cross-check vs #515. Raw logs: `/root/590-probe-208.log`, `/root/590-N<N>-run<K>.log`.
- Command per invocation: `./target/release/examples/leios_cert_prove <N_c>` (built once with `cargo build --release --example leios_cert_prove`).
- Per-scale medians are the median of the two invocation times (even count: mean of the two), computed from the phase times below. Per-seat cost is the derive median divided by committee size. Delta is the lazy period-1024 median vs the PR #594 sequential period-1024 median at the same scale (23.986204487 / 54.587083190 / 97.211796530 / 163.256241754 s for 208 / 500 / 900 / 1,500).

## Derive medians

| N_c (seats) | lazy P1024 run 1 | lazy P1024 run 2 | lazy P1024 median | ms/seat | evolve_to med | keygen med | register med | re-touch med | sequential P1024 median #587 (Cited) | delta vs sequential |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 208 | 21.852626054s | 22.041066137s | **21.946846095s** | 105.514 ms | 30.511 ms | 21922.566 ms | 14.491 ms | 0.246 ms | 23.986204487s | -8.50% |
| 500 | 56.119594741s | 58.59663655s | **57.358115645s** | 114.716 ms | 72.857 ms | 54996.497 ms | 26.969 ms | 0.571 ms | 54.587083190s | +5.08% |
| 900 | 111.094500464s | 103.932717317s | **107.513608890s** | 119.460 ms | 129.796 ms | 101076.232 ms | 49.842 ms | 1.509 ms | 97.211796530s | +10.60% |
| 1500 | 186.313511556s | 172.653727636s | **179.483619596s** | 119.656 ms | 221.551 ms | 169408.345 ms | 88.939 ms | 1.721 ms | 163.256241754s | +9.94% |

Lazy first-touch deltas vs sequential period 1024 range -8.50% to 10.60% with sign not uniform across scales; the magnitude varies by scale and the mechanism stays Gap.

`evolve_to` itself is negligible (30.511 ms to 221.551 ms for the whole committee), and registration stays at or below 88.939 ms for the whole committee at every scale. Re-touches cost at most 1.721 ms for the whole committee at every scale - orders of magnitude below the first derivation - re-confirming that the build is paid once per period, not per touch, on the lazy path.

## Limits and Gaps

- Two runs per scale only; medians are the mean of two. No exclusive-access window (shared host, resident model).
- Only period 1024 on the lazy path in this packet; periods beyond 1024 stay **Gap** on both the lazy and sequential paths.
- Only the short-vote Telescope harness from #528. No claim is made about other certificate classes (full votes, ALBA lottery - see #515/#529) or about production KES parameters (this configuration uses 1,024 slots/period, not mainnet's 129,600).
- Mechanism for any lazy-vs-sequential delta stays **Gap**, as it did for #548, #553, #556, #566, #574, #580, and #584.

## Phase times extracted from raw logs (units normalized to seconds)

### N_c = 208, run 1

lazy-period-1024: keygen 208 fresh seats: 22.224268388s
lazy-period-1024: evolve_to 208 seats (no derivation in between): 0.030988481s
lazy-period-1024: derive 208 anchors (first touch, after evolve_to): 21.852626054s
lazy-period-1024: register 208 anchors: 0.017979840s
lazy-period-1024: re-touch 208 anchors (cached bottom tree): 0.000220631s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 208, run 2

lazy-period-1024: keygen 208 fresh seats: 21.620864507s
lazy-period-1024: evolve_to 208 seats (no derivation in between): 0.030032822s
lazy-period-1024: derive 208 anchors (first touch, after evolve_to): 22.041066137s
lazy-period-1024: register 208 anchors: 0.011002872s
lazy-period-1024: re-touch 208 anchors (cached bottom tree): 0.000270839s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 1

lazy-period-1024: keygen 500 fresh seats: 53.101119435s
lazy-period-1024: evolve_to 500 seats (no derivation in between): 0.071441907s
lazy-period-1024: derive 500 anchors (first touch, after evolve_to): 56.119594741s
lazy-period-1024: register 500 anchors: 0.026478689s
lazy-period-1024: re-touch 500 anchors (cached bottom tree): 0.000590273s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 2

lazy-period-1024: keygen 500 fresh seats: 56.891875506s
lazy-period-1024: evolve_to 500 seats (no derivation in between): 0.074271952s
lazy-period-1024: derive 500 anchors (first touch, after evolve_to): 58.596636550s
lazy-period-1024: register 500 anchors: 0.027459570s
lazy-period-1024: re-touch 500 anchors (cached bottom tree): 0.000550963s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 1

lazy-period-1024: keygen 900 fresh seats: 105.274358768s
lazy-period-1024: evolve_to 900 seats (no derivation in between): 0.130864826s
lazy-period-1024: derive 900 anchors (first touch, after evolve_to): 111.094500464s
lazy-period-1024: register 900 anchors: 0.048622449s
lazy-period-1024: re-touch 900 anchors (cached bottom tree): 0.001122089s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 2

lazy-period-1024: keygen 900 fresh seats: 96.878106041s
lazy-period-1024: evolve_to 900 seats (no derivation in between): 0.128726210s
lazy-period-1024: derive 900 anchors (first touch, after evolve_to): 103.932717317s
lazy-period-1024: register 900 anchors: 0.051061741s
lazy-period-1024: re-touch 900 anchors (cached bottom tree): 0.001896683s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 1

lazy-period-1024: keygen 1500 fresh seats: 178.056638016s
lazy-period-1024: evolve_to 1500 seats (no derivation in between): 0.221191267s
lazy-period-1024: derive 1500 anchors (first touch, after evolve_to): 186.313511556s
lazy-period-1024: register 1500 anchors: 0.080572479s
lazy-period-1024: re-touch 1500 anchors (cached bottom tree): 0.001949548s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 2

lazy-period-1024: keygen 1500 fresh seats: 160.760051073s
lazy-period-1024: evolve_to 1500 seats (no derivation in between): 0.221910462s
lazy-period-1024: derive 1500 anchors (first touch, after evolve_to): 172.653727636s
lazy-period-1024: register 1500 anchors: 0.097305431s
lazy-period-1024: re-touch 1500 anchors (cached bottom tree): 0.001492067s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true
