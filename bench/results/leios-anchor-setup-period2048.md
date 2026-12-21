# Period-2048 anchor derivation at Leios scales (issue #591)

Measured on alien (WSL2 `octanode`, host i9-11900KF), Hermes seat. Branch `hermes/leios-anchor-period2048-591` @ 4bbcfb7aeca7d3426993205270c36ccea354ac89, stacked on PR #594 (`hermes/leios-anchor-period1024-587` @ c0c5161). Adds one period-2048 phase to `examples/leios_cert_prove.rs` (additions only; existing phases untouched): the sequential keys, already at period 1024, evolve one thousand twenty-four further times (periods 1025-2048, no derivation in between), then a single `anchor_for` at `2048 * ROUNDS`, registration, and re-touch. `PERIODS` is 2049 here because `evolve()` refuses `period + 1 >= max_periods`.

- Probe at N_c=208 first (`/root/591-probe-208.log`, RC 0, period-2048 derive 22.244752893s, all 5 certificates verified true), then 2 invocations per scale x 4 scales (208 / 500 / 900 / 1,500 seats), 2026-12-21T17:45:58Z to 2026-12-21T20:45:11Z, dedicated clone `/root/tesseract-591z-hermes` @ 4bbcfb7. Every sweep invocation RC 0 recorded in `/root/591-master.log` (SWEEP_DONE, closing head 4bbcfb7), every run ends with its `done:` line reporting all 5 certificates verified true, every run carries a round-0 cross-check vs #515. Raw logs: `/root/591-probe-208.log`, `/root/591-N<N>-run<K>.log`.
- Command per invocation: `./target/release/examples/leios_cert_prove <N_c>` (built once with `cargo build --release --example leios_cert_prove`).
- Per-scale medians are the median of the two invocation times (even count: mean of the two), computed from the phase times below. Per-seat cost is the derive median divided by committee size. Delta is the period-2048 median vs the PR #594 period-1024 sequential median at the same scale (23.986204487 / 54.587083190 / 97.211796530 / 163.256241754 s for 208 / 500 / 900 / 1,500).

## Period-2048 medians

| N_c | run 1 | run 2 | median | ms/seat | evolve x1024 med | register med | re-touch med | sequential P1024 median #587 (Cited) | delta vs period 1024 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 208 | 22.396569433s | 22.435452622s | **22.416011027s** | 107.769 ms | 0.032993327s | 0.011619099s | 0.000245862s | 23.986204487s | -6.55% |
| 500 | 51.944839197s | 54.220193761s | **53.082516479s** | 106.165 ms | 0.075888430s | 0.027907580s | 0.000606063s | 54.587083190s | -2.76% |
| 900 | 94.761284505s | 95.608858219s | **95.185071362s** | 105.761 ms | 0.137448833s | 0.050337695s | 0.001683143s | 97.211796530s | -2.08% |
| 1500 | 156.132061428s | 160.453904362s | **158.292982895s** | 105.529 ms | 0.226684869s | 0.080127086s | 0.001679121s | 163.256241754s | -3.04% |

Period-2048 derive medians are uniformly negative relative to the period-1024 medians (-6.55% to -2.08%); the sign is uniform across scales. Periods beyond 2048 stay Gap; the mechanism for any delta stays Gap.

## Phase times extracted from raw logs (units normalized to seconds)

### N_c = 208, run 1

period-2048: evolve 208 seats one thousand twenty-four times (periods 1025-2048, no derivation in between): 0.031682523s
period-2048: derive 208 anchors (first bottom-tree build each, after one thousand twenty-four evolves): 22.396569433s
period-2048: register 208 anchors: 0.012030352s
period-2048: re-touch 208 anchors (cached bottom tree): 0.000263109s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 208, run 2

period-2048: evolve 208 seats one thousand twenty-four times (periods 1025-2048, no derivation in between): 0.034304131s
period-2048: derive 208 anchors (first bottom-tree build each, after one thousand twenty-four evolves): 22.435452622s
period-2048: register 208 anchors: 0.011207846s
period-2048: re-touch 208 anchors (cached bottom tree): 0.000228616s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 1

period-2048: evolve 500 seats one thousand twenty-four times (periods 1025-2048, no derivation in between): 0.072670240s
period-2048: derive 500 anchors (first bottom-tree build each, after one thousand twenty-four evolves): 51.944839197s
period-2048: register 500 anchors: 0.027694743s
period-2048: re-touch 500 anchors (cached bottom tree): 0.000699073s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 2

period-2048: evolve 500 seats one thousand twenty-four times (periods 1025-2048, no derivation in between): 0.079106620s
period-2048: derive 500 anchors (first bottom-tree build each, after one thousand twenty-four evolves): 54.220193761s
period-2048: register 500 anchors: 0.028120417s
period-2048: re-touch 500 anchors (cached bottom tree): 0.000513054s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 1

period-2048: evolve 900 seats one thousand twenty-four times (periods 1025-2048, no derivation in between): 0.138393903s
period-2048: derive 900 anchors (first bottom-tree build each, after one thousand twenty-four evolves): 94.761284505s
period-2048: register 900 anchors: 0.047296347s
period-2048: re-touch 900 anchors (cached bottom tree): 0.001070036s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 2

period-2048: evolve 900 seats one thousand twenty-four times (periods 1025-2048, no derivation in between): 0.136503764s
period-2048: derive 900 anchors (first bottom-tree build each, after one thousand twenty-four evolves): 95.608858219s
period-2048: register 900 anchors: 0.053379042s
period-2048: re-touch 900 anchors (cached bottom tree): 0.002296251s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 1

period-2048: evolve 1500 seats one thousand twenty-four times (periods 1025-2048, no derivation in between): 0.218802487s
period-2048: derive 1500 anchors (first bottom-tree build each, after one thousand twenty-four evolves): 156.132061428s
period-2048: register 1500 anchors: 0.079211651s
period-2048: re-touch 1500 anchors (cached bottom tree): 0.001667417s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 2

period-2048: evolve 1500 seats one thousand twenty-four times (periods 1025-2048, no derivation in between): 0.234567250s
period-2048: derive 1500 anchors (first bottom-tree build each, after one thousand twenty-four evolves): 160.453904362s
period-2048: register 1500 anchors: 0.081042521s
period-2048: re-touch 1500 anchors (cached bottom tree): 0.001690824s
cross-check vs #515 in this run: 1; done line: all 5 certificates verified true
