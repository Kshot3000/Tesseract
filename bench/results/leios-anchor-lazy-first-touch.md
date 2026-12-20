# Lazy-first-touch anchor derivation at Leios scales (issue #548)

Measured on alien (WSL2 `octanode`, host i9-11900KF), Hermes seat. Branch `hermes/lazy-first-touch-548` @ 459bf79, stacked on PR #547 (`hermes/leios-anchor-period3plus-545` @ f1499ff). Adds `lazy_first_touch(n, c, period)` to `examples/leios_cert_prove.rs` (additions only; sequential phases untouched): fresh keys with the same deterministic seed pattern, `evolve_to(period)` with no intermediate `anchor_for`, one first-touch `anchor_for` at `period * ROUNDS`, registration in a fresh `AnchorBook`, re-touch. The first bottom-tree touch therefore happens directly at the target period, unlike the sequential path in #545 that derived at every period.

- Runs: 2 invocations per scale x 4 scales (208 / 500 / 900 / 1,500 seats). Every invocation rc 0, all period-0 certificates verified true, and every run carries round-0 cross-checks vs #515. Raw logs: `/root/548-<N>-run<K>.log`, summary `/root/548-summary.log` (alien; per-run rc and timestamps recorded there).
- Command per invocation: `./target/release/examples/leios_cert_prove <N_c>` (built once with `cargo build --release --example leios_cert_prove`).
- Per-scale medians are the median of the two invocation times (even count: mean of the two), computed from the verbatim runs below. Per-seat cost is the derive median divided by committee size. Delta is lazy median vs the PR #547 sequential median at the same period and scale (period-3: 23.520008979 / 56.660254939 / 106.108792663 / 174.489793888 s; period-8: 22.997928041 / 56.921365606 / 101.887595975 / 170.029452303 s for 208 / 500 / 900 / 1,500).

## Derive medians

| N_c | P3 run 1 | P3 run 2 | P3 median | P3 ms/seat | P3 evolve_to (run 1) | P3 register med | P3 re-touch med | P3 delta vs #545 | P8 run 1 | P8 run 2 | P8 median | P8 ms/seat | P8 evolve_to (run 1) | P8 register med | P8 re-touch med | P8 delta vs #545 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 208 | 22.763219612s | 23.282104946s | **23.022662279s** | 110.686 ms | 0.088 ms | 12.762 ms | 0.298 ms | -2.11% | 23.873799474s | 24.527012398s | **24.200405936s** | 116.348 ms | 0.216 ms | 12.130 ms | 0.195 ms | +5.23% |
| 500 | 56.130285276s | 57.387755394s | **56.759020335s** | 113.518 ms | 0.229 ms | 27.794 ms | 0.439 ms | +0.17% | 60.296468587s | 60.023190721s | **60.159829654s** | 120.320 ms | 0.559 ms | 29.802 ms | 0.329 ms | +5.69% |
| 900 | 104.152546035s | 103.361722171s | **103.757134103s** | 115.286 ms | 0.360 ms | 58.725 ms | 0.552 ms | -2.22% | 106.992915918s | 107.516840460s | **107.254878189s** | 119.172 ms | 0.972 ms | 57.904 ms | 0.677 ms | +5.27% |
| 1500 | 169.459982337s | 167.910581433s | **168.685281885s** | 112.457 ms | 0.611 ms | 77.754 ms | 1.518 ms | -3.33% | 183.846660305s | 188.156321356s | **186.001490831s** | 124.001 ms | 1.845 ms | 94.414 ms | 0.948 ms | +9.39% |

Lazy first-touch derive medians are within -3.33% to +9.39% of the sequential medians at the same period and scale (period 3: -3.33% to +0.17%; period 8: +5.23% to +9.39%). Period 3 is indistinguishable from sequential within run noise at every scale. Period 8 is consistently above the sequential median at every scale (+5.2% to +9.4%); the cause is not isolated here — no controlled change separates key history, thermal drift across the sweep, or the fresh-keygen state — so the period-8 premium is Measured, its mechanism Gap. Re-touch cost (cached bottom tree) stays in the millisecond range at every scale, as in #545. Periods beyond 8 stay Gap.

## Phase times extracted from raw logs (units normalized to seconds)

The raw log lines are `lazy-period-<p>: <phase> <n> <kind>: <duration>`; only the phase, seat count and duration are reproduced here.

### N_c = 208, run 1

```
lazy-period-3: keygen 208 seats: 1.452576781s
lazy-period-3: evolve_to 208 seats: 0.000087908s
lazy-period-3: derive 208 seats: 22.763219612s
lazy-period-3: register 208 seats: 0.013851641s
lazy-period-3: re-touch 208 seats: 0.000467757s
lazy-period-8: keygen 208 seats: 1.452570822s
lazy-period-8: evolve_to 208 seats: 0.000216442s
lazy-period-8: derive 208 seats: 23.873799474s
lazy-period-8: register 208 seats: 0.011522787s
lazy-period-8: re-touch 208 seats: 0.000271972s
cross-checks vs #515 in this run: 1; done line: 208 — all 5 certificates verified true
```

### N_c = 208, run 2

```
lazy-period-3: keygen 208 seats: 1.482156833s
lazy-period-3: evolve_to 208 seats: 0.000125881s
lazy-period-3: derive 208 seats: 23.282104946s
lazy-period-3: register 208 seats: 0.011672282s
lazy-period-3: re-touch 208 seats: 0.000128022s
lazy-period-8: keygen 208 seats: 1.502323831s
lazy-period-8: evolve_to 208 seats: 0.000219917s
lazy-period-8: derive 208 seats: 24.527012398s
lazy-period-8: register 208 seats: 0.012736654s
lazy-period-8: re-touch 208 seats: 0.000117195s
cross-checks vs #515 in this run: 1; done line: 208 — all 5 certificates verified true
```

### N_c = 500, run 1

```
lazy-period-3: keygen 500 seats: 3.575518594s
lazy-period-3: evolve_to 500 seats: 0.000228577s
lazy-period-3: derive 500 seats: 56.130285276s
lazy-period-3: register 500 seats: 0.024942705s
lazy-period-3: re-touch 500 seats: 0.000405337s
lazy-period-8: keygen 500 seats: 3.722713527s
lazy-period-8: evolve_to 500 seats: 0.000559340s
lazy-period-8: derive 500 seats: 60.296468587s
lazy-period-8: register 500 seats: 0.031675943s
lazy-period-8: re-touch 500 seats: 0.000383326s
cross-checks vs #515 in this run: 1; done line: 500 — all 5 certificates verified true
```

### N_c = 500, run 2

```
lazy-period-3: keygen 500 seats: 3.670005939s
lazy-period-3: evolve_to 500 seats: 0.000367733s
lazy-period-3: derive 500 seats: 57.387755394s
lazy-period-3: register 500 seats: 0.030644487s
lazy-period-3: re-touch 500 seats: 0.000473026s
lazy-period-8: keygen 500 seats: 3.803333118s
lazy-period-8: evolve_to 500 seats: 0.000647884s
lazy-period-8: derive 500 seats: 60.023190721s
lazy-period-8: register 500 seats: 0.027928768s
lazy-period-8: re-touch 500 seats: 0.000274746s
cross-checks vs #515 in this run: 1; done line: 500 — all 5 certificates verified true
```

### N_c = 900, run 1

```
lazy-period-3: keygen 900 seats: 7.080772416s
lazy-period-3: evolve_to 900 seats: 0.000360297s
lazy-period-3: derive 900 seats: 104.152546035s
lazy-period-3: register 900 seats: 0.049131088s
lazy-period-3: re-touch 900 seats: 0.000551694s
lazy-period-8: keygen 900 seats: 6.769969924s
lazy-period-8: evolve_to 900 seats: 0.000971733s
lazy-period-8: derive 900 seats: 106.992915918s
lazy-period-8: register 900 seats: 0.068467646s
lazy-period-8: re-touch 900 seats: 0.000820068s
cross-checks vs #515 in this run: 1; done line: 900 — all 5 certificates verified true
```

### N_c = 900, run 2

```
lazy-period-3: keygen 900 seats: 6.367227763s
lazy-period-3: evolve_to 900 seats: 0.000370033s
lazy-period-3: derive 900 seats: 103.361722171s
lazy-period-3: register 900 seats: 0.068319901s
lazy-period-3: re-touch 900 seats: 0.000552529s
lazy-period-8: keygen 900 seats: 6.661324349s
lazy-period-8: evolve_to 900 seats: 0.000997174s
lazy-period-8: derive 900 seats: 107.516840460s
lazy-period-8: register 900 seats: 0.047339698s
lazy-period-8: re-touch 900 seats: 0.000534456s
cross-checks vs #515 in this run: 1; done line: 900 — all 5 certificates verified true
```

### N_c = 1500, run 1

```
lazy-period-3: keygen 1500 seats: 10.840617449s
lazy-period-3: evolve_to 1500 seats: 0.000611289s
lazy-period-3: derive 1500 seats: 169.459982337s
lazy-period-3: register 1500 seats: 0.077774005s
lazy-period-3: re-touch 1500 seats: 0.001085822s
lazy-period-8: keygen 1500 seats: 10.788720028s
lazy-period-8: evolve_to 1500 seats: 0.001844736s
lazy-period-8: derive 1500 seats: 183.846660305s
lazy-period-8: register 1500 seats: 0.093259310s
lazy-period-8: re-touch 1500 seats: 0.000988965s
cross-checks vs #515 in this run: 1; done line: 1500 — all 5 certificates verified true
```

### N_c = 1500, run 2

```
lazy-period-3: keygen 1500 seats: 11.040373862s
lazy-period-3: evolve_to 1500 seats: 0.000667031s
lazy-period-3: derive 1500 seats: 167.910581433s
lazy-period-3: register 1500 seats: 0.077734472s
lazy-period-3: re-touch 1500 seats: 0.001950051s
lazy-period-8: keygen 1500 seats: 10.854379057s
lazy-period-8: evolve_to 1500 seats: 0.001745173s
lazy-period-8: derive 1500 seats: 188.156321356s
lazy-period-8: register 1500 seats: 0.095569682s
lazy-period-8: re-touch 1500 seats: 0.000906634s
cross-checks vs #515 in this run: 1; done line: 1500 — all 5 certificates verified true
```

