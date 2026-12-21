# Period-256 anchor derivation at Leios scales (issue #578)

Measured on alien (WSL2 `octanode`, host i9-11900KF), Hermes seat. Branch `hermes/leios-anchor-period256-578` @ 6298f66, stacked on PR #577 (`hermes/leios-anchor-period128-572` @ c1797c8). Adds one period-256 phase to `examples/leios_cert_prove.rs` (additions only; existing phases untouched): the sequential keys, already at period 128, evolve one hundred twenty-eight further times (periods 129-256, no derivation in between), then a single `anchor_for` at `256 * ROUNDS`, registration, and re-touch. `PERIODS` is 257 here because `evolve()` refuses `period + 1 >= max_periods`.

- Probe at N_c=208 first (`/root/578-probe-208.log`, period-256 derive 21.124320146s, all 5 certificates verified true), then 2 invocations per scale x 4 scales (208 / 500 / 900 / 1,500 seats), 2026-12-21T02:35Z to 2026-12-21T04:35Z (log completion times 20:35 to 22:35 CST), dedicated clone `/root/tesseract-578h` at 6298f66, clean. Every one of the 9 logs (probe + 8 sweep) ends with its `done:` line reporting all 5 certificates verified true, and every run carries round-0 cross-checks vs #515. Raw logs: `/root/578-probe-208.log`, `/root/578-N<N>-run<K>.log`. No concurrent sweep shared these log paths. Note: exit codes were not captured to a master log for this packet (the prior session's sweep produced per-run logs only); completion is recorded from the done lines above, not from a separate rc capture.
- Command per invocation: `./target/release/examples/leios_cert_prove <N_c>` (built once with `cargo build --release --example leios_cert_prove`).
- Per-scale medians are the median of the two invocation times (even count: mean of the two), computed from the phase times below. Per-seat cost is the derive median divided by committee size. Delta is the period-256 median vs the PR #577 period-128 sequential median at the same scale (21.041476026 / 52.872916450 / 93.347682101 / 154.731005256 s for 208 / 500 / 900 / 1,500).

## Period-256 medians

| N_c | run 1 | run 2 | median | ms/seat | evolve x128 med | register med | re-touch med | delta vs period 128 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 208 | 20.922868709s | 21.533541647s | **21.228205178s** | 102.059 ms | 0.003952229s | 0.011396277s | 0.000173729s | +0.89% |
| 500 | 49.471681707s | 49.151151502s | **49.311416604s** | 98.623 ms | 0.009536632s | 0.025227192s | 0.000403992s | -6.74% |
| 900 | 88.037346449s | 89.043205648s | **88.540276049s** | 98.378 ms | 0.017186447s | 0.046001632s | 0.000663564s | -5.15% |
| 1500 | 148.398357915s | 148.013944607s | **148.206151261s** | 98.804 ms | 0.029999248s | 0.076867699s | 0.001281243s | -4.22% |

Period-256 derive medians are -6.74% to +0.89% relative to the period-128 medians. Periods beyond 256 stay Gap; the mechanism for any delta stays Gap. Lazy-first-touch at period 256 is measured separately in #580.

## Phase times extracted from raw logs (units normalized to seconds)

### N_c = 208, run 1

period-256: evolve 208 seats: 0.004011523s
period-256: derive 208 seats: 20.922868709s
period-256: register 208 seats: 0.012269388s
period-256: re-touch 208 seats: 0.000180118s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 208, run 2

period-256: evolve 208 seats: 0.003892935s
period-256: derive 208 seats: 21.533541647s
period-256: register 208 seats: 0.010523165s
period-256: re-touch 208 seats: 0.000167339s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 1

period-256: evolve 500 seats: 0.009790966s
period-256: derive 500 seats: 49.471681707s
period-256: register 500 seats: 0.024822478s
period-256: re-touch 500 seats: 0.000423327s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 2

period-256: evolve 500 seats: 0.009282298s
period-256: derive 500 seats: 49.151151502s
period-256: register 500 seats: 0.025631906s
period-256: re-touch 500 seats: 0.000384658s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 1

period-256: evolve 900 seats: 0.016662330s
period-256: derive 900 seats: 88.037346449s
period-256: register 900 seats: 0.047869174s
period-256: re-touch 900 seats: 0.000665724s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 2

period-256: evolve 900 seats: 0.017710564s
period-256: derive 900 seats: 89.043205648s
period-256: register 900 seats: 0.044134089s
period-256: re-touch 900 seats: 0.000661404s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 1

period-256: evolve 1500 seats: 0.030417878s
period-256: derive 1500 seats: 148.398357915s
period-256: register 1500 seats: 0.075845268s
period-256: re-touch 1500 seats: 0.001078108s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 2

period-256: evolve 1500 seats: 0.029580618s
period-256: derive 1500 seats: 148.013944607s
period-256: register 1500 seats: 0.077890131s
period-256: re-touch 1500 seats: 0.001484377s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true
