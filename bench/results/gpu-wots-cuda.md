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
still 5.1–6.7x the 6-thread CPU (1.750–1.994 ms vs 10.231–11.719 ms).

Gaps: root cause of any residual GPU0/GPU1 asymmetry stays **Gap**
(no in-kernel clock sampling, as in #537); BLAKE2b was not re-run in
this session, so the cross-hash ratio is against #537's fresh figures
on a different tree, not a same-session A/B. The SHA-256 Gap above is
closed; the BLAKE2b figures are untouched.

---

## GPU card-asymmetry root-cause attempt (issue #551)

Measured on alien (WSL2 `octanode`, host i9-11900KF), Hermes seat.
Branch `hermes/gpu-card-asymmetry-551` @ 90284de, stacked on PR #550
(`hermes/gpu-wots-sha256-546`). No code changes: the #546 harness
(`bench/gpu-wots/run.py --gpu --sizes 131072 --reps 3`, BLAKE2b, oracle
byte-for-byte checked by run.py in every run) was re-run with a
background `nvidia-smi -i <physical index>` sampler at 0.5 s intervals
(clocks, temperature, power, utilization) during each invocation.
Raw logs: `/root/551-<experiment>.log`, sampler traces
`/root/551-<experiment>-sampler.log`, master log `/root/551-master.log`
(alien, dedicated clone `/root/tesseract-551`). The resident model
stayed fully GPU-resident (Muse Glimmer 1.5 30B INT4, ctx 262,144,
99 GPU layers; `curl 127.0.0.1:18434/health` returned `{"status":"ok"}`
before and after); runs were sequential, one card at a time, in free
VRAM. Both cards: RTX 3090, driver 621.47, VBIOS 94.02.42.40.3c,
power limit 280 W; GPU0 (display card, bus 00000000:02:00.0, UUID GPU-3974465b-930c-19e9-0e17-e1b28422fde2) carried Windows desktop
processes plus part of llama-server, GPU1 (bus 00000000:03:00.0, UUID
GPU-7e8a2785-d615-a3d8-231b-a0e91c68ec80) carried llama-server only.
PCIe link generation/width: **Gap** — no `pci.link.*` query field is
exposed by this nvidia-smi build.

| Experiment | Card | gpu-end-to-end (ms) | sigs/s | gpu-kernels (ms) | context-init (ms) |
|---|---|---:|---:|---:|---:|
| baseline | GPU0 | 35.922 | 3,648,752 | 18.001 | 295.152 |
| baseline | GPU1 | 32.818 | 3,993,939 | 16.520 | 236.125 |
| swap (GPU1 first) | GPU1 | 32.785 | 3,997,957 | 16.527 | 250.050 |
| swap (GPU0 second) | GPU0 | 35.917 | 3,649,269 | 19.170 | 256.578 |
| persistence 1/3 | GPU0 | 34.718 | 3,775,348 | 17.395 | 227.764 |
| persistence 2/3 | GPU0 | 35.174 | 3,726,359 | 19.165 | 223.995 |
| persistence 3/3 | GPU0 | 36.175 | 3,623,266 | 18.606 | 221.680 |
| persistence 1/3 | GPU1 | 34.131 | 3,840,273 | 15.703 | 232.957 |
| persistence 2/3 | GPU1 | 33.655 | 3,894,534 | 16.523 | 268.308 |
| persistence 3/3 (re-run) | GPU1 | 34.580 | 3,790,433 | 15.485 | 342.878 |

GPU1 was faster than GPU0 in every paired comparison: baseline
end-to-end ratio 1.095x (kernels 1.090x), swap ratio 1.096x (kernels
1.160x); persistence medians GPU0 35.174 ms vs GPU1 34.131 ms
(end-to-end, GPU0 range 34.718–36.175 ms, GPU1 range 33.655–34.580 ms);
across all 10 invocations the medians are GPU0 35.917 ms vs GPU1
33.655 ms end-to-end (1.067x) and GPU0 18.606 ms vs GPU1 16.520 ms
kernels (1.126x). The swap (reversed card order) did not move the
ratio, and three back-to-back invocations per card showed no
monotonic drift — the gap is attached to the physical card, not to
run order, warm-up, or thermal soaking within a 3-minute window.
(The final persistence invocation on GPU1 was killed by the invoking
terminal's timeout and re-run once, rc 0; the re-run value is the one
tabulated.)

Sampler evidence is **not** decisive about mechanism. The 0.5 s
cadence mostly sampled idle/desktop state: GPU0 utilization median
27% (max 68%), GPU1 utilization median 0% in 8 of 10 traces, with
utilization >= 90% caught in only two traces (persistence 1/3 and 2/3
on GPU1: SM clock median 1,500–1,515 MHz, temperature 56.7–65.9 C,
power median 239–247 W). Sampled SM-clock maxima reached ~1,950–1,965
MHz on both cards, and GPU1 sampled power maxima reached 270–275 W
(GPU0 sampled maxima 160–187 W, but GPU0 kernel bursts were largely
missed by the 0.5 s cadence, so the power comparison is not
apples-to-apples). GPU0 idled hotter than GPU1 (sampler medians
59–70 C vs 37–63 C), consistent with its desktop load, but no trace
captured sustained clock or temperature during a GPU0 kernel burst.

**Measured:** the GPU1-faster-than-GPU0 gap at BLAKE2b batch 131,072
reproduces in this window (1.07–1.10x end-to-end, 1.09–1.16x kernels)
and is a card-identity effect, not a run-order or soak effect.
**Gap (unchanged):** root cause. Clock/thermal/power-cap, PCIe link,
and card binning are neither supported nor ruled out — the sampler
did not capture during-kernel state on GPU0, and PCIe link width was
not observable. A decisive experiment needs in-kernel or
higher-frequency clock/power sampling on both cards.

## GPU card-asymmetry during-kernel capture (issue #562)

Follow-up to #551, on the same harness. Baseline re-run on alien
(WSL2 `octanode`, dedicated clone `/root/tesseract-562` @ 760f2c1,
`run.py --gpu --sizes 131072 --reps 3`, BLAKE2b, oracle byte-for-byte
checked in every run; log `/root/562-runs.log`), then during-kernel
capture on the Windows host with the new `probe gpu-capture` mode
(`bench/gpu-wots/probe.cu` + `capture.py`, head e47cc82). Capture runs
on the host because WSL's `libnvidia-ml.so.1` is a stub (handle lookup
returns a NULL handle and zero clocks), while the Windows `nvml.dll`
reports live values. The resident model stayed GPU-resident throughout
(`curl 127.0.0.1:18434/health` returned `{"status":"ok"}` before and
after); runs were sequential, one card at a time, in free VRAM.

Capture method: an in-process NVML poller thread (dynamically loaded,
handle resolved by PCI bus id) timestamped SM clock, memory clock,
power, temperature and utilization at a median interval of ~15.4 ms
(the NVML call cost, not a sleep). Each rep recorded a host bracket
around the two kernel launches plus synchronization; samples inside a
bracket are reported as during-kernel. 60 timed reps per card (warm-up
unreported, same per-rep alloc/copy/kernel structure as `gpu` mode),
plus a no-poller control at the same rep count. Poller vs control
medians were within run-to-run noise (GPU0 e2e 38.773 vs 41.700 ms,
kernels 21.310 vs 23.834; GPU1 e2e 32.395 vs 31.915, kernels 15.297
vs 15.358), so the poller is not credited with the gap. Traces:
`562-capture-win/<0|1>/capture-poller.tsv` (Windows host scratch);
output byte-identical to the Rust oracle in every capture run. Driver
quirk recorded: on this build `nvmlDeviceGetClockInfo` type 1 (MEM)
returns the SM clock, so `mem_mhz` was read from type 2, verified
against `nvidia-smi --query-gpu=clocks.mem`.

| Run | Card | gpu-end-to-end (ms) | sigs/s | gpu-kernels (ms) | context-init (ms) |
|---|---|---:|---:|---:|---:|
| alien baseline (order 1) | GPU0 | 35.048 | 3,739,803 | 19.230 | 390.871 |
| alien baseline (order 1) | GPU1 | 31.807 | 4,120,845 | 15.729 | 242.495 |
| alien baseline (swap) | GPU1 | 33.921 | 3,864,030 | 16.541 | 200.750 |
| alien baseline (swap) | GPU0 | 35.315 | 3,711,501 | 18.949 | 220.028 |
| Windows baseline (order 1) | GPU0 | 36.762 | 3,565,401 | 18.794 | 187.665 |
| Windows baseline (order 1) | GPU1 | 33.560 | 3,905,602 | 16.524 | 178.181 |
| Windows baseline (swap) | GPU1 | 34.041 | 3,850,393 | 16.544 | 234.065 |
| Windows baseline (swap) | GPU0 | 35.501 | 3,692,086 | 18.974 | 160.867 |

Alien medians: GPU0 35.182 ms vs GPU1 32.864 ms end-to-end (1.071x),
kernels 19.090 vs 16.135 ms (1.183x). Windows medians: 36.132 vs
33.801 ms (1.069x), kernels 18.884 vs 16.534 ms (1.142x). The gap
reproduces on both hosts and in both orders.

During-kernel medians (poller runs, samples inside kernel brackets):

| Card | n (in-kernel) | SM clock | mem clock | power | temp | util |
|---|---:|---:|---:|---:|---:|---:|
| GPU0 (display card) | 87 | 1,545 MHz | 9,501 MHz | 202.0 W | 78 C | 86% |
| GPU1 (compute-only) | 66 | 1,778 MHz | 9,501 MHz | 221.2 W | 67 C | 88% |

The during-kernel SM-clock ratio is 1.151x (GPU1/GPU0), the same order
as the kernel-time ratio (1.14-1.18x), while the memory clock is
identical on both cards and GPU0 runs hotter and draws less power
during the kernel. Capture runs themselves: GPU0 poller e2e 38.773 ms /
kernels 21.310 ms; GPU1 poller e2e 32.395 ms / kernels 15.297 ms
(Windows host, 60 reps).

Locked clocks: attempted on both cards with
`nvidia-smi -i <N> --lock-gpu-clocks=1500`; both returned RC 4 with
"The current user does not have permission to change clocks". No
workaround was attempted and no locked run is reported. PCIe link
generation/width: still **Gap** — `nvidia-smi -q -d PCI` fails to parse
its flags in this build and `nvidia-smi --help-query-gpu` lists no
`pci.link.*` fields.

**Measured:** during-kernel SM clocks differ (1,545 vs 1,778 MHz
median) in the same direction and proportion as the kernel-time gap,
with identical memory clocks. **Supported:** a clock-rate difference
during the kernel accompanies the asymmetry. **Still Gap:** whether the
lower GPU0 clock is caused by thermal/power management under its
desktop load, by a fixed card binning difference, or by something
else — the locked-clocks experiment that would decide it was blocked
by driver permissions, and PCIe link width remains unobservable.
Credit: kshot.

Addendum — alien (WSL) capture re-run, same head ec7346a.
Contrary to the stub expectation above, after the PCI-bus-id
handle fix the WSL `libnvidia-ml.so.1` returned live values, so
`capture.py` (60 reps, poller + no-poller control) was re-run on
alien in both card orders; traces `/root/562-capture2/{0,1}/`
and `/root/562-capture3/{0,1}/` (dedicated clone
`/root/tesseract-562`). During-kernel medians (poller runs):

| Pair / order | Card | poller e2e (ms) | poller kernels (ms) | no-poller e2e (ms) | no-poller kernels (ms) | during: SM (MHz) | during: mem (MHz) | during: power (W) | during: temp (C) | during: util (%) | during n |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| capture2, GPU0 first | GPU0 | 92.276 | 70.876 | 106.572 | 90.563 | 795 | 9501 | 195.6 | 78.0 | 98 | 788 |
| capture2, GPU0 first | GPU1 | 53.204 | 23.002 | 43.932 | 22.536 | 1740 | 9501 | 261.4 | 70.0 | 85 | 182 |
| capture3, GPU1 first | GPU1 | 32.835 | 15.453 | 32.265 | 15.489 | 1770 | 9501 | 209.1 | 68.0 | 78 | 158 |
| capture3, GPU1 first | GPU0 | 44.349 | 18.871 | 37.375 | 19.874 | 1725 | 9501 | 205.1 | 75.0 | 72 | 134 |

Poller overhead: capture3 kernels differ by -0.036 ms (GPU1)
and -1.003 ms (GPU0), poller vs no-poller; capture2 poller was
also faster than no-poller on both cards — the poller does not
inflate kernel medians. Capture2 GPU0 ran in a collapsed-clock
state (SM median 795 MHz, range 210-1260 MHz, 78.0 C); capture3
ran with clocks matched (1725 vs 1770 MHz), power matched
(205.1 vs 209.1 W) and memory clocks matched (9501 MHz), yet
GPU0 kernels were still 1.22x slower (18.871 vs 15.453 ms
poller; 19.874 vs 15.489 ms no-poller) and no-poller end-to-end
1.16x slower (37.375 vs 32.265 ms). A later idle probe found
GPU0 with `SW Thermal Slowdown: Active` at 77.9 C and SM clock
285 MHz. Locked clocks were re-attempted at 1800 MHz and again
refused, RC 4, both cards; PCIe `nvidia-smi -q -d PCI` still
exposed no link generation/width. A baseline re-run at
e47cc82 during the degraded-clock window (GPU0 end-to-end
141.164 / 170.673 ms; GPU1 59.098 / 64.395 ms) was discarded
as state-contaminated.

**Measured (addendum):** at matched clocks and power a
residual 1.16-1.22x GPU0-slower gap remains on alien, so the
clock difference that accompanied the Windows-host capture
does not by itself explain the residual; a collapsed-clock
thermal state can produce a much larger transient gap.
**Gap (unchanged):** the residual's root cause (PCIe, binning,
or other unmeasured factors) and any locked-clock result.
Credit: kshot.

## GPU card-asymmetry residual at matched clocks + PCIe link width (issue #569)

Follow-up to #562, on alien (WSL2 `octanode`, dedicated clone
`/root/tesseract-569h` @ 23ebcf0, base `hermes/gpu-asymmetry-capture-562`
@ a06e95d). The probe was rebuilt from this head
(`nvcc -O3 -std=c++17 -arch=sm_86 bench/gpu-wots/probe.cu`, RC 0) and
extended only as the packet specified: NVML PCIe width/generation queries
reported as a `# pci` trace header line, per-rep `# rep` summary lines, and
`capture.py --matched-with` reporting the rep-index-paired subset with
|SM-median difference| <= 50 MHz. Runs: `capture.py`, 60 reps, poller +
no-poller, both card orders, `CUDA_VISIBLE_DEVICES` one card at a time,
oracle byte-check per run (all passed). The resident model stayed
GPU-resident throughout (`curl 127.0.0.1:18434/health` returned
`{"status":"ok"}` before and after). Traces:
`/root/569-runs/{orderA,orderB}/{0,1}/capture-poller.tsv` (first window)
and `/root/569-runs2/{orderC,orderD}/{0,1}/capture-poller.tsv` (second
window, after a 120 s wait; GPU0 still 78.9 C, SW Thermal Slowdown
transiently Not Active). Matched-subset medians were recomputed
independently from the raw traces and match `capture.py` exactly.

PCIe link width/generation — **Measured, Gap closed.** Every source agrees
on both cards: generation current 4, max 4; width current 8, max 16.

| Source | Card | bus id | gen current | gen max | width current | width max |
|---|---|---|---|---:|---:|---:|
| Windows host `nvidia-smi --query-gpu` (`pcie.link.*`) | GPU0 | 00000000:02:00.0 | 4 | 4 | 8 | 16 |
| Windows host `nvidia-smi --query-gpu` (`pcie.link.*`) | GPU1 | 00000000:03:00.0 | 4 | 4 | 8 | 16 |
| WSL `nvidia-smi --query-gpu` (`pcie.link.*`) | GPU0 | 00000000:02:00.0 | 4 | 4 | 8 | 16 |
| WSL `nvidia-smi --query-gpu` (`pcie.link.*`) | GPU1 | 00000000:03:00.0 | 4 | 4 | 8 | 16 |
| NVML probe `# pci` header (all 8 poller runs) | GPU0 | 0000:02:00.0 | 4 | 4 | 8 | 16 |
| NVML probe `# pci` header (all 8 poller runs) | GPU1 | 0000:03:00.0 | 4 | 4 | 8 | 16 |

`nvidia-smi -q -d PCI` still fails on this build ("Failed to parse
--display/-d flags"), and the dotted `pci.link.*` names are invalid —
the working fields are `pcie.link.*`. The two cards report identical
link state, so PCIe width/generation does not explain the asymmetry.

Locked clocks: attempted once per card at 1800 MHz on the Windows host;
both returned RC 4 ("The current user does not have permission to change
clocks"). No privilege escalation, no driver changes. **Gap:** any
locked-clock result.

Matched-clock subset (per-rep during-kernel SM medians, <=50 MHz,
rep-index paired):

| Window / order | matched n | matched reps | GPU0 SM (MHz) | GPU1 SM (MHz) | GPU0 kern (ms) | GPU1 kern (ms) | ratio GPU0/GPU1 |
|---|---|---|---:|---:|---:|---:|---:|
| orderA (GPU0 first) | 1 | [17] | 1740 | 1725 | 18.475 | 15.121 | 1.2218x |
| orderC (GPU0 first) | 3 | [1, 3, 4] | 1695 | 1695 | 17.547 | 16.530 | 1.0616x |
| orderB (GPU1 first) | 0 | [] | - | - | - | - | - |
| orderD (GPU1 first) | 0 | [] | - | - | - | - | - |

All-rep poller kern medians (context only; GPU0 throttled in most
windows): orderA GPU0 111.846 ms vs GPU1 15.229 ms (7.3445x); orderB
GPU0 108.052 ms vs GPU1 23.866 ms (4.5274x); orderC GPU0 22.853 ms
vs GPU1 15.374 ms (1.4864x); orderD GPU0 94.898 ms vs GPU1 37.184 ms
(2.5521x). GPU0 during-kernel SM medians were 705, 675, 480 and
735 MHz respectively, at 78.0 C, with `SW Thermal Slowdown: Active`
observed on GPU0 during this period; GPU1 during-kernel SM medians
were 1830, 1755, 1800 and 1665 MHz at 69-72 C. Memory clock was
9501 MHz on both cards in every poller run. No-poller controls did
not systematically track poller runs (e.g. orderA GPU0 kernels
111.846 poller vs 97.786 no-poller; orderC GPU0 22.853 vs 85.873),
reflecting GPU0's thermal drift between runs rather than a poller
effect; the matched subset uses poller traces only.

**Measured:** PCIe link state is identical on both cards (gen 4,
x8 current / x16 max) and is not the source of the asymmetry.
At matched SM clocks the residual GPU0-slower kernel gap is 1.0616x
(orderC, n=3, both 1695 MHz) and 1.2218x (orderA, n=1) — consistent
with, but smaller-n than, the #562 addendum's 1.16-1.22x. In every
window the all-rep gap is dominated by GPU0's thermal/clock collapse
(78 C, ~480-735 MHz during-kernel), a transient card state, not a
fixed card property.
**Gap:** the residual's root cause at matched clocks (binning, other
unmeasured factors) and any locked-clock result; the matched subsets
here are n=1 and n=3, too small for a stronger claim. Credit: kshot.
