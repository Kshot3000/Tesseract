# Batch WOTS+ verification on a GPU

Research only. No consensus, ledger or key path calls this code, and no
measured GPU speedup or security claim exists yet. Synthetic public inputs
only.

## Why this workload

Every hash-KES check, of a block header, a period anchor or a vote, ends in
`wots::pk_from_sig`: 35 independent hash chains of up to 15 BLAKE2b steps
each, then one 650-byte hash of the 35 chain ends. That is about 270 BLAKE2b
compressions per signature, about 55 µs on one CPU core, and the bulk of a
header check (56–60 µs with a cached period anchor). It is all public data:
the signature, the digest, the public seed and the address. A node syncing a
chain, or a relay checking a burst of votes, has thousands of them at once,
and the 35 chains of each are independent: one GPU thread per chain.

This is the public half of the work only. Building a period's bottom tree
(2^17 WOTS+ key pairs, about 15 s per 36-hour period) is larger but derives
from secrets, and stays off the GPU until device-memory erasure and
isolation have been reviewed, and never on a GPU shared with other work.

## What runs

- `examples/gpu_wots.rs` (Rust, the oracle): writes N synthetic records
  signed with public test keys, and what Tesseract's own
  `wots::pk_from_sig::<Blake2b>` returns for each. Every 7th record is
  tampered with one flipped bit; every 97th from the 5th is an edge case (an
  all-zero digest, an all-ones digest, the largest address words). `bench`
  times the same records on one thread and on every core.
- `probe.cu`: the same verification in C++ (`cpu`) and CUDA (`gpu`),
  sharing every hash function. GPU mode times context creation apart, then
  reports the median end-to-end batch time (allocation, both copies, both
  kernels, free) and the median kernel time, and fails if two repetitions
  disagree.
- `run.py`: generates each batch, runs every engine, and refuses to print
  any time unless every output equals the Rust oracle byte for byte and the
  rejected records are exactly the tampered ones.

## Run

From the repository root, Linux or WSL2:

    cargo build --release --example gpu_wots
    g++ -O3 -std=c++17 -Wall -Wextra -Werror -x c++ bench/gpu-wots/probe.cu -o /tmp/tess-wots-cpu
    python3 bench/gpu-wots/run.py /tmp/tess-wots-cpu
    nvcc -O3 -std=c++17 -arch=sm_86 bench/gpu-wots/probe.cu -o /tmp/tess-wots-cuda
    CUDA_VISIBLE_DEVICES=0 python3 bench/gpu-wots/run.py /tmp/tess-wots-cuda --gpu
    CUDA_VISIBLE_DEVICES=1 python3 bench/gpu-wots/run.py /tmp/tess-wots-cuda --gpu

Default batches are 1, 64, 1,024, 16,384 and 131,072 signatures. The largest
uses about 81 MB in and 75 MB of chain ends on the device. Run the GPUs one
after the other, in free memory, under the rules of
[`docs/alien-gpu-plan.md`](../../docs/alien-gpu-plan.md).

## Reading the table

| Engine | What it is |
|---|---|
| `rust-1-thread` | Tesseract's own verifier, one core: the number to beat per core |
| `rust-N-threads` | The same on every core: what a node can do today without a GPU |
| `cpp-1-thread` | The probe's host path; a correctness reference, not a baseline |
| `gpu-end-to-end` | Allocate, copy in, kernels, copy out, free, per batch, warm context |
| `gpu-kernels` | The two kernels alone, by CUDA events |
| `gpu-context-init` | Paid once per process; reported apart, not hidden |
| `gpu-kernel-hash-rate` | BLAKE2b compressions per second inside the kernels |

The comparison that decides anything is `gpu-end-to-end` against
`rust-N-threads` at the same batch size, and the batch size where they
cross. A kernel-only number is not a speedup a node would see.

## Local evidence (no GPU here)

On a 4-vCPU cloud container: all outputs matched the Rust oracle at 1, 64,
1,024 and 16,384 signatures, and the rejected records were exactly the
tampered ones. Rust verified about 17,000 signatures/s on one thread and
about 64,000/s on four. The C++ host path was about 15% slower than Rust per
core. Both CUDA probes compile for sm_86 under nvcc 13.5 with every warning
an error, in CI (`cuda-compile`). GPU execution is unverified.
