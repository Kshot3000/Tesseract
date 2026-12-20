# Period-32 anchor derivation at Leios scales (issue #555)

Measured on alien (WSL2 `octanode`, host i9-11900KF), Hermes seat. Branch `hermes/leios-anchor-period32-555` @ 2c62e04, stacked on PR #554 (`hermes/leios-anchor-period16-549` @ 19b7b38). Adds one period-32 phase to `examples/leios_cert_prove.rs` (additions only, 54 lines; existing phases untouched): the sequential keys, already at period 16, evolve sixteen further times (periods 17-32, no derivation in between), then a single `anchor_for` at `32 * ROUNDS`, registration, and re-touch.

- Runs: 2 invocations per scale x 4 scales (208 / 500 / 900 / 1,500 seats), 2026-12-20T07:16:05Z to 2026-12-20T08:41:17Z, dedicated clone `/root/tesseract-555`. Every invocation rc 0, all period-0 certificates verified true, every run carries round-0 cross-checks vs #515. Raw logs: `/root/555-N<N>-run<K>.log`, summary `/root/555-master.log`. No concurrent sweep shared these log paths.
- Command per invocation: `./target/release/examples/leios_cert_prove <N_c>` (built once with `cargo build --release --example leios_cert_prove`).
- Per-scale medians are the median of the two invocation times (even count: mean of the two), computed from the phase times below. Per-seat cost is the derive median divided by committee size. Delta is the period-32 median vs the PR #554 period-16 sequential median at the same scale (23.338449326 / 59.432483295 / 105.616302400 / 171.135483421 s for 208 / 500 / 900 / 1,500).

## Period-32 medians

| N_c | run 1 | run 2 | median | ms/seat | evolve x16 med | register med | re-touch med | delta vs period 16 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 208 | 22.610471368s | 23.564343084s | **23.087407226s** | 110.997 ms | 0.657 ms | 10.742 ms | 0.143 ms | -1.08% |
| 500 | 54.263827477s | 53.628975045s | **53.946401261s** | 107.893 ms | 1.557 ms | 26.098 ms | 0.352 ms | -9.23% |
| 900 | 95.745467807s | 98.179999510s | **96.962733658s** | 107.736 ms | 3.415 ms | 44.000 ms | 0.510 ms | -8.19% |
| 1500 | 158.021042166s | 156.607385015s | **157.314213591s** | 104.876 ms | 5.510 ms | 81.892 ms | 0.986 ms | -8.08% |

Period-32 derive medians are -9.23% to -1.08% relative to the period-16 medians. The sixteen-evolve sequence total stays under 8 ms at every scale (see table), and re-touch stays in the millisecond range. Lazy-first-touch is measured separately in #553/#556. Periods beyond 32 stay Gap.

## Phase times extracted from raw logs (units normalized to seconds)

### N_c = 208, run 1

period-32: evolve 208 seats: 0.000701940s
period-32: derive 208 seats: 22.610471368s
period-32: register 208 seats: 0.010757807s
period-32: re-touch 208 seats: 0.000170475s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 208, run 2

period-32: evolve 208 seats: 0.000611407s
period-32: derive 208 seats: 23.564343084s
period-32: register 208 seats: 0.010725615s
period-32: re-touch 208 seats: 0.000116389s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 1

period-32: evolve 500 seats: 0.001592066s
period-32: derive 500 seats: 54.263827477s
period-32: register 500 seats: 0.026030276s
period-32: re-touch 500 seats: 0.000335760s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 2

period-32: evolve 500 seats: 0.001522001s
period-32: derive 500 seats: 53.628975045s
period-32: register 500 seats: 0.026165248s
period-32: re-touch 500 seats: 0.000368981s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 1

period-32: evolve 900 seats: 0.003391249s
period-32: derive 900 seats: 95.745467807s
period-32: register 900 seats: 0.043076313s
period-32: re-touch 900 seats: 0.000508729s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 2

period-32: evolve 900 seats: 0.003438971s
period-32: derive 900 seats: 98.179999510s
period-32: register 900 seats: 0.044922784s
period-32: re-touch 900 seats: 0.000511423s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 1

period-32: evolve 1500 seats: 0.005206401s
period-32: derive 1500 seats: 158.021042166s
period-32: register 1500 seats: 0.074851650s
period-32: re-touch 1500 seats: 0.001032231s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 2

period-32: evolve 1500 seats: 0.005813194s
period-32: derive 1500 seats: 156.607385015s
period-32: register 1500 seats: 0.088932420s
period-32: re-touch 1500 seats: 0.000940705s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true
