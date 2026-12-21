# Period-1024 anchor derivation at Leios scales (issue #587)

Measured on alien (WSL2 `octanode`, host i9-11900KF), Hermes seat. Branch `hermes/leios-anchor-period1024-587` @ 52d3f69, stacked on PR #589 (`hermes/leios-anchor-period512-582` @ 04cf37f). Adds one period-1024 phase to `examples/leios_cert_prove.rs` (additions only; existing phases untouched): the sequential keys, already at period 512, evolve five hundred twelve further times (periods 513-1024, no derivation in between), then a single `anchor_for` at `1024 * ROUNDS`, registration, and re-touch. `PERIODS` is 1025 here because `evolve()` refuses `period + 1 >= max_periods`.

- Probe at N_c=208 first (`/root/587-probe-208.log`, RC 0, period-1024 derive 22.618330355s, all 5 certificates verified true), then 2 invocations per scale x 4 scales (208 / 500 / 900 / 1,500 seats), 2026-12-21T14:07:05Z to 2026-12-21T16:44:32Z (master-log window), dedicated clone `/root/tesseract-587h` at 52d3f69, clean. Every one of the 9 logs (probe + 8 sweep) ends with its `done:` line reporting all 5 certificates verified true, every run carries round-0 cross-checks vs #515, and the master log `/root/587-master.log` records RC 0 for the build, the probe and all 8 sweep runs plus SWEEP_DONE at 52d3f69. Raw logs: `/root/587-probe-208.log`, `/root/587-N<N>-run<K>.log`. No concurrent bench shared these log paths; the #584 sweep had completed (SWEEP_DONE 14:04:29Z) and no cargo/bench process was running when this sweep launched.
- Command per invocation: `./target/release/examples/leios_cert_prove <N_c>` (built once with `cargo build --release --example leios_cert_prove`).
- Per-scale medians are the median of the two invocation times (even count: mean of the two), computed from the phase times below. Per-seat cost is the derive median divided by committee size. Delta is the period-1024 median vs the PR #589 period-512 sequential median at the same scale (20.603869549 / 52.426036623 / 90.059248025 / 161.136380651 s for 208 / 500 / 900 / 1,500).

## Period-1024 medians

| N_c | run 1 | run 2 | median | ms/seat | evolve x512 med | register med | re-touch med | Cited sequential period-512 median | delta vs period 512 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 208 | 23.137596432s | 24.834812542s | **23.986204487s** | 115.318 ms | 0.016219964s | 0.011475427s | 0.000231415s | 20.603869549s | +16.42% |
| 500 | 54.551631494s | 54.622534887s | **54.587083190s** | 109.174 ms | 0.038842171s | 0.028910685s | 0.000631398s | 52.426036623s | +4.12% |
| 900 | 97.241252031s | 97.182341029s | **97.211796530s** | 108.013 ms | 0.069132726s | 0.048608133s | 0.001137457s | 90.059248025s | +7.94% |
| 1500 | 163.663368936s | 162.849114571s | **163.256241754s** | 108.837 ms | 0.120455935s | 0.087595660s | 0.001924240s | 161.136380651s | +1.32% |

Period-1024 derive medians are +1.32% to +16.42% relative to the period-512 medians. Periods beyond 1024 stay Gap; the mechanism for any delta stays Gap. Lazy-first-touch at period 1024 is not measured by this packet.

## Phase times extracted from raw logs (units normalized to seconds)

### N_c = 208, probe

period-1024: evolve 208 seats: 0.015809074s
period-1024: derive 208 seats: 22.618330355s
period-1024: register 208 seats: 0.012220989s
period-1024: re-touch 208 seats: 0.000229251s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 208, run1

period-1024: evolve 208 seats: 0.015810048s
period-1024: derive 208 seats: 23.137596432s
period-1024: register 208 seats: 0.011260479s
period-1024: re-touch 208 seats: 0.000234427s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 208, run2

period-1024: evolve 208 seats: 0.016629880s
period-1024: derive 208 seats: 24.834812542s
period-1024: register 208 seats: 0.011690376s
period-1024: re-touch 208 seats: 0.000228403s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run1

period-1024: evolve 500 seats: 0.039271515s
period-1024: derive 500 seats: 54.551631494s
period-1024: register 500 seats: 0.028806292s
period-1024: re-touch 500 seats: 0.000548980s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run2

period-1024: evolve 500 seats: 0.038412828s
period-1024: derive 500 seats: 54.622534887s
period-1024: register 500 seats: 0.029015078s
period-1024: re-touch 500 seats: 0.000713816s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run1

period-1024: evolve 900 seats: 0.068120850s
period-1024: derive 900 seats: 97.241252031s
period-1024: register 900 seats: 0.049746956s
period-1024: re-touch 900 seats: 0.001169866s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run2

period-1024: evolve 900 seats: 0.070144601s
period-1024: derive 900 seats: 97.182341029s
period-1024: register 900 seats: 0.047469311s
period-1024: re-touch 900 seats: 0.001105049s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run1

period-1024: evolve 1500 seats: 0.122084030s
period-1024: derive 1500 seats: 163.663368936s
period-1024: register 1500 seats: 0.088141338s
period-1024: re-touch 1500 seats: 0.001778844s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run2

period-1024: evolve 1500 seats: 0.118827841s
period-1024: derive 1500 seats: 162.849114571s
period-1024: register 1500 seats: 0.087049982s
period-1024: re-touch 1500 seats: 0.002069637s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true
