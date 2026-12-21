# Lazy-first-touch anchor derivation at period 512 at Leios scales (issue #584)

Measured on alien (WSL2 `octanode`, host i9-11900KF), Hermes seat. Branch `hermes/leios-anchor-lazy-period512-584` @ 4995bce49340c52d9c614096241a153966e40368, stacked on PR #589 (`hermes/leios-anchor-period512-582` @ 04cf37f). Adds a `lazy_first_touch(n, &c, 512)` call to `examples/leios_cert_prove.rs` (additions only): fresh keys with the same deterministic seed pattern, `evolve_to(512)` with no intermediate `anchor_for`, one first-touch `anchor_for` at `512 * ROUNDS`, registration in a fresh `AnchorBook`, re-touch. The `lazy_first_touch` helper is ported verbatim from PR #579 (hermes/lazy-first-touch-period128-574 @ 90dd66f, itself ported unchanged from the lazy chain 459bf79); sequential phases are untouched. `PERIODS` is already 513 on this base, so period 512 is reachable.

- Probe at N_c=208 first (`/root/584-probe-208.log`, RC 0, lazy-period-512 derive 23.829990799s, all 5 certificates verified true), then 2 invocations per scale x 4 scales (208 / 500 / 900 / 1,500 seats), 2026-12-21T11:33:29Z to 2026-12-21T14:04:29Z, dedicated clone `/root/tesseract-584h` @ 4995bce. Every sweep invocation RC 0 recorded in `/root/584-master.log` (SWEEP_DONE, closing head 4995bce), every run ends with its `done:` line reporting all 5 certificates verified true. Raw logs: `/root/584-probe-208.log`, `/root/584-N<N>-run<K>.log`.
- Command per invocation: `./target/release/examples/leios_cert_prove <N_c>` (built once with `cargo build --release --example leios_cert_prove`).
- Per-scale medians are the median of the two invocation times (even count: mean of the two), computed from the phase times below. Per-seat cost is the derive median divided by committee size. Delta is the lazy period-512 median vs the PR #589 sequential period-512 median at the same scale (20.603869549 / 52.426036623 / 90.059248025 / 161.136380651 s for 208 / 500 / 900 / 1,500).

## Derive medians

| N_c (seats) | lazy P512 run 1 | lazy P512 run 2 | lazy P512 median | ms/seat | evolve_to med | keygen med | register med | re-touch med | sequential P512 median #582 (Cited) | delta vs sequential |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 208 | 23.275164325s | 22.931474426s | **23.103319375s** | 111.074 ms | 15.309 ms | 11450.959 ms | 11.365 ms | 0.232 ms | 20.603869549s | +12.13% |
| 500 | 56.867779391s | 58.925267655s | **57.896523523s** | 115.793 ms | 38.444 ms | 29146.659 ms | 27.802 ms | 0.600 ms | 52.426036623s | +10.43% |
| 900 | 100.461523597s | 101.533813709s | **100.997668653s** | 112.220 ms | 71.458 ms | 51328.938 ms | 52.694 ms | 1.115 ms | 90.059248025s | +12.15% |
| 1500 | 178.798645393s | 179.226543594s | **179.012594493s** | 119.342 ms | 111.278 ms | 86819.957 ms | 92.718 ms | 1.806 ms | 161.136380651s | +11.09% |

Lazy first-touch at period 512 is uniformly positive across scales (+10.43% to +12.15%). The magnitude varies by scale, and no controlled change separates key history, sweep conditions, or fresh-keygen state, so the premium/discount is Measured and its mechanism stays Gap.

`evolve_to` itself is negligible (15.309 ms to 111.278 ms for the whole committee), and registration stays at or below 92.718 ms for the whole committee at every scale. Re-touches cost at most 1.806 ms for the whole committee at every scale - orders of magnitude below the first derivation - confirming that the build is paid once per period, not per touch, on the lazy path.

## Limits and Gaps

- Two runs per scale only; medians are the mean of two. No exclusive-access window (shared host, resident model).
- Only period 512 on the lazy path in this packet; periods beyond 512 stay **Gap** on both the lazy and sequential paths.
- Only the short-vote Telescope harness from #528. No claim is made about other certificate classes (full votes, ALBA lottery - see #515/#529) or about production KES parameters (this configuration uses 1,024 slots/period, not mainnet's 129,600).
- Mechanism for any lazy-vs-sequential delta stays **Gap**, as it did for #548, #553, #556, #566, #574, and #580.

## Phase times extracted from raw logs (units normalized to seconds)

### N_c = 208, run 1

lazy-period-512: keygen 208 fresh seats: 11.443057787s
lazy-period-512: evolve_to 208 seats: 0.015651384s
lazy-period-512: derive 208 anchors: 23.275164325s
lazy-period-512: register 208 anchors: 0.011584983s
lazy-period-512: re-touch 208 anchors: 0.000218516s
done line: all 5 certificates verified true

### N_c = 208, run 2

lazy-period-512: keygen 208 fresh seats: 11.458859435s
lazy-period-512: evolve_to 208 seats: 0.014966985s
lazy-period-512: derive 208 anchors: 22.931474426s
lazy-period-512: register 208 anchors: 0.011144800s
lazy-period-512: re-touch 208 anchors: 0.000245130s
done line: all 5 certificates verified true

### N_c = 500, run 1

lazy-period-512: keygen 500 fresh seats: 28.947363979s
lazy-period-512: evolve_to 500 seats: 0.038937026s
lazy-period-512: derive 500 anchors: 56.867779391s
lazy-period-512: register 500 anchors: 0.028416751s
lazy-period-512: re-touch 500 anchors: 0.000629993s
done line: all 5 certificates verified true

### N_c = 500, run 2

lazy-period-512: keygen 500 fresh seats: 29.345953595s
lazy-period-512: evolve_to 500 seats: 0.037951871s
lazy-period-512: derive 500 anchors: 58.925267655s
lazy-period-512: register 500 anchors: 0.027186943s
lazy-period-512: re-touch 500 anchors: 0.000570866s
done line: all 5 certificates verified true

### N_c = 900, run 1

lazy-period-512: keygen 900 fresh seats: 50.035071103s
lazy-period-512: evolve_to 900 seats: 0.067430983s
lazy-period-512: derive 900 anchors: 100.461523597s
lazy-period-512: register 900 anchors: 0.052243913s
lazy-period-512: re-touch 900 anchors: 0.001291933s
done line: all 5 certificates verified true

### N_c = 900, run 2

lazy-period-512: keygen 900 fresh seats: 52.622805026s
lazy-period-512: evolve_to 900 seats: 0.075485358s
lazy-period-512: derive 900 anchors: 101.533813709s
lazy-period-512: register 900 anchors: 0.053143934s
lazy-period-512: re-touch 900 anchors: 0.000937077s
done line: all 5 certificates verified true

### N_c = 1500, run 1

lazy-period-512: keygen 1500 fresh seats: 85.257739352s
lazy-period-512: evolve_to 1500 seats: 0.110425881s
lazy-period-512: derive 1500 anchors: 178.798645393s
lazy-period-512: register 1500 anchors: 0.082559229s
lazy-period-512: re-touch 1500 anchors: 0.001876862s
done line: all 5 certificates verified true

### N_c = 1500, run 2

lazy-period-512: keygen 1500 fresh seats: 88.382173852s
lazy-period-512: evolve_to 1500 seats: 0.112129927s
lazy-period-512: derive 1500 anchors: 179.226543594s
lazy-period-512: register 1500 anchors: 0.102876785s
lazy-period-512: re-touch 1500 anchors: 0.001734258s
done line: all 5 certificates verified true
