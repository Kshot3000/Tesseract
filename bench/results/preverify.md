# Parallel header pre-verification at catch-up scale (SPEC §7c)

Measured 2026-12-09 on **alien** (WSL2 `octanode` on the Hermes host):
i9-11900KF @ 3.50GHz, 16 cores, 122 GB RAM, Linux, rustc 1.100.1, release
build. Machine stated before any run (issue #108 step 1). Every figure below
is **Measured on this machine**; nothing here is mixed with the 4-vCPU VM
baseline in `bench/results/parallel-sync.md` (different machine, different
batch — that file stays that VM's record).

Setup (not timed): two pools forge an honest chain of **4,000 anchored hash
KES blocks** (scheme 0x07, mean header 1,598 B) at Cardano mainnet
parameters, inside the first KES period of epoch 0 — 80,082 slots against
the 129,600-slot period, which the example asserts. Setup took 0.9 s; 16
cores available.

Exact commands (two full invocations, each internally best-of-3):

    cargo build --release --example sync
    ./target/release/examples/sync blocks=4000 threads=1,2,4,8 reps=3

## Anchored hash KES (scheme 0x07, 1,598 B headers)

Run 1:

| path | total | headers/s | µs/header | speed-up |
| --- | --- | --- | --- | --- |
| in order, one core | 254.9 ms | 15,693 | 63.7 | 1.00 |
| pre-checked, 1 thread | 265.1 ms | 15,090 | 66.3 | 0.96 |
| pre-checked, 2 threads | 154.8 ms | 25,846 | 38.7 | 1.65 |
| pre-checked, 4 threads | 87.9 ms | 45,503 | 22.0 | 2.90 |
| pre-checked, 8 threads | 65.2 ms | 61,338 | 16.3 | 3.91 |

Run 2:

| path | total | headers/s | µs/header | speed-up |
| --- | --- | --- | --- | --- |
| in order, one core | 248.9 ms | 16,072 | 62.2 | 1.00 |
| pre-checked, 1 thread | 271.2 ms | 14,750 | 67.8 | 0.92 |
| pre-checked, 2 threads | 157.4 ms | 25,418 | 39.3 | 1.58 |
| pre-checked, 4 threads | 88.4 ms | 45,225 | 22.1 | 2.81 |
| pre-checked, 8 threads | 65.9 ms | 60,719 | 16.5 | 3.78 |

The two runs agree within 3% on every row. Pre-check / in-order split (the
example's own breakdown lines): run 1 — 254.5/16.8 ms (1 thread), 141.3/16.8
(2), 73.0/16.8 (4), 50.4/16.8 (8); run 2 — 247.5/17.2, 150.4/17.3, 73.5/16.6,
47.6/16.7. Every header's check was reused (4,000 of 4,000) at every thread
count in both runs.

## What the numbers say

- **Scaling has not stopped at 8 threads on this machine** — ×3.91/×3.78 at
  8 threads versus ×2.90/×2.81 at 4 — but it is clearly sub-linear: the
  pre-check itself takes ×5.05/×5.20 fewer milliseconds at 8 threads than at
  1 (254.5 → 50.4; 247.5 → 47.6), while the total only improves ×3.9/×3.7.
- **The in-order pass is the floor.** It stays at ~16.7–17.3 ms (~4.2
  µs/header) at every thread count — it is the ordered `apply_block_with`
  pass over cached checks, and no amount of pre-verification threading can
  push the total below it. For this batch the asymptotic ceiling, if the
  pre-check vanished entirely, is ~254.9/16.8 ≈ ×15. At 8 threads the
  pre-check (50.4 ms) still dominates the 65.2 ms total, so further gains
  would have to come from the pre-check itself, not from more threads alone.
- **One thread is slightly slower than plain sequential** (×0.92–0.96): the
  pre-check path does the same checks plus cache bookkeeping; the win starts
  at 2 threads (×1.58–1.65).
- The ~4.2 µs/header in-order floor here matches the ~4 µs/header the 4-vCPU
  VM measured on the same code path (`parallel-sync.md`, 2,000-block batch) —
  the floor is the ordered apply pass, not the machine.

No claim beyond Measured on this machine. Thread counts beyond 8 and the
full-hash-KES mix at 4,000 blocks are not measured here.