# Lazy-first-touch anchor derivation at period 128 at Leios scales (issue #574)

Measured on alien (WSL2 `octanode`, host i9-11900KF), Hermes seat. Branch `hermes/lazy-first-touch-period128-574` @ 15d022be7f02b2b3d8eb037838ea0ff57b49ca41, stacked on PR #577 (`hermes/leios-anchor-period128-572` @ c1797c8). Adds `lazy_first_touch(n, &c, 128)` to `examples/leios_cert_prove.rs` (additions only): fresh keys with the same deterministic seed pattern, `evolve_to(128)` with no intermediate `anchor_for`, one first-touch `anchor_for` at `128 * ROUNDS`, registration in a fresh `AnchorBook`, re-touch. The function is ported verbatim from the lazy chain (459bf79, unchanged in #566); sequential phases and earlier lazy phases are untouched. `PERIODS` is already 129 on this base, so period 128 is reachable.

- Runs: 2 invocations per scale x 4 scales (208 / 500 / 900 / 1,500 seats), 2026-12-20T22:24:27Z to 2026-12-21T00:25:11Z, dedicated clone `/root/tesseract-574h`. Every invocation rc 0, all period-0 certificates verified true, every run carries round-0 cross-checks vs #515. Raw logs: `/root/574-N<N>-run<K>.log`, summary `/root/574-master.log`. No concurrent sweep shared these log paths.
- Command per invocation: `./target/release/examples/leios_cert_prove <N_c>` (built once with `cargo build --release --example leios_cert_prove`).
- Per-scale medians are the median of the two invocation times (even count: mean of the two), computed from the phase times below. Per-seat cost is the derive median divided by committee size. Delta is the lazy period-128 median vs the PR #577 sequential period-128 median at the same scale (21.041476026 / 52.872916450 / 93.347682101 / 154.731005256 s for 208 / 500 / 900 / 1,500).

## Derive medians

| N_c (seats) | lazy P128 run 1 | lazy P128 run 2 | lazy P128 median | ms/seat | evolve_to med | keygen med | register med | re-touch med | sequential P128 median #572 (Cited) | delta vs sequential |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 208 | 21.59869987s | 21.786559768s | **21.692629819s** | 104.291 ms | 3.797 ms | 2885.730 ms | 10.661 ms | 0.138 ms | 21.041476026s | +3.09% |
| 500 | 51.578495179s | 53.964442446s | **52.7714688125s** | 105.543 ms | 9.704 ms | 7354.067 ms | 25.459 ms | 0.339 ms | 52.872916450s | -0.19% |
| 900 | 94.165876766s | 94.571483079s | **94.3686799225s** | 104.854 ms | 15.682 ms | 12099.207 ms | 45.916 ms | 0.666 ms | 93.347682101s | +1.09% |
| 1500 | 160.01185953s | 158.868272813s | **159.4400661715s** | 106.293 ms | 25.217 ms | 20451.577 ms | 84.163 ms | 1.043 ms | 154.731005256s | +3.04% |

Lazy first-touch at period 128 is sign not uniform across scales (-0.19% to +3.09%). The magnitude varies by scale, and no controlled change separates key history, sweep conditions, or fresh-keygen state, so the premium/discount is Measured and its mechanism stays Gap.

`evolve_to` itself is negligible (3.797 ms to 25.217 ms for the whole committee), and registration stays at or below 84.163 ms for the whole committee at every scale. Re-touches cost at most 1.043 ms for the whole committee at every scale - orders of magnitude below the first derivation - re-confirming that the build is paid once per period, not per touch, on the lazy path.

## Limits and Gaps

- Two runs per scale only; medians are the mean of two. No exclusive-access window (shared host, resident model).
- Only period 128 on the lazy path in this packet; periods beyond 128 stay **Gap** on both the lazy and sequential paths.
- Only the short-vote Telescope harness from #528. No claim is made about other certificate classes (full votes, ALBA lottery - see #515/#529) or about production KES parameters (this configuration uses 1,024 slots/period, not mainnet's 129,600).
- Mechanism for any lazy-vs-sequential delta stays **Gap**, as it did for #548, #553, #556, and #566.

## Phase times extracted from raw logs (units normalized to seconds)

### N_c = 208, run 1

lazy-period-128: keygen 208 seats: 2.891486322s
lazy-period-128: evolve_to 208 seats: 0.003815612s
lazy-period-128: derive 208 seats: 21.59869987s
lazy-period-128: register 208 seats: 0.009975999s
lazy-period-128: re-touch 208 seats: 0.000136513s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 208, run 2

lazy-period-128: keygen 208 seats: 2.879973051s
lazy-period-128: evolve_to 208 seats: 0.003777487s
lazy-period-128: derive 208 seats: 21.786559768s
lazy-period-128: register 208 seats: 0.011345483s
lazy-period-128: re-touch 208 seats: 0.000140469s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 1

lazy-period-128: keygen 500 seats: 7.211681115s
lazy-period-128: evolve_to 500 seats: 0.010831241s
lazy-period-128: derive 500 seats: 51.578495179s
lazy-period-128: register 500 seats: 0.024983058s
lazy-period-128: re-touch 500 seats: 0.000376911s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 2

lazy-period-128: keygen 500 seats: 7.496452935s
lazy-period-128: evolve_to 500 seats: 0.008576007s
lazy-period-128: derive 500 seats: 53.964442446s
lazy-period-128: register 500 seats: 0.025934729s
lazy-period-128: re-touch 500 seats: 0.000300827s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 1

lazy-period-128: keygen 900 seats: 11.961369834s
lazy-period-128: evolve_to 900 seats: 0.016051439s
lazy-period-128: derive 900 seats: 94.165876766s
lazy-period-128: register 900 seats: 0.047023865s
lazy-period-128: re-touch 900 seats: 0.000601954s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 2

lazy-period-128: keygen 900 seats: 12.237044037s
lazy-period-128: evolve_to 900 seats: 0.015311955s
lazy-period-128: derive 900 seats: 94.571483079s
lazy-period-128: register 900 seats: 0.044808412s
lazy-period-128: re-touch 900 seats: 0.00072948s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 1

lazy-period-128: keygen 1500 seats: 20.642626438s
lazy-period-128: evolve_to 1500 seats: 0.024325086s
lazy-period-128: derive 1500 seats: 160.01185953s
lazy-period-128: register 1500 seats: 0.087761562s
lazy-period-128: re-touch 1500 seats: 0.000888113s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 2

lazy-period-128: keygen 1500 seats: 20.260528132s
lazy-period-128: evolve_to 1500 seats: 0.026108156s
lazy-period-128: derive 1500 seats: 158.868272813s
lazy-period-128: register 1500 seats: 0.080564209s
lazy-period-128: re-touch 1500 seats: 0.001198726s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true
