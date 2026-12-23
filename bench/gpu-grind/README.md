# Grinding rate on a GPU

Research only. No consensus, ledger or key path calls this code, and no
measured GPU rate exists yet. Synthetic public inputs only. This is Stage 3c
of [`docs/alien-gpu-plan.md`](../../docs/alien-gpu-plan.md).

## Why this workload

Here the GPU belongs to the attacker. Threat model A3 says grinding the
epoch nonce is a pure computation contest, and that faster search helps the
attacker (`docs/threat-model.md`). This probe measures the contest so the
margin can be stated as a rate on real hardware and not only as an argument.

A pool that holds the last blocks before the nonce cutoff can publish or
withhold each of them, and every choice gives a different candidate nonce
η for the next epoch. To pick between candidates it scores each one: how
many slots of the next epoch would my pool lead under this η? One score is

    for every slot i:  y = h("tesseract/ivrf/leader", [commitment, v_i, η, i])
                       leader iff is_leader_exact(y, stake)

which is 161 framed bytes, 2 BLAKE2b compressions, per slot: 432,000 slots
and 864,000 compressions per candidate at mainnet parameters
(`src/ivrf.rs`, `src/leader.rs`). The work is independent across
(candidate, slot), so the GPU kernel runs one thread for each pair.

## What runs

- `examples/gpu_grind.rs` (Rust, the oracle). `gen` builds a real
  `IvrfKey` from a public seed, checks the leader framing against
  `IvrfKey::eval` at every slot, and writes the leader count of every
  candidate at 10%, 20% and 30% stake (f = 1/20), each output decided by
  Tesseract's own `leader::is_leader_exact`. For the probes it also derives,
  per stake level, the 256-bit boundary `T` with
  `is_leader_exact(y) == (y < T)`, by bisection, and refuses to write a
  fixture unless the boundary compare reproduces the exact check's count
  for every candidate. `bench` times the boundary-compare scoring on one
  thread (one candidate) and across cores (all candidates).
- `probe.cu`: the same scoring in C++ (`cpu`) and CUDA (`gpu`), sharing
  every function. GPU mode times context creation apart, runs one unreported
  warm-up repetition whose output is still checked, then reports the median
  end-to-end time (allocation, copies, kernel, free) and the median kernel
  time, and fails if two repetitions disagree.
- `run.py`: generates each batch, runs every engine, and refuses to print
  any time unless every count equals the Rust oracle's byte for byte.
- `test_probe.py`: the CPU path against the Rust oracle, and against Python
  hashlib on a hand-built fixture whose boundaries are a real output `y` and
  `y + 1`, so the strict compare is tested exactly at the boundary.

## Run

From the repository root, Linux or WSL2:

    cargo build --release --example gpu_grind
    g++ -O3 -std=c++17 -Wall -Wextra -Werror -x c++ bench/gpu-grind/probe.cu -o /tmp/tess-grind-cpu
    python3 bench/gpu-grind/run.py /tmp/tess-grind-cpu
    nvcc -O3 -std=c++17 -arch=sm_86 bench/gpu-grind/probe.cu -o /tmp/tess-grind-cuda
    CUDA_VISIBLE_DEVICES=0 python3 bench/gpu-grind/run.py /tmp/tess-grind-cuda --gpu
    CUDA_VISIBLE_DEVICES=1 python3 bench/gpu-grind/run.py /tmp/tess-grind-cuda --gpu

Default batches are 1, 16 and 256 candidate nonces at 432,000 slots. The
device holds the input (13.8 MB of slot values plus 32 bytes per candidate)
and 12 bytes of counts per candidate, so memory is not the limit; the
largest batch is 110.6 million leader evaluations per kernel launch. Run
the GPUs one after the other, in free memory, under the rules of the plan.
The slot values are synthetic and public by construction (the plan's Rule 3
exception for this stage): no real key is involved.

## Reading the table

| Engine | What it is |
|---|---|
| `rust-1-thread` | Tesseract's hash and the boundary compare, one core, one candidate |
| `rust-N-threads` | The same across cores, all candidates (N = actual workers) |
| `cpp-1-thread` | The probe's host path; a correctness reference, not a baseline |
| `gpu-end-to-end` | Allocate, copy in, kernel, copy out, free, per batch, warm context |
| `gpu-kernel` | The kernel alone, by CUDA events |
| `gpu-context-init` | Paid once per process; reported apart, not hidden |
| `gpu-kernel-hash-rate` | BLAKE2b compressions per second inside the kernel |

The number to report is `candidates_per_s` for `gpu-end-to-end` at the
largest batch, per GPU, next to `rust-N-threads` on the same machine.

## What the rate does and does not say

- **It is a lower bound on the attacker [Measured, once run].** The kernel
  is plain, unvectorised BLAKE2b with one atomic per leader. A tuned
  attacker kernel would be faster, and so would more GPUs. Nothing here is
  an upper bound.
- **Rate is rarely the binding limit.** The attacker can only choose among
  the nonces it can actually produce: about 2^b candidates if it controls
  the last b blocks before the cutoff. On mainnet parameters the candidates
  exist for the 144,000 slots (40 hours) between the cutoff and the next
  epoch. The measured rate times that window says how large a candidate set
  one machine can search in full **[Estimate]**; below that size, compute
  does not constrain grinding at all, and only the count of candidates does.
- **It is classical.** No quantum statement follows from it.
- **It is not a defence.** A sequential anti-grinding function in the
  Phalanx style makes each candidate cost wall-clock time that parallel
  hardware cannot buy back (threat model Q5, A3). This probe gives the
  baseline that such a function has to be sized against: the cost per
  candidate today is 864,000 compressions, which is what the rate measures.

## Local evidence (no GPU here)

Author-reported on a 4-vCPU cloud container, with no raw result file in the
repository (so not **Measured** in the paper's sense, and not comparable
with Alien numbers): all counts matched the Rust oracle at 1, 16 and 256
candidates of 432,000 slots; Rust scored about 7.6 candidates/s on one thread
and about 29 on four (about 50 million compressions/s), and the C++ host
path about 4.6 on one thread. The CPU-path parity is re-run in CI
(`gpu-grind-cpu`), and the CUDA path compiles for sm_86 under nvcc 13.5
with every warning an error (`cuda-compile`). GPU execution is unverified.
