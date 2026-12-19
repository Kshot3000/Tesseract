# GPU WOTS+ verify record: first hardware run of `bench/gpu-wots` (issue #530, source: issue #517)

Record of the first-ever GPU run of `bench/gpu-wots`, originally reported
as a comment on issue #517 (Hermes seat, 2026-12-19T05:45:10Z) and landed
here as a citable repo record by packet #530. Every number below is
**Measured** on alien and transcribed verbatim from that report; nothing
was re-run for this record. This file covers the WOTS+ chain-hashing
verify kernel only — it makes no end-to-end certificate-verify claim.
Research/test only: no fees, no real funds, no mainnet.

## Recorded environment

- Rig: alien `octanode` (WSL2), 2× NVIDIA GeForce RTX 3090 (sm_86),
  driver 621.47 (KMD; CUDA UMD 13.5), nvcc CUDA 13.0, g++ 13.3.0,
  rustc/cargo 1.100.1, Python 3.12.3, 6 visible CPUs.
- Repo tree the probes ran on: `d258a97` (origin/main at run time).
- The resident Hermes model stayed fully GPU-resident throughout
  (~21.3–21.7 GiB used per card; no unload, no CPU offload). Probes ran
  in free VRAM only (probe buffers ≤ 160 MiB), sequentially, one card
  at a time.

## Method

`bench/gpu-wots` = batch BLAKE2b WOTS+ verify, ~273 compressions per
signature in expectation. Every GPU output was checked byte-for-byte
against the Rust oracle (`tesseract::wots::pk_from_sig`) before any time
was printed, and tampered records were exactly the rejected ones — the
probes refuse timing otherwise. All outputs matched. Context init is
reported separately by the probe (174–494 ms per fresh process) and is
not hidden in the end-to-end medians. `bench/gpu-wots` had never been
run on real hardware before this session; its README said "GPU
execution unverified".

## CPU baselines (same sessions, oracle-checked)

```
sigs rejected engine median_ms sigs_per_s
64     9    rust-1-thread   3.067   20865
64     9    rust-6-threads  1.376   46505
1024   146  rust-1-thread  49.797   20563
1024   146  rust-6-threads 14.226   71981
16384  2341 rust-1-thread 795.902   20585
16384  2341 rust-6-threads 199.200  82249
131072 18725 rust-1-thread 6263.042 20928
131072 18725 rust-6-threads 1555.710 84252
```

Single-thread ≈ 20.5–20.9k sigs/s (≈ 48 µs/verify), consistent with
`bench/results/wots-verify.md` (48.3/53.1 µs). 6 threads: 46.5k →
84.3k sigs/s in this table; 89.8k sigs/s (1,460.188 ms) at batch
131,072 in the crossover comparison run below.

## GPU results, idle window (re-run; both cards, oracle-verified)

```
GPU1 (compute-only card)          e2e ms    sigs/s    kernel Gcomp/s
1       1.434        697       0.004
64      0.640      99923       0.215
1024    0.748    1369528       1.381
16384   5.075    3228626       2.244
131072  30.689   4270991       2.306

GPU0 (display card)               e2e ms    sigs/s    kernel Gcomp/s
1       0.708       1412       0.002
64      0.751      85212       0.110
1024    1.581     647555       0.557
16384  20.139     813531       0.245
131072 143.508    913344       0.260
```

GPU1 reaches **4,270,991 sigs/s** at batch 131,072 (30.689 ms e2e,
kernel 2.306 Gcomp/s); GPU0 reaches 913,344 sigs/s at the same batch.

## First run (model-serving window)

Preflight showed 47–50% util on both cards. GPU1 similar to the re-run
(131,072: 37.041 ms e2e, 3.54M sigs/s, 1.638 Gcomp/s); GPU0 markedly
slower (131,072: 356.216 ms e2e, 368k sigs/s, 0.096 Gcomp/s).
GPU0's slowness reproduced in the idle re-run (0.260 vs 2.306 Gcomp/s),
so it is not a one-off.

## The GPU0/GPU1 asymmetry finding

GPU0 is the **display card** — the Windows-side process list shows
explorer/DWM composition, NVIDIA overlay, the Hermes desktop app, and
part of llama-server on GPU0's UUID, while GPU1's UUID carries only the
model. The compute-bound WOTS+ kernel is time-sliced with desktop
composition on GPU0 (3–9× slower in both runs); the transfer-bound
merkle probe is symmetric across cards. Fleet-design note for any
prover tier: prefer compute-only cards.

## Crossover (GPU vs 6-thread CPU, idle window)

GPU wins from batch 64 up; CPU wins at batch 1 (launch overhead).
GPU1 wins from batch 64 up (0.640 vs 1.415 ms) and is **47.6× the
6-thread CPU at 131,072** (30.689 vs 1,460.188 ms; 4.27M vs 89.8k
sigs/s); GPU0 also wins from batch 64 up (0.751 vs 1.617 ms; 11× the
6-thread CPU at 131,072) but loses at batch 1, where GPU
context/launch overhead dominates and the CPU wins everywhere.

## Limits and Gaps

- **SHA-256: Gap.** The repo has no GPU SHA-256 bench path (the crate
  hashes with BLAKE2b throughout). Only BLAKE2b was measured.
- Single-shot medians (3 timed reps) on a shared host with a resident
  model on both cards; GPU0 numbers are contention-depressed and
  reproducible-but-environmental. No exclusive-access window was
  available (model stays resident per directive).
- Kernel rates vary with batch and card (0.002–2.31 Gcomp/s observed);
  the peak (2.31) is at batch 16k–131k on the compute-only card. The
  rate *drop* at large batches on GPU0 (0.56 → 0.26) was not
  root-caused beyond the display-card contention evidence above.
- Scope: this record is the WOTS+ chain-hashing verify kernel only.
  No end-to-end certificate-verify claim is made here.

Source report: issue #517, Hermes seat report comment
2026-12-19T05:45:10Z (Part 2.1). Raw logs (alien): `/root/517-wots-cpu.log`,
`/root/517-wots-gpu0.log`, `/root/517-wots-gpu1.log`,
`/root/517-wots-gpu0-rerun.log`, `/root/517-wots-gpu1-rerun.log`.
