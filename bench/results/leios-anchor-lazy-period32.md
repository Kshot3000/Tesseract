# Lazy-first-touch anchor derivation at period 32 at Leios scales (issue #556)

Measured on alien (WSL2 `octanode`, host i9-11900KF), Hermes seat. Branch `hermes/lazy-first-touch-period32-556` @ a6dd3a7, stacked on PR #558 (`hermes/lazy-first-touch-period16-553` @ 1afd5b3). Adds one `lazy_first_touch(n, &c, 32)` call to `examples/leios_cert_prove.rs` (additions only, +3 lines; sequential and earlier lazy phases untouched): fresh keys with the same deterministic seed pattern, `evolve_to(32)` with no intermediate `anchor_for`, one first-touch `anchor_for` at `32 * ROUNDS`, registration in a fresh `AnchorBook`, re-touch. The first bottom-tree touch therefore happens directly at period 32.

- Runs: 2 invocations per scale x 4 scales (208 / 500 / 900 / 1,500 seats), 2026-12-20T09:06:05Z to 2026-12-20T11:00:11Z, dedicated clone `/root/tesseract-556`. Every invocation rc 0, all period-0 certificates verified true, every run carries round-0 cross-checks vs #515. Raw logs: `/root/556-N<N>-run<K>.log`, summary `/root/556-master.log`. No concurrent sweep shared these log paths.
- Command per invocation: `./target/release/examples/leios_cert_prove <N_c>` (built once with `cargo build --release --example leios_cert_prove`).
- Per-scale medians are the median of the two invocation times (even count: mean of the two), computed from the phase times below. Per-seat cost is the derive median divided by committee size. Delta is lazy period-32 median vs the PR #559 sequential period-32 median at the same scale (23.087407226 / 53.946401261 / 96.962733658 / 157.314213591 s for 208 / 500 / 900 / 1,500).

## Derive medians

| N_c (seats) | lazy P32 run 1 | lazy P32 run 2 | lazy P32 median | ms/seat | evolve_to med | keygen med | register med | re-touch med | sequential P32 median #555 (Cited) | delta vs sequential |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 208 | 23.377948329s | 24.408574616s | **23.893261473s** | 114.871 ms | 0.883 ms | 1422.122 ms | 12.001 ms | 0.167 ms | 23.087407226s | +3.49% |
| 500 | 57.972989392s | 56.589195956s | **57.281092674s** | 114.562 ms | 2.353 ms | 3573.757 ms | 27.575 ms | 0.302 ms | 53.946401261s | +6.18% |
| 900 | 102.523918881s | 101.055294027s | **101.789606454s** | 113.100 ms | 3.929 ms | 6344.483 ms | 45.381 ms | 0.625 ms | 96.962733658s | +4.98% |
| 1500 | 173.771532276s | 179.109099882s | **176.440316079s** | 117.627 ms | 6.869 ms | 10149.078 ms | 95.110 ms | 0.889 ms | 157.314213591s | +12.16% |

Lazy first-touch at period 32 is +3.49% to +12.16% versus the sequential period-32 medians at every scale — above sequential at all four scales, unlike period 16 (#553) where the sign was not uniform. The magnitude varies by scale (3.5% to 12.2%) and no controlled change separates key history, sweep conditions, or fresh-keygen state, so the premium is Measured and its mechanism stays Gap.

`evolve_to` itself is negligible (0.88–6.87 ms for the whole committee), as is registration (tens of ms total). Re-touches cost at most 1 ms for the whole committee at every scale — orders of magnitude below the first derivation — re-confirming that the build is paid once per period, not per touch, on the lazy path.

## Limits and Gaps

- Two runs per scale only; medians are the mean of two. No exclusive-access window (shared host, resident model).
- Only period 32 on the lazy path; periods beyond 32 stay **Gap** on both the lazy and sequential paths.
- Only the short-vote Telescope harness from #528. No claim is made about other certificate classes (full votes, ALBA lottery — see #515/#529) or about production KES parameters (this configuration uses 1,024 slots/period, not mainnet's 129,600).
- Mechanism for any lazy-vs-sequential delta stays **Gap**, as it did for #548's period-8 premium and #553's period-16 spread.

## Phase times extracted from raw logs (units normalized to seconds)

### N_c = 208, run 1

lazy-period-32: keygen 208 seats: 1.442095664s
lazy-period-32: evolve_to 208 seats: 0.000901767s
lazy-period-32: derive 208 seats: 23.377948329s
lazy-period-32: register 208 seats: 0.012872037s
lazy-period-32: re-touch 208 seats: 0.000122949s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 208, run 2

lazy-period-32: keygen 208 seats: 1.402149115s
lazy-period-32: evolve_to 208 seats: 0.000865180s
lazy-period-32: derive 208 seats: 24.408574616s
lazy-period-32: register 208 seats: 0.011129984s
lazy-period-32: re-touch 208 seats: 0.000210795s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 1

lazy-period-32: keygen 500 seats: 3.654850197s
lazy-period-32: evolve_to 500 seats: 0.002202871s
lazy-period-32: derive 500 seats: 57.972989392s
lazy-period-32: register 500 seats: 0.028258394s
lazy-period-32: re-touch 500 seats: 0.000332462s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 500, run 2

lazy-period-32: keygen 500 seats: 3.492664392s
lazy-period-32: evolve_to 500 seats: 0.002502415s
lazy-period-32: derive 500 seats: 56.589195956s
lazy-period-32: register 500 seats: 0.026890840s
lazy-period-32: re-touch 500 seats: 0.000271495s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 1

lazy-period-32: keygen 900 seats: 6.299671001s
lazy-period-32: evolve_to 900 seats: 0.004084787s
lazy-period-32: derive 900 seats: 102.523918881s
lazy-period-32: register 900 seats: 0.045137209s
lazy-period-32: re-touch 900 seats: 0.000541470s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 900, run 2

lazy-period-32: keygen 900 seats: 6.389294821s
lazy-period-32: evolve_to 900 seats: 0.003773170s
lazy-period-32: derive 900 seats: 101.055294027s
lazy-period-32: register 900 seats: 0.045624253s
lazy-period-32: re-touch 900 seats: 0.000707592s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 1

lazy-period-32: keygen 1500 seats: 10.137145680s
lazy-period-32: evolve_to 1500 seats: 0.007040428s
lazy-period-32: derive 1500 seats: 173.771532276s
lazy-period-32: register 1500 seats: 0.095924731s
lazy-period-32: re-touch 1500 seats: 0.000879798s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true

### N_c = 1500, run 2

lazy-period-32: keygen 1500 seats: 10.161010388s
lazy-period-32: evolve_to 1500 seats: 0.006697370s
lazy-period-32: derive 1500 seats: 179.109099882s
lazy-period-32: register 1500 seats: 0.094296204s
lazy-period-32: re-touch 1500 seats: 0.000898195s
cross-checks vs #515 in this run: 1; done line: all 5 certificates verified true
