# GPU WOTS+ verify record: first hardware run of `bench/gpu-wots` (issue #530, source: issue #517)

Record of the first-ever GPU run of `bench/gpu-wots`, originally reported
as a comment on issue #517 (Hermes seat, 2026-12-19T05:45:10Z) and landed
here as a citable repo record by packet #530. The original figures below
are **Measured** on alien and transcribed verbatim from that report;
nothing was re-run for this record. This file covers the WOTS+ chain-hashing
verify kernel only — it makes no end-to-end certificate-verify claim.
Research/test only: no fees, no real funds, no mainnet.

Correction (#541, from the #537 confirm verdict, PR #539): the headline
GPU0 figure at batch 131,072 is superseded. The 06:37:53Z re-report
reproduces; the 05:45:10Z GPU0 idle-window figure (143.508 ms /
913,344 sigs/s) does not. The corrected headline is the #537 fresh
**Measured** pair — GPU0 35.016–35.826 ms / 3,658,550–3,743,193 sigs/s
and GPU1 32.937–33.351 ms / 3,930,109–3,979,475 sigs/s, fresh
GPU0/GPU1 ratio 1.06–1.07×, not 3–9× — in the confirm section below.
The original figures are kept visible and marked superseded, not deleted.
Root cause of the depressed 05:45 GPU0 state stays **Gap**; the SHA-256
GPU path stays **Gap**.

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

## GPU results, idle window (re-run; both cards, oracle-verified) — SUPERSEDED for the GPU0 headline by #537

The tables below are the original 2026-12-19T05:45:10Z report, kept
verbatim. The GPU0 batch-131,072 figure in them (143.508 ms /
913,344 sigs/s) is superseded by the #537 confirm verdict in the
next section; the GPU1 figure (30.689 ms / 4,270,991 sigs/s) is
consistent with the fresh #537 runs within ~8%.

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
kernel 2.306 Gcomp/s); GPU0 reaches 913,344 sigs/s at the same batch
— GPU0 figure **superseded** by #537 below.

## Confirm re-run (#537, PR #539) — corrected headline

Fresh runs on alien, 2026-12-19T17:58:26Z–18:03:28Z, batch 131,072,
two invocations per card, `bench/gpu-wots` harness unmodified, all
oracle-checked (18,725 rejected each). Full verbatim run output is in
`bench/results/gpu-wots-confirm.md` (PR #539); this section carries
the verdict into the landed record.

| Card / figure | 05:45:10Z report (Cited, superseded for GPU0) | 06:37:53Z re-report (Cited) | Fresh #537 (Measured) |
|---|---|---|---|
| GPU0 end-to-end | 143.508 ms / 913,344 sigs/s (idle re-run); first run 356.216 ms / 368k | run 1 201.7 ms / 649,904; confirm 33.4 ms / 3,919,581 | 35.016–35.826 ms / 3,658,550–3,743,193 |
| GPU0 kernels | 0.260 Gcomp/s | run 1 197.7 ms / 0.181; confirm 17.8 ms / 2.011 | 17.303–18.107 ms / 1.978–2.070 Gcomp/s |
| GPU1 end-to-end | 30.689 ms / 4,270,991 sigs/s | run 1 33.5 ms / 3,914,335; confirm 30.9 ms / 4,242,192 | 32.937–33.351 ms / 3,930,109–3,979,475 |
| GPU1 kernels | 2.306 Gcomp/s | run 1 15.0 ms / 2.393; confirm 15.5 ms / 2.306 | 15.535–15.542 ms / 2.305–2.306 Gcomp/s |
| GPU0/GPU1 ratio | 3–9× (attributed to display-card contention) | ~6× run 1 to confirm (attributed to clock/thermal state) | **1.06–1.07×** end-to-end (kernel-rate ratio 1.11–1.17×) |

Verdict (**Measured**): the 06:37:53Z re-report reproduces on both
cards; the 05:45:10Z GPU0 idle-window figure does not (fresh GPU0 is
4.05× faster end-to-end than 143.508 ms). The asymmetry is not a
fixed property of the display card — GPU0 read ~35 ms here with the
desktop processes still resident on its UUID. Why GPU0 was depressed
in the 05:45 and 06:37 run-1 passes is **Gap**: before/after idle
`nvidia-smi` samples do not capture in-kernel clocks. Only batch
131,072 was re-run for #537; no other batch size is re-stated here.
SHA-256 GPU path stays **Gap**.

## First run (model-serving window)

Preflight showed 47–50% util on both cards. GPU1 similar to the re-run
(131,072: 37.041 ms e2e, 3.54M sigs/s, 1.638 Gcomp/s); GPU0 markedly
slower (131,072: 356.216 ms e2e, 368k sigs/s, 0.096 Gcomp/s).
GPU0's slowness reproduced in the idle re-run (0.260 vs 2.306 Gcomp/s),
so it is not a one-off — in the 05:45 report. The #537 confirm runs
(above) do not reproduce it: fresh GPU0 is 1.978–2.070 Gcomp/s, close
to GPU1's 2.305–2.306. The 05:45 first-run figure is likewise
superseded as a headline.

## The GPU0/GPU1 asymmetry finding — SUPERSEDED by #537

The following was the 05:45 report's conclusion. It is kept for the
record, but the fresh #537 runs refute the fixed-asymmetry reading:
GPU0/GPU1 is 1.06–1.07× end-to-end at batch 131,072, not 3–9×, with
desktop processes still resident on GPU0's UUID. The mechanism behind
the depressed 05:45 GPU0 state is **Gap** (see confirm section above);
prefer-compute-only-cards remains a caution, not a measured 3–9× rule.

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
The GPU0 11× figure rests on the superseded 05:45 GPU0 e2e time and
is not carried forward as a headline; the #537 fresh GPU0 e2e time
(35.016–35.826 ms) is in the same range as fresh GPU1. The batch-64
and batch-1 statements are from the original single run and were
not re-run by #537.

## Limits and Gaps

- **SHA-256: Gap.** The repo has no GPU SHA-256 bench path (the crate
  hashes with BLAKE2b throughout). Only BLAKE2b was measured.
- Single-shot medians (3 timed reps) on a shared host with a resident
  model on both cards. The original GPU0 numbers were
  contention-depressed; #537's fresh GPU0 numbers (35.016–35.826 ms)
  are not, so the depressed state is transient, not a fixed GPU0
  property. No exclusive-access window was available (model stays
  resident per directive).
- Kernel rates vary with batch and card (0.002–2.31 Gcomp/s observed
  in the original report, peak 2.31 at batch 16k–131k on the
  compute-only card; fresh #537 batch-131,072 rates 1.978–2.070
  on GPU0 and 2.305–2.306 on GPU1). The rate *drop* at large batches
  on GPU0 (0.56 → 0.26) in the 05:45 report was not root-caused and
  does not reproduce in #537 — root cause of the depressed 05:45
  GPU0 state stays **Gap**.
- Scope: this record is the WOTS+ chain-hashing verify kernel only.
  No end-to-end certificate-verify claim is made here.

Source report: issue #517, Hermes seat report comment
2026-12-19T05:45:10Z (Part 2.1). Raw logs (alien): `/root/517-wots-cpu.log`,
`/root/517-wots-gpu0.log`, `/root/517-wots-gpu1.log`,
`/root/517-wots-gpu0-rerun.log`, `/root/517-wots-gpu1-rerun.log`.

Correction source (#541): issue #537, Hermes seat DONE checkpoint
2026-12-19T18:18:57Z; confirm record `bench/results/gpu-wots-confirm.md`
(PR #539, head b893003). Raw logs (alien): `/root/537-gpu0-run1.log`,
`/root/537-gpu0-run2.log`, `/root/537-gpu1-run1.log`,
`/root/537-gpu1-run2.log`.

## SHA-256 path (#546, PR stacked on #543)

Closes the SHA-256 GPU Gap above. The existing bench exercised
BLAKE2b-256 only; `wots::Sha256` (src/wots.rs) uses the same framing,
tags and addresses with SHA-256 in place of BLAKE2b-256. The smallest
change reuses the harness: `examples/gpu_wots.rs` gen/bench take a
trailing `blake2b|sha256` selector (default blake2b), `probe.cu` gains
an HD SHA-256 behind `--sha256` threaded through step/chain_end/wots_pk
and both kernels (BLAKE2b code untouched), and `run.py --hash` counts
SHA-256 work in 64-byte blocks (2 per 116-byte chain step, 11 for the
650-byte public-key hash) instead of BLAKE2b compressions.

Measured on alien, 2026-12-19, tree `9c44296` on
`hermes/gpu-wots-sha256-546` (base `0da0d18`, PR #543), nvcc CUDA 13.0
sm_86 with all warnings as errors, `run.py --gpu --hash sha256
--reps 3`, two invocations per card at batch 131,072 plus one at batch
1,024. All outputs matched the Rust oracle byte for byte; 18,725
rejected at 131,072 (146 at 1,024), exactly the tampered records.
Resident model stayed GPU-resident throughout; runs sequential, one
card at a time, free VRAM only. CPU-path oracle: 8 unittest tests OK
on alien at the same head.

```
131072 18725  GPU0 inv1  rust-1 4894.381 ms / 26780    rust-6 1078.066 / 121581
                               cpp-1 14032.092 / 9341
                               gpu-e2e 195.196 ms / 671488   gpu-kernels 181.956 ms / 720349
                               gpu-context-init 250.350 ms   kernel 0.393 Gblocks/s
131072 18725  GPU0 inv2  rust-1 4936.735 ms / 26550    rust-6 1044.842 / 125447
                               cpp-1 14160.884 / 9256
                               gpu-e2e 195.810 ms / 669382   gpu-kernels 181.415 ms / 722499
                               gpu-context-init 233.776 ms   kernel 0.394 Gblocks/s
1024    146    GPU0      rust-1 38.037 ms / 26921      rust-6 10.231 / 100087
                               cpp-1 107.496 / 9526
                               gpu-e2e 1.994 ms / 513511     gpu-kernels 1.153 ms / 888075
                               gpu-context-init 236.351 ms   kernel 0.486 Gblocks/s
131072 18725  GPU1 inv1  rust-1 4945.669 ms / 26502    rust-6 1063.631 / 123231
                               cpp-1 14017.667 / 9350
                               gpu-e2e 172.506 ms / 759813   gpu-kernels 156.242 ms / 838903
                               gpu-context-init 240.246 ms   kernel 0.458 Gblocks/s
131072 18725  GPU1 inv2  rust-1 4888.198 ms / 26814    rust-6 1051.833 / 124613
                               cpp-1 13999.567 / 9363
                               gpu-e2e 174.363 ms / 751721   gpu-kernels 156.223 ms / 839004
                               gpu-context-init 353.240 ms   kernel 0.458 Gblocks/s
1024    146    GPU1      rust-1 38.079 ms / 26892      rust-6 11.719 / 87381
                               cpp-1 107.991 / 9482
                               gpu-e2e 1.750 ms / 585292     gpu-kernels 1.087 ms / 942285
                               gpu-context-init 233.616 ms   kernel 0.516 Gblocks/s
```

**Measured:** SHA-256 at batch 131,072 — GPU0 195.196–195.810 ms /
669,382–671,488 sigs/s end-to-end (181.415–181.956 ms kernels,
0.393–0.394 Gblocks/s); GPU1 172.506–174.363 ms / 751,721–759,813
sigs/s (156.223–156.242 ms, 0.458 Gblocks/s). Fresh GPU1/GPU0 ratio
1.12–1.13x end-to-end, 1.16x kernels — the same transient-asymmetry
band as #537's BLAKE2b fresh ratio, not a fixed card property.
Against the landed BLAKE2b fresh figures (#537: GPU0 35.016–35.826 ms,
GPU1 32.937–33.351 ms), SHA-256 is 5.4–5.6x slower end-to-end on GPU0
and 5.2–5.3x on GPU1 at the same batch; kernel time is ~10x the
BLAKE2b kernel time on GPU0. BLAKE2b CPU was not re-run in this session, so no same-session
cross-hash CPU ratio is claimed. At batch 1,024 SHA-256 GPU is
still 5.1–5.9x the 6-thread CPU (1.750–1.994 ms vs 10.231–11.719 ms).

Gaps: root cause of any residual GPU0/GPU1 asymmetry stays **Gap**
(no in-kernel clock sampling, as in #537); BLAKE2b was not re-run in
this session, so the cross-hash ratio is against #537's fresh figures
on a different tree, not a same-session A/B. The SHA-256 Gap above is
closed; the BLAKE2b figures are untouched.
