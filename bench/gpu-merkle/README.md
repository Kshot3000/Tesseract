# Tesseract × UMBRA: public Merkle hash batching experiment

Research only. No consensus or key-generation path imports this code. No
production security or GPU speedup claim.

## Why this workload

Tesseract's iVRF uses a 432,000-slot epoch; the padded 524,288-leaf binary tree
has 524,287 internal parents. Each parent is a domain-framed BLAKE2b-256
compression of two 32-byte nodes (one 105-byte final block). The bottom hash-KES
tree has independent WOTS+ chains, but those derive from period secrets. Do
not send those secrets to a device before a dedicated memory-lifecycle review.
The anchored vote and header verification workloads may later offer public
WOTS+ chain work; this probe does not implement them.

UMBRA's fused NTT is not a BLAKE2b kernel. The transferable idea is its
bit-for-bit CPU/GPU correctness gate, batch sizing and device-throughput
measurement (see UMBRA's crates/umbra-cuda/examples/ntt_batch_bench.rs).

## Run on Hermes' WSL2 RTX 3090 system

From the repository root, Linux/WSL2:

    g++ -O3 -std=c++17 -Wall -Wextra -Werror -x c++ bench/gpu-merkle/probe.cu -o /tmp/tess-parent-cpu
    python3 bench/gpu-merkle/run.py /tmp/tess-parent-cpu
    nvcc -O3 -std=c++17 -arch=sm_86 bench/gpu-merkle/probe.cu -o /tmp/tess-parent-cuda
    CUDA_VISIBLE_DEVICES=0 python3 bench/gpu-merkle/run.py /tmp/tess-parent-cuda --gpu
    CUDA_VISIBLE_DEVICES=1 python3 bench/gpu-merkle/run.py /tmp/tess-parent-cuda --gpu

Run sequentially. Hermes' model stays fully GPU-resident — never unload it
or re-add a CPU expert-offload override to make room; the probe's buffers
(at most 64 MiB in, 32 MiB out) run in the free VRAM, and the report must
state the resident-server layout the numbers were measured under. Use
nvidia-smi to identify devices and check available memory. No downloads or
model changes are needed beyond the installed compiler.
Both GPU invocations require CUDA, and fail if no device is available. Each
output is checked against Python hashlib independently before any benchmark
table is printed. Inputs are reproducible synthetic public bytes, never
wallet, iVRF or KES secrets. Each batch is capped at 1,048,576 pairs.
Report exact commit, CUDA and driver versions, hardware, CPU configuration,
batch sizes, and median times from a real run.

Timing is warm-independent per process: CPU loop or GPU allocation, host-to-
device transfer, kernel, synchronization, device-to-host transfer and buffer
destruction; excludes input/output file operations, Python oracle and process
startup. CUDA context initialization may be included in GPU measurements.
Do not interpret this as kernel-only throughput or full-tree speed. Each
repetition starts a new process. The CPU baseline is a single-threaded
standalone C++ implementation, not the optimized Rust consensus baseline.
A separate warm-context benchmark and real Rust baseline are needed before
any deployment decision.

## First-stage local evidence

Compiled the host version with g++ warnings-as-errors and compared 590,849
pairs per repetition (1, 1024, 65536, 524288), including zero, all-ones, swapped
order and deterministic random inputs. All three repetitions matched hashlib.
A request for GPU mode against the CPU-only binary failed, with no timing table.
No CUDA compiler or NVIDIA device was available for that first stage. The
real-hardware run has since been done: [`../results/gpu-merkle-cuda.md`](../results/gpu-merkle-cuda.md)
(2026-12-11, issue #270) records nvcc 13.0 / sm_86 parity against the
hashlib oracle on both RTX 3090s at every size, with the GPU slower than
the single-threaded standalone C++ CPU baseline at the largest size
(524288 pairs) under the fresh-process-per-repetition timer scope stated
there. No measured GPU speedup, full-tree result or security claim is made.

CI (`gpu-merkle-cpu` job) compiles the host path with warnings-as-errors and
runs `test_probe.py`: two digest vectors pinned against the Rust `node()` in
`src/merkle.rs` (so a framing or domain-tag change on either side fails),
the hashlib oracle gate on small batches, wrong-output timing refusal, and
the GPU-mode/malformed-input/bad-flag refusals. That job is CPU-path
regression coverage only; CI's `cuda-compile` job compiles `probe.cu`
under nvcc but runs nothing (CI has no GPU), so the only GPU-execution
evidence is the Alien record linked above.

## Next steps, conditional on evidence

CUDA parity on both GPUs is done (issue #270, evidence above). Next:

1. Compare optimized Rust CPU, multi-core CPU, and GPU end-to-end on actual
   public Merkle levels with odd-width padding and independent root checks.
2. Measure small-batch crossover, warm device buffers, transfers and memory;
   use CPU for small batches if faster. Do not optimize VRAM occupancy by
   allocating unused memory.
3. Prototype public WOTS+ vote verification only after the batch oracle
   and error/refusal path are tested; CPU remains authoritative.
4. Keep secret key generation out of scope until device erasure, lifecycle,
   isolation, fault handling and review have been addressed.
