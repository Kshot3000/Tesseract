# GPU Merkle-parent probe on Alien: CUDA parity and end-to-end medians (issue #270)

Research record for issue #270. Runs the merged `bench/gpu-merkle` probe (PR #269)
under nvcc on Alien and reports parity plus end-to-end medians per GPU.
Research-only probe: synthetic public inputs, no keys, no consensus integration,
no security claim.

## Recorded commit and environment

- Repo commit: `91ef96c90144d0841b5f3efa7bfa01a88a25f850` (origin/main at claim time;
  the Alien clone was reset to this exact commit before building).
- Date of runs: 2026-12-11 (CST), Hermes seat.
- Alien: Windows 11 host with Ubuntu 24.04 in WSL2 (distro `octanode`),
  kernel `6.18.58.1-microsoft-standard-WSL2`.
- CPU: Intel Core i9-11900KF (8 cores / 16 threads). WSL reports 6 visible CPUs.
- Compilers: `g++ (Ubuntu 13.3.0-6ubuntu2~24.04.1) 13.3.0`, Python 3.12.3.
- nvcc: `Cuda compilation tools, release 13.0, V13.0.88`
  (`Build cuda_13.0.r13.0/compiler.36424714_0`). nvcc 13.0 accepted
  `-O3 -std=c++17 -arch=sm_86` with no errors or warnings.
- Driver: 621.47.
- GPUs: 2x NVIDIA GeForce RTX 3090 (sm_86), both visible inside WSL.
- Resident-server layout during measurement: the Hermes Qwen4-35B-A3B worker
  (`--ctx-size 65536 --n-gpu-layers 99`, no CPU offload) stayed fully GPU-resident
  across both cards for the whole session. Free VRAM at measurement time:
  GPU0 9081 MiB free, GPU1 9836 MiB free (of 24576 MiB each). Probe buffers
  (32 MiB in, 16 MiB out at the largest size run, 524288 pairs; 64 MiB in /
  32 MiB out is the probe's cap, not this run) ran sequentially in free VRAM;
  the model was never unloaded. Post-run free VRAM: GPU0 9132 MiB, GPU1 9836 MiB.

## Commands run (from the repository root, exactly as specified in #270)

```
g++ -O3 -std=c++17 -Wall -Wextra -Werror -x c++ bench/gpu-merkle/probe.cu -o /tmp/tess-parent-cpu
python3 bench/gpu-merkle/run.py /tmp/tess-parent-cpu
nvcc -O3 -std=c++17 -arch=sm_86 bench/gpu-merkle/probe.cu -o /tmp/tess-parent-cuda
CUDA_VISIBLE_DEVICES=0 python3 bench/gpu-merkle/run.py /tmp/tess-parent-cuda --gpu
CUDA_VISIBLE_DEVICES=1 python3 bench/gpu-merkle/run.py /tmp/tess-parent-cuda --gpu
```

Defaults used: sizes `[1, 1024, 65536, 524288]` pairs, 3 reps per size
(`run.py` defaults; no overrides passed).

## Parity

Every output matched the hashlib BLAKE2b-256 oracle before any timing table was
printed, on all three runs (CPU, GPU0, GPU1). The gate line printed by `run.py`
each time:

```
All outputs matched hashlib BLAKE2b-256; public synthetic inputs only.
```

No mismatch, no refusal. CUDA compilation and execution on Alien are verified.

## Raw output, as emitted

CPU-only run (before the GPU builds):

```
pairs mode median_ms parents/s
1 cpu 0.000 2500000
1024 cpu 0.204 5009148
65536 cpu 13.542 4839427
524288 cpu 111.700 4693715
```

GPU0 run (`CUDA_VISIBLE_DEVICES=0`), interleaved cpu/gpu rows:

```
pairs mode median_ms parents/s
1 cpu 0.001 1745201
1 gpu 160.566 6
1024 cpu 0.199 5155262
1024 gpu 151.371 6765
65536 cpu 13.088 5007411
65536 gpu 148.903 440125
524288 cpu 103.088 5085830
524288 gpu 164.788 3181591
```

GPU1 run (`CUDA_VISIBLE_DEVICES=1`), interleaved cpu/gpu rows:

```
pairs mode median_ms parents/s
1 cpu 0.001 1226994
1 gpu 159.874 6
1024 cpu 0.252 4069839
1024 gpu 141.433 7240
65536 cpu 13.690 4787109
65536 gpu 166.908 392647
524288 cpu 111.310 4710161
524288 gpu 164.397 3189158
```

## Medians as printed (ms, median of 3 reps)

| pairs | CPU (cpu-only run) | GPU0 | GPU1 |
|---|---|---|---|
| 1 | 0.000 | 160.566 | 159.874 |
| 1024 | 0.204 | 151.371 | 141.433 |
| 65536 | 13.542 | 148.903 | 166.908 |
| 524288 | 111.700 | 164.788 | 164.397 |

## Reading of these numbers

- The GPU median sits at 141.433-166.908 ms for every batch size, including
  a single pair. Timer scope, from `probe.cu`: the clock starts after the
  input file is read and covers the CPU loop, or `cudaMalloc`, both
  transfers, the kernel, synchronization and buffer destruction; CUDA
  context initialization may be included (the first CUDA call is inside the
  timed region), but the code does not prove how much of the floor it is.
  Process startup, file I/O and the Python oracle are excluded, so
  "end-to-end" here means that timer scope, not spawn-to-exit. `run.py`
  spawns a fresh probe process per repetition, so every repetition pays
  that per-process overhead again. These are not kernel-only throughput,
  not full-tree speed, and not a deployment decision.
- The 1-pair CPU `0.000` ms is three-decimal rounding, not zero: `run.py`
  refuses a non-positive elapsed time, and the printed 2,500,000 parents/s
  implies roughly 0.0004 ms.
- At the largest size (524288 pairs: 32 MiB in, 16 MiB out) the GPU end-to-end
  median (164.788 ms on GPU0, 164.397 ms on GPU1) is slower than the
  single-threaded standalone C++ CPU baseline (103.088-111.700 ms across the
  three runs). The CPU baseline is single-threaded standalone C++, not the Rust
  baseline.
- Both GPUs behaved consistently with each other and with the CPU baseline on
  the interleaved rows (CPU medians across the three invocations: 111.700,
  103.088, 111.310 ms at 524288 pairs).
- Parity is the verified result: the CUDA path reproduces the hashlib oracle on
  Alien under nvcc 13.0 for sm_86, on both cards.
