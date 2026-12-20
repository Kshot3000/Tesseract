# Period-128 anchor derivation at Leios scales (issue #572)

Measured on alien (WSL2 `octanode`, host i9-11900KF), Hermes seat. Branch `hermes/leios-anchor-period128-572` @ df63654, stacked on PR #570 (`hermes/leios-anchor-period64-565` @ 23dcf09). Adds one period-128 phase to `examples/leios_cert_prove.rs` (additions only; existing phases untouched): the sequential keys, already at period 64, evolve sixty-four further times (periods 65-128, no derivation in between), then a single `anchor_for` at `128 * ROUNDS`, registration, and re-touch. `PERIODS` is 129 here because `evolve()` refuses `period + 1 >= max_periods`.

- Runs: 2 invocations per scale x 4 scales (208 / 500 / 900 / 1,500 seats), 2026-12-20T20:15:12Z to 2026-12-20T22:02:43Z, dedicated clone `/root/tesseract-572h`. Every invocation rc 0, all period-0 certificates verified true, every run carries round-0 cross-checks vs #515. Raw logs: `/root/572-N<N>-run<K>.log`, summary `/root/572-master.log`. No concurrent sweep shared these log paths.
- Command per invocation: `./target/release/examples/leios_cert_prove <N_c>` (built once with `cargo build --release --example leios_cert_prove`).
- Per-scale medians are the median of the two invocation times (even count: mean of the two), computed from the phase times below. Per-seat cost is the derive median divided by committee size. Delta is the period-128 median vs the PR #570 period-64 sequential median at the same scale (21.771484626 / 52.646427860 / 92.830487515 / 156.728172992 s for 208 / 500 / 900 / 1,500).

## Period-128 medians

| N_c | run 1 | run 2 | median | ms/seat | evolve x64 med | register med | re-touch med | delta vs period 64 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 208 | 20.794294179s | 21.288657874s | **21.041476026s** | 101.161 ms | 0.002060257s | 0.011746409s | 0.000138335s | -3.35% |
| 500 | 52.636361948s | 53.109470952s | **52.872916450s** | 105.746 ms | 0.004927503s | 0.027475622s | 0.000382006s | +0.43% |
| 900 | 91.564018496s | 95.131345706s | **93.347682101s** | 103.720 ms | 0.009314939s | 0.045742842s | 0.000771300s | +0.56% |
| 1500 | 156.562416674s | 152.899593838s | **154.731005256s** | 103.154 ms | 0.015237573s | 0.075704956s | 0.001383201s | -1.27% |

Period-128 derive medians are -3.35% to +0.56% relative to the period-64 medians. Periods beyond 128 stay Gap; the mechanism for any delta stays Gap. Lazy-first-touch at period 128 is measured separately in #574.

## Phase times extracted from raw logs (units normalized to seconds)

### N_c = 208, run 1

period-128: evolve 208 seats: 0.002112447s
period-128: derive 208 seats: 20.794294179s
period-128: register 208 seats: 0.011717736s
period-128: re-touch 208 seats: 0.000155012s
cross-checks vs #515 in this run: 2; done line: all 5 certificates verified true

### N_c = 208, run 2

period-128: evolve 208 seats: 0.002008067s
period-128: derive 208 seats: 21.288657874s
period-128: register 208 seats: 0.011775082s
period-128: re-touch 208 seats: 0.000121659s
cross-checks vs #515 in this run: 2; done line: all 5 certificates verified true

### N_c = 500, run 1

period-128: evolve 500 seats: 0.005247677s
period-128: derive 500 seats: 52.636361948s
period-128: register 500 seats: 0.026316757s
period-128: re-touch 500 seats: 0.000421811s
cross-checks vs #515 in this run: 2; done line: all 5 certificates verified true

### N_c = 500, run 2

period-128: evolve 500 seats: 0.004607328s
period-128: derive 500 seats: 53.109470952s
period-128: register 500 seats: 0.028634487s
period-128: re-touch 500 seats: 0.000342201s
cross-checks vs #515 in this run: 2; done line: all 5 certificates verified true

### N_c = 900, run 1

period-128: evolve 900 seats: 0.009345728s
period-128: derive 900 seats: 91.564018496s
period-128: register 900 seats: 0.046641659s
period-128: re-touch 900 seats: 0.000873146s
cross-checks vs #515 in this run: 2; done line: all 5 certificates verified true

### N_c = 900, run 2

period-128: evolve 900 seats: 0.009284150s
period-128: derive 900 seats: 95.131345706s
period-128: register 900 seats: 0.044844025s
period-128: re-touch 900 seats: 0.000669454s
cross-checks vs #515 in this run: 2; done line: all 5 certificates verified true

### N_c = 1500, run 1

period-128: evolve 1500 seats: 0.014978628s
period-128: derive 1500 seats: 156.562416674s
period-128: register 1500 seats: 0.074898336s
period-128: re-touch 1500 seats: 0.001398745s
cross-checks vs #515 in this run: 2; done line: all 5 certificates verified true

### N_c = 1500, run 2

period-128: evolve 1500 seats: 0.015496517s
period-128: derive 1500 seats: 152.899593838s
period-128: register 1500 seats: 0.076511576s
period-128: re-touch 1500 seats: 0.001367657s
cross-checks vs #515 in this run: 2; done line: all 5 certificates verified true

