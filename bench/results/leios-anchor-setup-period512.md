# Period-512 anchor derivation at Leios scales (issue #582)

Measured on alien (WSL2 `octanode`, host i9-11900KF), Hermes seat. Branch `hermes/leios-anchor-period512-582` @ de33bd3, stacked on PR #583 (`hermes/leios-anchor-period256-578` @ 775ad05). Adds one period-512 phase to `examples/leios_cert_prove.rs` (additions only; existing phases untouched): the sequential keys, already at period 256, evolve two hundred fifty-six further times (periods 257-512, no derivation in between), then a single `anchor_for` at `512 * ROUNDS`, registration, and re-touch. `PERIODS` is 513 here because `evolve()` refuses `period + 1 >= max_periods`.

- Probe at N_c=208 first (`/root/582-probe-208.log`, period-512 derive 21.499785025s, all 5 certificates verified true), then 2 invocations per scale x 4 scales (208 / 500 / 900 / 1,500 seats), 2026-12-21T08:19:39Z to 2026-12-21T10:34:44Z, dedicated clone `/root/tesseract-582h` at de33bd3, clean. Every one of the 9 logs (probe + 8 sweep) ends with its `done:` line reporting all 5 certificates verified true, every run carries a round-0 cross-check vs #515, and every sweep run carries RC 0 in `/root/582-master.log` (all 8 RCs 0, SWEEP_DONE at de33bd3). Raw logs: `/root/582-probe-208.log`, `/root/582-N<N>-run<K>.log`. No concurrent sweep shared these log paths.
- Command per invocation: `./target/release/examples/leios_cert_prove <N_c>` (built once with `cargo build --release --example leios_cert_prove`).
- Per-scale medians are the median of the two invocation times (even count: mean of the two), computed from the phase times below. Per-seat cost is the derive median divided by committee size. Delta is the period-512 median vs the PR #583 period-256 sequential median at the same scale (21.228205178 / 49.311416604 / 88.540276049 / 148.206151261 s for 208 / 500 / 900 / 1,500), shown in the Cited column in every row.

## Period-512 medians

| N_c | run 1 | run 2 | median | ms/seat | evolve x256 med | register med | re-touch med | sequential period-256 median #578 (Cited) | delta vs period 256 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 208 | 20.550770944s | 20.656968154s | **20.603869549s** | 99.057 ms | 0.007448939s | 0.011172845s | 0.000286246s | 21.228205178s | -2.94% |
| 500 | 54.549114533s | 50.302958713s | **52.426036623s** | 104.852 ms | 0.020106717s | 0.025074028s | 0.000469472s | 49.311416604s | +6.32% |
| 900 | 90.962965652s | 89.155530398s | **90.059248025s** | 100.066 ms | 0.032816779s | 0.046760623s | 0.000730528s | 88.540276049s | +1.72% |
| 1500 | 151.863227659s | 170.409533644s | **161.136380651s** | 107.424 ms | 0.056935743s | 0.078151736s | 0.001531150s | 148.206151261s | +8.72% |

Period-512 derive medians are -2.94% to +8.72% relative to the period-256 medians. Periods beyond 512 stay Gap; the mechanism for any delta stays Gap.

## Phase times extracted from raw logs (units normalized to seconds)

### N_c = 208, run 1

period-512: evolve 208 seats: 0.007610051s
period-512: derive 208 seats: 20.550770944s
period-512: register 208 seats: 0.011798667s
period-512: re-touch 208 seats: 0.000334225s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 208, run 2

period-512: evolve 208 seats: 0.007287827s
period-512: derive 208 seats: 20.656968154s
period-512: register 208 seats: 0.010547023s
period-512: re-touch 208 seats: 0.000238267s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 1

period-512: evolve 500 seats: 0.021511064s
period-512: derive 500 seats: 54.549114533s
period-512: register 500 seats: 0.025293653s
period-512: re-touch 500 seats: 0.000440868s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 2

period-512: evolve 500 seats: 0.018702370s
period-512: derive 500 seats: 50.302958713s
period-512: register 500 seats: 0.024854403s
period-512: re-touch 500 seats: 0.000498076s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 1

period-512: evolve 900 seats: 0.032635910s
period-512: derive 900 seats: 90.962965652s
period-512: register 900 seats: 0.042995288s
period-512: re-touch 900 seats: 0.000715392s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 2

period-512: evolve 900 seats: 0.032997648s
period-512: derive 900 seats: 89.155530398s
period-512: register 900 seats: 0.050525958s
period-512: re-touch 900 seats: 0.000745664s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 1

period-512: evolve 1500 seats: 0.055141791s
period-512: derive 1500 seats: 151.863227659s
period-512: register 1500 seats: 0.075466524s
period-512: re-touch 1500 seats: 0.001443139s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 2

period-512: evolve 1500 seats: 0.058729696s
period-512: derive 1500 seats: 170.409533644s
period-512: register 1500 seats: 0.080836948s
period-512: re-touch 1500 seats: 0.001619162s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true
