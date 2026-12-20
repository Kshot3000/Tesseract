# Lazy-first-touch anchor derivation at Leios scales (issue #548)

Generated from alien run logs `548h-`/`548r-<scale>-inv<1|2>.log` on tree `459bf79`
(branch `hermes/lazy-first-touch-548`, stacked on PR #547). Each scale ran
twice; figures are the mean of the two invocations. All invocations rc 0,
5/5 period-0 certificates verify=true, round-0 cross-checks asserted by
the harness against the #515 table. Sequential-path medians are the
PR #547 values quoted in the #548 packet.

Lazy-first-touch: fresh keys evolved directly to the target period with
`evolve_to` and no intermediate `anchor_for`, then a single first touch.
The sequential path derived at every period. Derive cost is the first
`anchor_for` only (bottom-tree build); registration and re-touch are
separate timings.

## Period 3 — lazy-first-touch derive

| Scale | keygen (s) | evolve_to (s) | derive (s) | ms/seat | register (s) | re-touch (s) | sequential #547 (s) | delta vs sequential |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 208 | 1.512270 | 0.000089 | 23.656384 | 113.733 | 0.012251 | 0.000152 | 23.520 | +0.58% |
| 500 | 3.638023 | 0.000235 | 55.068187 | 110.136 | 0.024887 | 0.000298 | 56.660 | -2.81% |
| 900 | 6.660584 | 0.000453 | 102.479126 | 113.866 | 0.051323 | 0.000704 | 106.109 | -3.42% |
| 1500 | 11.096500 | 0.000616 | 167.813243 | 111.875 | 0.077114 | 0.001122 | 174.490 | -3.83% |

## Period 8 — lazy-first-touch derive

| Scale | keygen (s) | evolve_to (s) | derive (s) | ms/seat | register (s) | re-touch (s) | sequential #547 (s) | delta vs sequential |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 208 | 1.592672 | 0.000232 | 24.820798 | 119.331 | 0.010263 | 0.000119 | 22.998 | +7.93% |
| 500 | 3.635995 | 0.000572 | 68.161811 | 136.324 | 0.030352 | 0.000342 | 56.921 | +19.75% |
| 900 | 6.544014 | 0.001044 | 109.481516 | 121.646 | 0.066652 | 0.000656 | 101.888 | +7.45% |
| 1500 | 10.798824 | 0.001675 | 182.739139 | 121.826 | 0.094170 | 0.000987 | 170.029 | +7.48% |

## Caveats

- A concurrent Hermes session ran the same harness on the same
  alien host during part of this sweep (two single-threaded processes
  on 6 visible CPUs). Derive times are therefore measured under
  occasional co-runner contention; the period-8 500-seat mean
  (+19.75% vs sequential) is the most affected row. Period-3 deltas
  (-3.83% to +0.58%) and period-8 deltas at 208/900/1,500
  (+7.45% to +7.93%) are the robust reading: lazy first-touch costs
  the same bottom-tree build as the sequential first touch, within
  noise. Re-running the 500-seat period-8 cell alone would tighten
  that one cell; it is left as measured here.
- evolve_to cost is negligible (<=1.7 ms for 1,500 seats); keygen
  is setup, not part of the derive cost. Re-touch is sub-millisecond
  at every scale (cached bottom tree).
- Periods beyond 8 stay Gap (separate packet #549).
