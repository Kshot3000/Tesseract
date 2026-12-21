# Lazy-first-touch anchor derivation at period 256 at Leios scales (issue #580)

Measured on alien (WSL2 `octanode`, host i9-11900KF), Hermes seat. Branch `hermes/leios-anchor-lazy-period256-580` @ 24ab8b0328fd8c733e6a4613438abcf0bb402a32, stacked on PR #583 (`hermes/leios-anchor-period256-578` @ 775ad05). Adds `lazy_first_touch(n, &c, 256)` to `examples/leios_cert_prove.rs` (additions only): fresh keys with the same deterministic seed pattern, `evolve_to(256)` with no intermediate `anchor_for`, one first-touch `anchor_for` at `256 * ROUNDS`, registration in a fresh `AnchorBook`, re-touch. The function is ported verbatim from PR #579 (`hermes/lazy-first-touch-period128-574` @ 90dd66f, itself ported unchanged from the lazy chain 459bf79); sequential phases are untouched. `PERIODS` is already 257 on this base, so period 256 is reachable.

- Runs: probe at N_c=208 (`/root/580-probe-208.log`, lazy-period-256 derive 20.727956902s, all 5 certificates verified true), then 2 invocations per scale x 4 scales (208 / 500 / 900 / 1,500 seats), 2026-12-21T05:13:24Z to 2026-12-21T07:30:04Z, dedicated clone `/root/tesseract-580h` at 24ab8b0. Every one of the 9 logs ends with its `done:` line reporting all 5 certificates verified true, every run carries round-0 cross-checks vs #515, and every run carries rc 0 in `/root/580-master.log` (RC_BUILD=0, RC_PROBE_208=0, all 8 sweep RCs 0, SWEEP_DONE). Raw logs: `/root/580-probe-208.log`, `/root/580-N<N>-run<K>.log`. No concurrent sweep shared these log paths.
- Command per invocation: `./target/release/examples/leios_cert_prove <N_c>` (built once with `cargo build --release --example leios_cert_prove`).
- Per-scale medians are the median of the two invocation times (even count: mean of the two), computed from the phase times below. Per-seat cost is the derive median divided by committee size. Delta is the lazy period-256 median vs the PR #583 sequential period-256 median at the same scale (21.228205178 / 49.311416604 / 88.540276049 / 148.206151261 s for 208 / 500 / 900 / 1,500).

## Derive medians

| N_c (seats) | lazy P256 run 1 | lazy P256 run 2 | lazy P256 median | ms/seat | evolve_to med | keygen med | register med | re-touch med | sequential P256 median #578 (Cited) | delta vs sequential |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 208 | 24.575935606s | 30.562457208s | **27.569196407s** | 132.544 ms | 7.265 ms | 7813.236 ms | 11.437 ms | 0.195 ms | 21.228205178s | +29.87% |
| 500 | 51.49673624s | 50.352519659s | **50.9246279495s** | 101.849 ms | 17.109 ms | 12848.588 ms | 25.095 ms | 0.413 ms | 49.311416604s | +3.27% |
| 900 | 91.766983297s | 90.148720132s | **90.9578517145s** | 101.064 ms | 30.685 ms | 23588.263 ms | 45.860 ms | 0.854 ms | 88.540276049s | +2.73% |
| 1500 | 166.136593944s | 163.410111982s | **164.773352963s** | 109.849 ms | 56.110 ms | 41761.604 ms | 74.461 ms | 1.426 ms | 148.206151261s | +11.18% |

Lazy first-touch at period 256 is uniformly positive across scales (+2.73% to +29.87%). The magnitude varies by scale, and no controlled change separates key history, sweep conditions, or fresh-keygen state, so the premium/discount is Measured and its mechanism stays Gap.

`evolve_to` itself is negligible (7.265 ms to 56.110 ms for the whole committee), and registration stays at or below 74.461 ms for the whole committee at every scale. Re-touches cost at most 1.426 ms for the whole committee at every scale - orders of magnitude below the first derivation - re-confirming that the build is paid once per period, not per touch, on the lazy path.

## Limits and Gaps

- Two runs per scale only; medians are the mean of two. No exclusive-access window (shared host, resident model).
- Only period 256 on the lazy path in this packet; periods beyond 256 stay **Gap** on both the lazy and sequential paths.
- Only the short-vote Telescope harness from #528. No claim is made about other certificate classes (full votes, ALBA lottery - see #515/#529) or about production KES parameters (this configuration uses 1,024 slots/period, not mainnet's 129,600).
- Mechanism for any lazy-vs-sequential delta stays **Gap**, as it did for #548, #553, #556, #566, and #574.

## Phase times extracted from raw logs (units normalized to seconds)

### N_c = 208, run 1

lazy-period-256: keygen 208 fresh seats: 7.07845188s
lazy-period-256: evolve_to 208 seats (no derivation in between): 0.00695848s
lazy-period-256: derive 208 anchors (first touch, after evolve_to): 24.575935606s
lazy-period-256: register 208 anchors: 0.01176776s
lazy-period-256: re-touch 208 anchors (cached bottom tree): 0.000172681s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 208, run 2

lazy-period-256: keygen 208 fresh seats: 8.548019319s
lazy-period-256: evolve_to 208 seats (no derivation in between): 0.007570828s
lazy-period-256: derive 208 anchors (first touch, after evolve_to): 30.562457208s
lazy-period-256: register 208 anchors: 0.011106733s
lazy-period-256: re-touch 208 anchors (cached bottom tree): 0.000216549s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 1

lazy-period-256: keygen 500 fresh seats: 12.709333864s
lazy-period-256: evolve_to 500 seats (no derivation in between): 0.017267379s
lazy-period-256: derive 500 anchors (first touch, after evolve_to): 51.49673624s
lazy-period-256: register 500 anchors: 0.024152359s
lazy-period-256: re-touch 500 anchors (cached bottom tree): 0.000439061s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 2

lazy-period-256: keygen 500 fresh seats: 12.987842186s
lazy-period-256: evolve_to 500 seats (no derivation in between): 0.016950112s
lazy-period-256: derive 500 anchors (first touch, after evolve_to): 50.352519659s
lazy-period-256: register 500 anchors: 0.026038144s
lazy-period-256: re-touch 500 anchors (cached bottom tree): 0.000386105s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 1

lazy-period-256: keygen 900 fresh seats: 23.435975603s
lazy-period-256: evolve_to 900 seats (no derivation in between): 0.030621581s
lazy-period-256: derive 900 anchors (first touch, after evolve_to): 91.766983297s
lazy-period-256: register 900 anchors: 0.044137698s
lazy-period-256: re-touch 900 anchors (cached bottom tree): 0.000876296s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 2

lazy-period-256: keygen 900 fresh seats: 23.740549864s
lazy-period-256: evolve_to 900 seats (no derivation in between): 0.030747662s
lazy-period-256: derive 900 anchors (first touch, after evolve_to): 90.148720132s
lazy-period-256: register 900 anchors: 0.047582676s
lazy-period-256: re-touch 900 anchors (cached bottom tree): 0.000832335s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 1

lazy-period-256: keygen 1500 fresh seats: 42.004374114s
lazy-period-256: evolve_to 1500 seats (no derivation in between): 0.058420046s
lazy-period-256: derive 1500 anchors (first touch, after evolve_to): 166.136593944s
lazy-period-256: register 1500 anchors: 0.075781365s
lazy-period-256: re-touch 1500 anchors (cached bottom tree): 0.001369266s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 2

lazy-period-256: keygen 1500 fresh seats: 41.518833203s
lazy-period-256: evolve_to 1500 seats (no derivation in between): 0.053800514s
lazy-period-256: derive 1500 anchors (first touch, after evolve_to): 163.410111982s
lazy-period-256: register 1500 anchors: 0.073141594s
lazy-period-256: re-touch 1500 anchors (cached bottom tree): 0.0014831s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true
