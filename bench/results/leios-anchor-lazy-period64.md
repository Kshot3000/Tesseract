# Lazy-first-touch anchor derivation at period 64 at Leios scales (issue #566)

Measured on alien (WSL2 `octanode`, host i9-11900KF), Hermes seat. Branch `hermes/lazy-first-touch-period64-566` @ 6cf6df9, stacked on PR #560 (`hermes/lazy-first-touch-period32-556` @ c03f23d). Adds one `lazy_first_touch(n, &c, 64)` call to `examples/leios_cert_prove.rs` (additions only, +4 lines, plus `PERIODS` 64 to 65 so period 64 is reachable; sequential and earlier lazy phases untouched): fresh keys with the same deterministic seed pattern, `evolve_to(64)` with no intermediate `anchor_for`, one first-touch `anchor_for` at `64 * ROUNDS`, registration in a fresh `AnchorBook`, re-touch. The first bottom-tree touch therefore happens directly at period 64.

- Runs: 2 invocations per scale x 4 scales (208 / 500 / 900 / 1,500 seats), 2026-12-20T16:44:55Z to 2026-12-20T18:52:04Z, dedicated clone `/root/tesseract-566`. Every invocation rc 0, all period-0 certificates verified true, every run carries round-0 cross-checks vs #515. Raw logs: `/root/566-N<N>-run<K>.log`, summary `/root/566-master.log`. No concurrent sweep shared these log paths.
- Command per invocation: `./target/release/examples/leios_cert_prove <N_c>` (built once with `cargo build --release --example leios_cert_prove`).
- Per-scale medians are the median of the two invocation times (even count: mean of the two), computed from the phase times below. Per-seat cost is the derive median divided by committee size. Delta is lazy period-64 median vs the PR #570 sequential period-64 median at the same scale (21.771484626 / 52.646427860 / 92.830487515 / 156.728172992 s for 208 / 500 / 900 / 1,500).

## Derive medians

| N_c (seats) | lazy P64 run 1 | lazy P64 run 2 | lazy P64 median | ms/seat | evolve_to med | keygen med | register med | re-touch med | sequential P64 median #565 (Cited) | delta vs sequential |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 208 | 23.426319196s | 22.295649850s | **22.860984523s** | 109.909 ms | 2.038 ms | 1432.379 ms | 11.452 ms | 0.134 ms | 21.771484626s | +5.00% |
| 500 | 54.301975447s | 54.553650715s | **54.427813081s** | 108.856 ms | 4.357 ms | 3450.479 ms | 25.975 ms | 0.314 ms | 52.646427860s | +3.38% |
| 900 | 106.876968655s | 102.290835116s | **104.583901885s** | 116.204 ms | 8.126 ms | 6004.753 ms | 52.814 ms | 0.553 ms | 92.830487515s | +12.66% |
| 1500 | 176.122543594s | 181.732414309s | **178.927478952s** | 119.285 ms | 14.416 ms | 10507.506 ms | 102.052 ms | 1.039 ms | 156.728172992s | +14.16% |

Lazy first-touch at period 64 is above sequential at all four scales (+3.38% to +14.16%). The magnitude varies by scale, and no controlled change separates key history, sweep conditions, or fresh-keygen state, so the premium is Measured and its mechanism stays Gap.

`evolve_to` itself is negligible (2.04-14.42 ms for the whole committee), and registration stays at or below 102.052 ms for the whole committee at every scale. Re-touches cost at most 1.039 ms for the whole committee at every scale - orders of magnitude below the first derivation - re-confirming that the build is paid once per period, not per touch, on the lazy path.

## Limits and Gaps

- Two runs per scale only; medians are the mean of two. No exclusive-access window (shared host, resident model).
- Only period 64 on the lazy path in this packet; periods beyond 64 stay **Gap** on both the lazy and sequential paths.
- Only the short-vote Telescope harness from #528. No claim is made about other certificate classes (full votes, ALBA lottery - see #515/#529) or about production KES parameters (this configuration uses 1,024 slots/period, not mainnet's 129,600).
- Mechanism for any lazy-vs-sequential delta stays **Gap**, as it did for #548's period-8 premium, #553's period-16 spread, and #556's period-32 premium.

## Phase times extracted from raw logs (units normalized to seconds)

### N_c = 208, run 1

lazy-period-64: keygen 208 seats: 1.443392151s
lazy-period-64: evolve_to 208 seats: 0.002114841s
lazy-period-64: derive 208 seats: 23.426319196s
lazy-period-64: register 208 seats: 0.011893049s
lazy-period-64: re-touch 208 seats: 0.000137675s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 208, run 2

lazy-period-64: keygen 208 seats: 1.421366301s
lazy-period-64: evolve_to 208 seats: 0.001961004s
lazy-period-64: derive 208 seats: 22.295649850s
lazy-period-64: register 208 seats: 0.011010604s
lazy-period-64: re-touch 208 seats: 0.000130621s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 1

lazy-period-64: keygen 500 seats: 3.508567155s
lazy-period-64: evolve_to 500 seats: 0.004482921s
lazy-period-64: derive 500 seats: 54.301975447s
lazy-period-64: register 500 seats: 0.023919120s
lazy-period-64: re-touch 500 seats: 0.000285472s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 2

lazy-period-64: keygen 500 seats: 3.392391118s
lazy-period-64: evolve_to 500 seats: 0.004231169s
lazy-period-64: derive 500 seats: 54.553650715s
lazy-period-64: register 500 seats: 0.028030639s
lazy-period-64: re-touch 500 seats: 0.000343468s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 1

lazy-period-64: keygen 900 seats: 6.027164237s
lazy-period-64: evolve_to 900 seats: 0.007988815s
lazy-period-64: derive 900 seats: 106.876968655s
lazy-period-64: register 900 seats: 0.052413176s
lazy-period-64: re-touch 900 seats: 0.000568889s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 2

lazy-period-64: keygen 900 seats: 5.982341320s
lazy-period-64: evolve_to 900 seats: 0.008263464s
lazy-period-64: derive 900 seats: 102.290835116s
lazy-period-64: register 900 seats: 0.053214890s
lazy-period-64: re-touch 900 seats: 0.000536786s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 1

lazy-period-64: keygen 1500 seats: 10.611743475s
lazy-period-64: evolve_to 1500 seats: 0.015159660s
lazy-period-64: derive 1500 seats: 176.122543594s
lazy-period-64: register 1500 seats: 0.096880549s
lazy-period-64: re-touch 1500 seats: 0.000860854s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 2

lazy-period-64: keygen 1500 seats: 10.403268518s
lazy-period-64: evolve_to 1500 seats: 0.013672391s
lazy-period-64: derive 1500 seats: 181.732414309s
lazy-period-64: register 1500 seats: 0.107223679s
lazy-period-64: re-touch 1500 seats: 0.001217706s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true
