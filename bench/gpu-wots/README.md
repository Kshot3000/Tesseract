# Batch WOTS+ verification on a GPU

Research only. No consensus, ledger or key path calls this code, and no
measured GPU speedup or security claim exists yet. Synthetic public inputs
only.

## Why this workload

Every hash-KES check, of a block header, a period anchor or a vote, ends in
`wots::pk_from_sig`: 35 independent hash chains of up to 15 BLAKE2b steps
each, then one 650-byte hash of the 35 chain ends. That is about 273 BLAKE2b
compressions per signature in expectation (about 268 hash calls; the final
hash is 6 blocks). On Alien's core a single WOTS+ verify measured
48.3/53.1 µs and the anchored header check 56–60 µs, same machine and runs
(`bench/results/wots-verify.md`), so it is the bulk of that check. It is all public data:
the signature, the digest, the public seed and the address. A node syncing a
chain, or a relay checking a burst of votes, has thousands of them at once,
and the 35 chains of each are independent: one GPU thread per chain.

This is the public half of the work only. Building a period's bottom tree
(129,600 real WOTS+ key pairs in a 2^17-leaf padded tree, about 15 s per
36-hour period) is larger but derives
from secrets, and stays off the GPU until device-memory erasure and
isolation have been reviewed, and never on a GPU shared with other work.

## What runs

- `examples/gpu_wots.rs` (Rust, the oracle): writes N synthetic records
  signed with public test keys, and what Tesseract's own
  `wots::pk_from_sig::<Blake2b>` returns for each. Every 7th record is
  tampered with one flipped bit; records 5, 6 and 7 mod 97 are edge cases
  (an all-zero digest, an all-ones digest, the largest address words).
  `bench` times the same records on one thread and across cores, reporting
  the actual worker count used.
- `probe.cu`: the same verification in C++ (`cpu`) and CUDA (`gpu`),
  sharing every hash function. GPU mode times context creation apart, runs
  one unreported warm-up repetition (which pays the kernel module load; its
  output is still checked), then reports the median end-to-end batch time
  (allocation, both copies, both kernels, free) and the median kernel time
  over the timed repetitions only, and fails if two repetitions disagree.
- `run.py`: generates each batch, runs every engine, and refuses to print
  any time unless every output equals the Rust oracle byte for byte and the
  rejected records are exactly the tampered ones.
- `capture.py` (issue #562): runs `probe gpu-capture` — the same per-rep
  work as `gpu` — with an in-process NVML poller thread, byte-checks the
  output, and prints during-kernel medians (samples inside a rep's kernel
  bracket) alongside a no-poller control at the same rep count.

## Run

From the repository root, Linux or WSL2:

    cargo build --release --example gpu_wots
    g++ -O3 -std=c++17 -Wall -Wextra -Werror -x c++ bench/gpu-wots/probe.cu -o /tmp/tess-wots-cpu
    python3 bench/gpu-wots/run.py /tmp/tess-wots-cpu
    nvcc -O3 -std=c++17 -arch=sm_86 bench/gpu-wots/probe.cu -o /tmp/tess-wots-cuda
    CUDA_VISIBLE_DEVICES=0 python3 bench/gpu-wots/run.py /tmp/tess-wots-cuda --gpu
    CUDA_VISIBLE_DEVICES=1 python3 bench/gpu-wots/run.py /tmp/tess-wots-cuda --gpu

Default batches are 1, 64, 1,024, 16,384 and 131,072 signatures. The largest
uses about 80.7 MB in, 73.4 MB of chain ends and 2.1 MB out on the device. Run the GPUs one
after the other, in free memory, under the rules of
[`docs/alien-gpu-plan.md`](../../docs/alien-gpu-plan.md).

## Reading the table

| Engine | What it is |
|---|---|
| `rust-1-thread` | Tesseract's own verifier, one core: the number to beat per core |
| `rust-N-threads` | The same across cores (N = actual workers; below the core count for small batches or under `taskset`) |
| `cpp-1-thread` | The probe's host path; a correctness reference, not a baseline |
| `gpu-end-to-end` | Allocate, copy in, kernels, copy out, free, per batch, warm context |
| `gpu-kernels` | The two kernels alone, by CUDA events |
| `gpu-context-init` | Paid once per process; reported apart, not hidden |
| `gpu-kernel-hash-rate` | BLAKE2b compressions per second inside the kernels |

The comparison that decides anything is `gpu-end-to-end` against
`rust-N-threads` at the same batch size, and the batch size where they
cross. A kernel-only number is not a speedup a node would see.

## Local evidence (no GPU here)

Author-reported on a 4-vCPU cloud container, with no raw result file in the
repository (so not **Measured** in the paper's sense, and not comparable
with Alien numbers): all outputs matched the Rust oracle at 1, 64, 1,024 and
16,384 signatures, the rejected records were exactly the tampered ones, Rust
verified about 17,000 signatures/s on one thread and about 64,000/s on four,
and the C++ host path was about 15% slower than Rust per core. The CPU-path
parity itself is re-run in CI (`gpu-wots-cpu`). Both CUDA probes compile for
sm_86 under nvcc 13.5 with every warning
an error, in CI (`cuda-compile`). GPU execution has been run on Alien
(2x RTX 3090); the first hardware record is
`bench/results/gpu-wots-cuda.md` (issue #530, source report #517).
