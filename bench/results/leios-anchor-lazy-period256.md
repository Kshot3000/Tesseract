# Lazy-first-touch anchor derivation at period 256 (issue #580)

Measured on alien (WSL2 `octanode`, host i9-11900KF), Hermes seat. Branch `hermes/leios-anchor-lazy-period256-580` @ 24ab8b0, stacked on PR #583 (`hermes/leios-anchor-period256-578` @ 775ad05). The sequential period-256 base has no `lazy_first_touch`; the helper is ported verbatim from PR #579 (`hermes/lazy-first-touch-period128-574` @ 90dd66f, itself ported unchanged from the lazy chain 459bf79), inserted before `fn main`, then called as `lazy_first_touch(n, &c, 256)` after the period-256 phase. Fresh keys with the same deterministic seed pattern, `evolve_to(256)` with no intermediate `anchor_for`, one first-touch `anchor_for` at `256 * ROUNDS`, registration in a fresh `AnchorBook`, re-touch. Sequential phases untouched. `PERIODS` is already 257 on this base, so period 256 is reachable.

- Runs: 2 invocations per scale x 4 scales (208 / 500 / 900 / 1,500 seats), dedicated clone `/root/tesseract-580h` @ 24ab8b0. Every invocation rc 0 (recorded in the sweep master log), all 5 certificates verified true, every run carries 1 round-0 cross-check vs #515. Raw logs: `/root/580-N<N>-run<K>.log`. No concurrent sweep shared these log paths.
- Command per invocation: `./target/release/examples/leios_cert_prove <N_c>` (built once with `cargo build --release --example leios_cert_prove`).
- Per-scale medians are the median of the two invocation times (even count: mean of the two), computed from the phase times below. Per-seat cost is the derive median divided by committee size. Delta is the lazy period-256 median vs the Cited PR #583 sequential period-256 median at the same scale (21.228205178 / 49.311416604 / 88.540276049 / 148.206151261 s for 208 / 500 / 900 / 1,500).

## Lazy period-256 medians

| N_c (seats) | lazy P256 run 1 | lazy P256 run 2 | lazy P256 median | ms/seat | evolve_to med | keygen med | register med | re-touch med | sequential P256 median #578 (Cited) | delta vs sequential |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 208 | 24.575935606s | 30.562457208s | **27.569196407s** | 132.544 ms | 0.007264654s | 7.813235600s | 0.011437247s | 0.000194615s | 21.228205178 | +29.87% |
| 500 | 51.496736240s | 50.352519659s | **50.924627949s** | 101.849 ms | 0.017108746s | 12.848588025s | 0.025095251s | 0.000412583s | 49.311416604 | +3.27% |
| 900 | 91.766983297s | 90.148720132s | **90.957851714s** | 101.064 ms | 0.030684621s | 23.588262733s | 0.045860187s | 0.000854315s | 88.540276049 | +2.73% |
| 1500 | 166.136593944s | 163.410111982s | **164.773352963s** | 109.849 ms | 0.056110280s | 41.761603659s | 0.074461479s | 0.001426183s | 148.206151261 | +11.18% |

Lazy period-256 derive medians are +2.73% to +29.87% relative to the Cited sequential period-256 medians, premium at every scale. The mechanism for the premium stays Gap. Periods beyond 256 stay Gap on both the lazy and sequential paths.

## Phase times extracted from raw logs (units normalized to seconds)

### N_c = 208, run 1

lazy-period-256: keygen 208 fresh seats: 7.078451880s
lazy-period-256: evolve_to 208 seats: 0.006958480s
lazy-period-256: derive 208 anchors: 24.575935606s
lazy-period-256: register 208 anchors: 0.011767760s
lazy-period-256: re-touch 208 anchors: 0.000172681s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 208, run 2

lazy-period-256: keygen 208 fresh seats: 8.548019319s
lazy-period-256: evolve_to 208 seats: 0.007570828s
lazy-period-256: derive 208 anchors: 30.562457208s
lazy-period-256: register 208 anchors: 0.011106733s
lazy-period-256: re-touch 208 anchors: 0.000216549s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 1

lazy-period-256: keygen 500 fresh seats: 12.709333864s
lazy-period-256: evolve_to 500 seats: 0.017267379s
lazy-period-256: derive 500 anchors: 51.496736240s
lazy-period-256: register 500 anchors: 0.024152359s
lazy-period-256: re-touch 500 anchors: 0.000439061s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 2

lazy-period-256: keygen 500 fresh seats: 12.987842186s
lazy-period-256: evolve_to 500 seats: 0.016950112s
lazy-period-256: derive 500 anchors: 50.352519659s
lazy-period-256: register 500 anchors: 0.026038144s
lazy-period-256: re-touch 500 anchors: 0.000386105s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 1

lazy-period-256: keygen 900 fresh seats: 23.435975603s
lazy-period-256: evolve_to 900 seats: 0.030621581s
lazy-period-256: derive 900 anchors: 91.766983297s
lazy-period-256: register 900 anchors: 0.044137698s
lazy-period-256: re-touch 900 anchors: 0.000876296s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 2

lazy-period-256: keygen 900 fresh seats: 23.740549864s
lazy-period-256: evolve_to 900 seats: 0.030747662s
lazy-period-256: derive 900 anchors: 90.148720132s
lazy-period-256: register 900 anchors: 0.047582676s
lazy-period-256: re-touch 900 anchors: 0.000832335s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 1

lazy-period-256: keygen 1500 fresh seats: 42.004374114s
lazy-period-256: evolve_to 1500 seats: 0.058420046s
lazy-period-256: derive 1500 anchors: 166.136593944s
lazy-period-256: register 1500 anchors: 0.075781365s
lazy-period-256: re-touch 1500 anchors: 0.001369266s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 2

lazy-period-256: keygen 1500 fresh seats: 41.518833203s
lazy-period-256: evolve_to 1500 seats: 0.053800514s
lazy-period-256: derive 1500 anchors: 163.410111982s
lazy-period-256: register 1500 anchors: 0.073141594s
lazy-period-256: re-touch 1500 anchors: 0.001483100s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true
