# GPU WOTS+ verify confirm record: does the 06:37 re-report reproduce? (issue #537)

Re-run of the #517 GPU WOTS+ verify confirm configuration on alien, to
resolve the discrepancy flagged in #530 / PR #535 between the first
#517 report (2026-12-19T05:45:10Z) and its later re-report
(2026-12-19T06:37:53Z). This packet did not edit the landed #535
record (`bench/results/gpu-wots-cuda.md`, PR #535, still open); this
file is the fresh measurement only. Research/test only: no fees, no
real funds, no mainnet. Covers the WOTS+ chain-hashing verify kernel
only — no end-to-end certificate-verify claim. The SHA-256 GPU path
stays **Gap** (no SHA-256 probe exists in `bench/gpu-wots`).

## Verdict (Measured)

The **06:37:53Z re-report reproduces** on both cards; the 05:45:10Z
report's GPU0 idle-window figure does not.

- GPU0 fresh (2026-12-19T17:58:26Z-18:00:18Z): 35.016 / 35.826 ms
  end-to-end, 3,743,193 / 3,658,550 sigs/s — against the 06:37
  confirm 33.4 ms / 3,919,581 sigs/s (within ~6% on time) and against
  the 05:45 idle-window 143.508 ms / 913,344 sigs/s (fresh is 4.05x
  faster end-to-end; kernel hash rate 1.978-2.070 vs 0.260
  Gcompressions/s). The 05:45 first-run GPU0 figure (356.216 ms /
  368k sigs/s) also does not reproduce.
- GPU1 fresh (2026-12-19T18:01:36Z-18:03:28Z): 32.937 / 33.351 ms,
  3,979,475 / 3,930,109 sigs/s — against the 06:37 confirm
  30.9 ms / 4,242,192 sigs/s and the 05:45 idle-window
  30.689 ms / 4,270,991 sigs/s; both prior reports are within ~8%
  of the fresh runs and the fresh kernel hash rate is 2.305-2.306
  Gcompressions/s, matching both prior reports' 2.306.
- The fresh GPU0/GPU1 end-to-end ratio is 1.06-1.07x (kernel hash
  rate ratio 1.11-1.17x), not the 3-9x asymmetry reported in the
  05:45 report. This supports the 06:37 re-report's card-state
  (clock/thermal) account over a fixed display-card account: the
  same GPU0 that read 143.5 ms in the 05:45 idle re-run reads
  ~35 ms here, with the desktop processes still resident on its
  UUID. Root cause of the depressed 05:45 GPU0 state is **Gap** —
  observed, not diagnosed (see clock/thermal sampling below).

## Fresh environment and method (Measured)

- Rig: alien `octanode` (WSL2), 2x NVIDIA GeForce RTX 3090
  (sm_86): GPU0 `GPU-3974465b-930c-19e9-0e17-e1b28422fde2`,
  GPU1 `GPU-7e8a2785-d615-a3d8-231b-a0e91c68ec80`. 6 visible
  CPUs / 31 GiB RAM. nvcc via `/usr/local/cuda/bin`, cargo/rustc
  via `/root/.cargo/bin` (toolchain versions as in the #535
  record; not re-queried for this packet).
- Tree: `hermes/gpu-wots-confirm-537` @
  `c95d82af0c76d29abc0d9641a608cb55c910d95d` (origin/main, PR
  #531 head). Harness `bench/gpu-wots` unmodified: last commit
  `b01cc8c` (#449); `probe.cu` last commit `ffbdaa3` (#275).
- Builds: `cargo build --release --example gpu_wots` (rc 0);
  `g++ -O3 -std=c++17 -Wall -Wextra -Werror -x c++` CPU probe
  (rc 0); `nvcc -O3 -std=c++17 -arch=sm_86` CUDA probe (rc 0).
- Configuration: `python3 bench/gpu-wots/run.py <cuda probe>
  --gpu --sizes 131072`, default `--reps 3` (probe reports the
  median over timed repetitions only, after one unreported
  warm-up). Two separate invocations per card, GPU0 then GPU1,
  never simultaneously, in free VRAM. Every invocation printed
  "All outputs matched `tesseract::wots::pk_from_sig` byte for
  byte; tampered records were exactly the rejected ones"
  (18,725 rejected of 131,072) and exited rc 0.
- The resident Hermes model stayed GPU-resident and untouched:
  Windows-side `http://127.0.0.1:18434/health` returned
  `{"status":"ok"}` before and after; VRAM used 19,402 / 18,295
  MiB (GPU0 / GPU1) after the runs, unchanged from the
  pre-run 19,405 / 18,295 MiB. (The `HEALTH_FAIL` lines in the
  run scripts are curls to `127.0.0.1` *inside* WSL, which is
  not the Windows host where the model listens — not a model
  event.)
- Clock/thermal: the harness exposes none, so `nvidia-smi`
  (index, uuid, temperature.gpu, clocks.sm, clocks.mem,
  power.draw, utilization.gpu, memory.used, memory.free) was
  sampled externally immediately before and after each
  invocation. Caveat (**Gap**): samples taken between runs
  mostly catch idle P-states (e.g. 210-450 MHz SM, 405-810 MHz
  memory, 45-68 C), not the clocks held during the ~35 ms
  kernel bursts, so they bound the starting state rather than
  prove in-run clocks. One sample did catch GPU0 active:
  immediately before GPU1 run 1, GPU0 read 76.50 C, 1530 MHz
  SM, 9501 MHz memory, 236.45 W, 62% util. Full before/after
  samples are in the per-run logs cited below.

## Fresh results, batch 131,072 (Measured, verbatim run output)

GPU0 run 1 (2026-12-19T17:58:26Z-17:59:23Z), log
`/root/537-gpu0-run1.log`:

```
sigs rejected engine median_ms sigs_per_s
131072 18725 rust-1-thread 6685.076 19607
131072 18725 rust-6-threads 1489.855 87976
131072 18725 cpp-1-thread 8130.308 16121
131072 18725 gpu-end-to-end 35.016 3743193
131072 18725 gpu-kernels 17.303 7575113
131072 18725 gpu-context-init 365.662 -
131072 18725 gpu-kernel-hash-rate 2.070 Gcompressions/s
```

GPU0 run 2 (2026-12-19T17:59:23Z-18:00:18Z), log
`/root/537-gpu0-run2.log`:

```
sigs rejected engine median_ms sigs_per_s
131072 18725 rust-1-thread 6727.608 19483
131072 18725 rust-6-threads 1417.602 92460
131072 18725 cpp-1-thread 8183.262 16017
131072 18725 gpu-end-to-end 35.826 3658550
131072 18725 gpu-kernels 18.107 7238795
131072 18725 gpu-context-init 321.622 -
131072 18725 gpu-kernel-hash-rate 1.978 Gcompressions/s
```

GPU1 run 1 (2026-12-19T18:01:36Z-18:02:32Z), log
`/root/537-gpu1-run1.log`:

```
sigs rejected engine median_ms sigs_per_s
131072 18725 rust-1-thread 6770.340 19360
131072 18725 rust-6-threads 1503.589 87173
131072 18725 cpp-1-thread 8274.662 15840
131072 18725 gpu-end-to-end 32.937 3979475
131072 18725 gpu-kernels 15.542 8433519
131072 18725 gpu-context-init 250.475 -
131072 18725 gpu-kernel-hash-rate 2.305 Gcompressions/s
```

GPU1 run 2 (2026-12-19T18:02:32Z-18:03:28Z), log
`/root/537-gpu1-run2.log`:

```
sigs rejected engine median_ms sigs_per_s
131072 18725 rust-1-thread 6660.873 19678
131072 18725 rust-6-threads 1441.352 90937
131072 18725 cpp-1-thread 8169.706 16044
131072 18725 gpu-end-to-end 33.351 3930109
131072 18725 gpu-kernels 15.535 8437271
131072 18725 gpu-context-init 235.875 -
131072 18725 gpu-kernel-hash-rate 2.306 Gcompressions/s
```

Medians of the two invocations (Measured, arithmetic on the
above): GPU0 35.421 ms / 3,700,871.5 sigs/s (kernels 17.705 ms,
1.978-2.070 Gcompressions/s); GPU1 33.144 ms / 3,954,792
sigs/s (kernels 15.538 ms, 2.305-2.306 Gcompressions/s). CPU
baselines across the four invocations: rust-1-thread
19,360-19,678 sigs/s, rust-6-threads 87,173-92,460 sigs/s —
consistent with the 05:45 report (20,928 / 84,252) and the
06:37 run-1 CPU figures (20,610 / 82,332, **Cited**).

## Side-by-side: prior reports (Cited) vs fresh (Measured)

| Card / figure | 05:45:10Z report | 06:37:53Z re-report | Fresh #537 |
|---|---|---|---|
| GPU0 end-to-end | 143.508 ms / 913,344 sigs/s (idle re-run); first run 356.216 ms / 368k | run 1 201.7 ms / 649,904; confirm 33.4 ms / 3,919,581 | 35.016-35.826 ms / 3,658,550-3,743,193 |
| GPU0 kernels | 0.260 Gcompressions/s | run 1 197.7 ms / 0.181; confirm 17.8 ms / 2.011 | 17.303-18.107 ms / 1.978-2.070 Gcompressions/s |
| GPU1 end-to-end | 30.689 ms / 4,270,991 sigs/s | run 1 33.5 ms / 3,914,335; confirm 30.9 ms / 4,242,192 | 32.937-33.351 ms / 3,930,109-3,979,475 |
| GPU1 kernels | 2.306 Gcompressions/s | run 1 15.0 ms / 2.393; confirm 15.5 ms / 2.306 | 15.535-15.542 ms / 2.305-2.306 Gcompressions/s |
| GPU0/GPU1 asymmetry | 3-9x, attributed to display-card contention | ~6x run-1 to confirm, attributed to clock/thermal state | 1.06-1.07x end-to-end |

Prior-report figures are **Cited** from issue #517 comments
2026-12-19T05:45:10Z and 2026-12-19T06:37:53Z; the 05:45 GPU
figures are also landed verbatim in PR #535
(`bench/results/gpu-wots-cuda.md`), which this packet leaves
unchanged — whether that landed record needs a correction
pass is a follow-on decision for Kyle/Muse, not made here.

## What this does not say

- **Gap:** why GPU0 was depressed in the 05:45 and 06:37 run-1
  passes. The 06:37 card-state samples (GPU0 855-1425 MHz SM
  vs GPU1 1605-1650 MHz; both cards at 1695 MHz / 9501 MHz
  after confirm) are consistent with a transient clock/thermal
  state, and this packet's fresh runs show the asymmetry is
  not a fixed property of the display card. But this packet's
  before/after idle samples do not capture in-kernel clocks,
  so the mechanism is not proven here.
- **Gap:** SHA-256 GPU path — no SHA-256 probe exists; no
  claim is made. Context init (235-366 ms fresh) is reported
  separately and excluded from end-to-end medians, as in the
  prior reports.
- No claim about other batch sizes: this packet re-ran only
  batch 131,072, per its pass marks.
