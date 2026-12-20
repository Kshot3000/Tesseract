# Period-16 anchor derivation at Leios scales (issue #549)

Measured on alien (WSL2 `octanode`, host i9-11900KF), Hermes seat. Branch `hermes/leios-anchor-period16-549` @ 3c4f057, stacked on PR #547 (`hermes/leios-anchor-period3plus-545` @ f1499ff). Adds one period-16 phase to `examples/leios_cert_prove.rs` (additions only; existing phases untouched): the sequential keys, already at period 8, evolve eight further times (periods 9-16, no derivation in between), then a single `anchor_for` at `16 * ROUNDS`, registration, and re-touch.

- Runs: 2 invocations per scale x 4 scales (208 / 500 / 900 / 1,500 seats). Every invocation rc 0, all period-0 certificates verified true, every run carries round-0 cross-checks vs #515. Raw logs: `/root/549b-<N>-run<K>.log`, summary `/root/549b-summary.log`. This clean sweep (2026-12-20T03:05:45Z to 04:23:03Z, dedicated clone `/root/tesseract-549b`) replaced a first sweep whose log files were raced by a duplicate concurrent run writing the same filenames; the first sweep's values are not used here.
- Command per invocation: `./target/release/examples/leios_cert_prove <N_c>` (built once with `cargo build --release --example leios_cert_prove`).
- Per-scale medians are the median of the two invocation times (even count: mean of the two), computed from the phase times below. Per-seat cost is the derive median divided by committee size. Delta is the period-16 median vs the PR #547 period-8 sequential median at the same scale (22.997928041 / 56.921365606 / 101.887595975 / 170.029452303 s for 208 / 500 / 900 / 1,500).

## Period-16 medians

| N_c | run 1 | run 2 | median | ms/seat | evolve x8 med | register med | re-touch med | delta vs period 8 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 208 | 23.780456024s | 22.896442628s | **23.338449326s** | 112.204 ms | 0.433 ms | 10.879 ms | 0.176 ms | +1.48% |
| 500 | 60.234376835s | 58.630589756s | **59.432483295s** | 118.865 ms | 1.149 ms | 26.867 ms | 0.283 ms | +4.41% |
| 900 | 104.769702542s | 106.462902257s | **105.616302400s** | 117.351 ms | 3.184 ms | 63.389 ms | 0.739 ms | +3.66% |
| 1500 | 174.896694620s | 167.374272222s | **171.135483421s** | 114.090 ms | 3.708 ms | 87.462 ms | 0.851 ms | +0.65% |

Period-16 derive medians are within +0.65% to +4.41% of the period-8 medians. Period-index independence holds at 16 within run noise. The eight-evolve sequence total stays under 4 ms at every scale (0.43-3.71 ms medians; see table), and re-touch stays in the millisecond range. Lazy-first-touch is measured separately in #548 (PR #552). Periods beyond 16 stay Gap.

## Phase times extracted from raw logs (units normalized to seconds)

### N_c = 208, run 1

period-16: evolve 208 seats: 0.000454071s
period-16: derive 208 seats: 23.780456024s
period-16: register 208 seats: 0.010836133s
period-16: re-touch 208 seats: 0.000122033s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 208, run 2

period-16: evolve 208 seats: 0.000411851s
period-16: derive 208 seats: 22.896442628s
period-16: register 208 seats: 0.010922328s
period-16: re-touch 208 seats: 0.000229064s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 1

period-16: evolve 500 seats: 0.001246156s
period-16: derive 500 seats: 60.234376835s
period-16: register 500 seats: 0.027792252s
period-16: re-touch 500 seats: 0.000277718s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 2

period-16: evolve 500 seats: 0.001052598s
period-16: derive 500 seats: 58.630589756s
period-16: register 500 seats: 0.025942239s
period-16: re-touch 500 seats: 0.000288163s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 1

period-16: evolve 900 seats: 0.002624768s
period-16: derive 900 seats: 104.769702542s
period-16: register 900 seats: 0.052941232s
period-16: re-touch 900 seats: 0.000968524s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 2

period-16: evolve 900 seats: 0.003742721s
period-16: derive 900 seats: 106.462902257s
period-16: register 900 seats: 0.073837516s
period-16: re-touch 900 seats: 0.000509435s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 1

period-16: evolve 1500 seats: 0.003662511s
period-16: derive 1500 seats: 174.896694620s
period-16: register 1500 seats: 0.082649836s
period-16: re-touch 1500 seats: 0.000881173s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 2

period-16: evolve 1500 seats: 0.003753457s
period-16: derive 1500 seats: 167.374272222s
period-16: register 1500 seats: 0.092275095s
period-16: re-touch 1500 seats: 0.000820745s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

