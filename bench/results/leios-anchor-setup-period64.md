# Period-64 anchor derivation at Leios scales (issue #565)

Measured on alien (WSL2 `octanode`, host i9-11900KF), Hermes seat. Branch `hermes/leios-anchor-period64-565` @ 6b67ccf, stacked on PR #559 (`hermes/leios-anchor-period32-555` @ 50eaa9f). Adds one period-64 phase to `examples/leios_cert_prove.rs` (additions only; existing phases untouched): the sequential keys, already at period 32, evolve thirty-two further times (periods 33-64, no derivation in between), then a single `anchor_for` at `64 * ROUNDS`, registration, and re-touch. `PERIODS` is 65 here because `evolve()` refuses `period + 1 >= max_periods`.

- Runs: 2 invocations per scale x 4 scales (208 / 500 / 900 / 1,500 seats), 2026-12-20T14:35:45Z to 2026-12-20T16:11:03Z, dedicated clone `/root/tesseract-565`. Every invocation rc 0, all period-0 certificates verified true, every run carries round-0 cross-checks vs #515. Raw logs: `/root/565-N<N>-run<K>.log`, summary `/root/565-master.log`. No concurrent sweep shared these log paths.
- Command per invocation: `./target/release/examples/leios_cert_prove <N_c>` (built once with `cargo build --release --example leios_cert_prove`).
- Per-scale medians are the median of the two invocation times (even count: mean of the two), computed from the phase times below. Per-seat cost is the derive median divided by committee size. Delta is the period-64 median vs the PR #559 period-32 sequential median at the same scale (23.087407226 / 53.946401261 / 96.962733658 / 157.314213591 s for 208 / 500 / 900 / 1,500).

## Period-64 medians

| N_c | run 1 | run 2 | median | ms/seat | evolve x32 med | register med | re-touch med | delta vs period 32 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 208 | 21.031429424s | 22.511539829s | **21.771484626s** | 104.671 ms | 1.088 ms | 11.276 ms | 0.107 ms | -5.70% |
| 500 | 54.081486574s | 51.211369146s | **52.646427860s** | 105.293 ms | 2.858 ms | 27.579 ms | 0.499 ms | -2.41% |
| 900 | 92.191763343s | 93.469211687s | **92.830487515s** | 103.145 ms | 5.067 ms | 48.573 ms | 0.594 ms | -4.26% |
| 1500 | 157.651235672s | 155.805110312s | **156.728172992s** | 104.485 ms | 8.537 ms | 79.830 ms | 1.056 ms | -0.37% |

Period-64 derive medians are -5.70% to -0.37% relative to the period-32 medians. The thirty-two-evolve sequence total stays under 10 ms at every scale, and re-touch stays in the millisecond range. Lazy-first-touch at period 64 is measured separately in #566. Periods beyond 64 stay Gap.

## Phase times extracted from raw logs (units normalized to seconds)

### N_c = 208, run 1

period-64: evolve 208 seats: 0.001156412s
period-64: derive 208 seats: 21.031429424s
period-64: register 208 seats: 0.012323616s
period-64: re-touch 208 seats: 0.000101277s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 208, run 2

period-64: evolve 208 seats: 0.001020447s
period-64: derive 208 seats: 22.511539829s
period-64: register 208 seats: 0.010228426s
period-64: re-touch 208 seats: 0.000113698s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 1

period-64: evolve 500 seats: 0.002874127s
period-64: derive 500 seats: 54.081486574s
period-64: register 500 seats: 0.029610370s
period-64: re-touch 500 seats: 0.000389457s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 2

period-64: evolve 500 seats: 0.002841527s
period-64: derive 500 seats: 51.211369146s
period-64: register 500 seats: 0.025547412s
period-64: re-touch 500 seats: 0.000607737s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 1

period-64: evolve 900 seats: 0.005069497s
period-64: derive 900 seats: 92.191763343s
period-64: register 900 seats: 0.051507854s
period-64: re-touch 900 seats: 0.000592260s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 2

period-64: evolve 900 seats: 0.005063523s
period-64: derive 900 seats: 93.469211687s
period-64: register 900 seats: 0.045637667s
period-64: re-touch 900 seats: 0.000595293s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 1

period-64: evolve 1500 seats: 0.008348752s
period-64: derive 1500 seats: 157.651235672s
period-64: register 1500 seats: 0.085646703s
period-64: re-touch 1500 seats: 0.001178998s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 2

period-64: evolve 1500 seats: 0.008726089s
period-64: derive 1500 seats: 155.805110312s
period-64: register 1500 seats: 0.074014177s
period-64: re-touch 1500 seats: 0.000932082s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true
