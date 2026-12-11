# GPU testing plan for Alien

Work for the Hermes seat on Alien: dual RTX 3090, i9-11900KF (8 cores,
16 threads), 128 GB, Windows with Ubuntu in WSL2. It uses the GPUs for
speed, for security, for quantum resistance, and against AI-driven attacks.
Each stage produces evidence in `bench/results/` through its own pull
request.

## What GPUs can and cannot do here

The white paper's section 9 sets the frame, and this plan stays inside it.

- **Hardware adds no cryptographic security [Proven, by definition].**
  A signature checked on a GPU is exactly as hard to forge as one checked on
  a phone, and no part of Tesseract's security may come to depend on owning
  a GPU. That would be proof of work.
- **What a GPU can add is speed, measurement and testing.**
  - Speed: batch verification for syncing nodes and relays.
  - Measurement: what an attacker with GPUs can actually do, which turns
    security margins from bit counts into measured rates.
  - Testing: hosting the AI red-teaming the threat model asks for
    (`docs/threat-model.md` §5, A1 to A3), on the model Hermes already
    keeps on these GPUs.
- **What this plan will not produce:** a quantum measurement (no GPU runs
  Grover at a meaningful size), a claim of "AI resistance", or a
  deployment decision from a single benchmark.

## Rules for every stage

1. **Start only when Kyle says Alien is on.** Record the exact commit, the
   driver and nvcc versions, `nvidia-smi`, free VRAM per GPU, and the
   resident-model layout in every report.
2. **Hermes' model stays fully GPU-resident.** Never unload it, never
   re-add a CPU expert-offload override, never run on both GPUs at once,
   and never stress a GPU while a claim is open on it. Use free VRAM only,
   start with small batches, and stop and record a blocker if there is not
   enough room.
3. **No secrets on any GPU.** No keys, seeds, wallet material or
   production data. The GPUs are shared with a model server, so even
   test-key secrets stay on the CPU. Inputs are synthetic and public, and
   the work is testnet only, with no mainnet and no real funds.
4. **Correctness before speed.** Every GPU output is checked byte for byte
   against Tesseract's Rust code (or Python hashlib) before any time is
   printed. A mismatch or a refusal is the result: report it verbatim and
   stop that stage.
5. **Labels as in the paper.** Runs are **Measured**. Anything extrapolated
   from them, such as attack time at full size, is an **Estimate** and says
   so. Machine timings are not invariants.
6. **One stage per pull request.** Evidence files go in `bench/results/`.
   No consensus, ledger or key code changes inside a measurement PR. New
   probe code gets its own PR and CI before it runs on Alien.

## Stage 0: preflight (10 minutes)

    git fetch origin && git checkout --detach origin/main && git rev-parse HEAD
    nvidia-smi
    nvcc --version
    nproc && free -g

- Record the output above.
- Confirm which CPU cores the model server uses, and leave them alone in
  every CPU run (`taskset` or a thread count below 16).

## Stage 1: parity, both probes, both GPUs (30 minutes)

Correctness gates. Nothing in later stages runs until both pass on both
GPUs.

1. **Merkle parents, issue #270** (`bench/gpu-merkle/README.md`). Follow the
   issue's commands as written.
2. **WOTS+ verification** (`bench/gpu-wots/README.md`):

       cargo build --release --example gpu_wots
       g++ -O3 -std=c++17 -Wall -Wextra -Werror -x c++ bench/gpu-wots/probe.cu -o /tmp/tess-wots-cpu
       python3 bench/gpu-wots/run.py /tmp/tess-wots-cpu --sizes 1 64 1024
       nvcc -O3 -std=c++17 -arch=sm_86 bench/gpu-wots/probe.cu -o /tmp/tess-wots-cuda
       CUDA_VISIBLE_DEVICES=0 python3 bench/gpu-wots/run.py /tmp/tess-wots-cuda --gpu --sizes 1 64 1024
       CUDA_VISIBLE_DEVICES=1 python3 bench/gpu-wots/run.py /tmp/tess-wots-cuda --gpu --sizes 1 64 1024

Pass mark: every run prints "All outputs matched". Both probes already
compile under nvcc 13.5 in CI (`cuda-compile`), but neither has run on a
GPU. If the local nvcc is older and refuses `-std=c++17` or `sm_86`, report
it verbatim.

## Stage 2: speed (1 hour). Can a GPU help a syncing node?

1. Run `bench/gpu-wots/run.py --gpu` with the default sizes (up to 131,072
   signatures, about 160 MB on the device), on GPU 0 and then GPU 1.
2. Run the Rust baseline with the thread count from Stage 0, so the
   comparison is Alien's real CPU, not the cloud VM's.
3. Report:
   - the full table;
   - the batch size where `gpu-end-to-end` first beats `rust-N-threads`
     (the crossover), or "never" if it never does;
   - the kernel hash rate in BLAKE2b compressions per second;
   - for the Merkle probe, Rust's `MerkleTree::new` time next to it (88 ms
     single-threaded for 524,288 leaves on the cloud VM).

What decides the question: end-to-end time against all CPU cores at the
same batch size. A kernel-only number is not a speedup a node would see.

What happens next depends on the result:
- **GPU wins above some batch:** the next probe batches whole header checks
  (WOTS+, then the 17-level Merkle path, then the period anchor), designed
  in a PR first.
- **GPU never wins end to end:** record that as the finding. It is a real
  result, and it says CPU verification is enough.

## Stage 3: the attacker's GPU (security and quantum resistance)

A GPU is an attacker's tool before it is a defender's. Measuring what it
does turns "128-bit security" into a number of years on real hardware, and
tests the design choices that keep it there.

### 3a. Hash-rate calibration (no new code; 30 minutes)

Inputs are Stage 2's measured kernel hash rate R per GPU (Measured).
Produce an **Estimate** table of generic-attack time for two GPUs:

| Target | Generic work | Time on 2 x RTX 3090 |
|---|---|---|
| WOTS+ chain value, n = 16 bytes, second preimage with tweaks | 2^128 | 2^128 / 2R |
| Merkle root and nonce collision, 256-bit hash | 2^128 | same |
| iVRF value preimage, 256-bit | 2^256 | 2^256 / 2R |

State the quantum side as the paper's cited analysis
(`docs/threat-model.md` Q8: Grover gives a square-root speedup and
parallelises poorly). It is not measured. The point of the table is to
replace an abstract bit count with a measured rate, not to claim quantum
numbers.

### 3b. Multi-target attacks and tweaks (new probe; about 2 hours)

The security of WOTS+ with 16-byte chain values rests on tweakable hashing.
Every hash call carries its own address (`[layer, period, key, chain, step]`
in `src/wots.rs`), so an attacker who faces 2^k targets cannot attack them
all with one search. Test that at toy sizes, where it can be run to
completion.

- **Function:** F_t(addr, x) is the first t bits of
  `th("tesseract/hkes/f", ps, addr, [x])`, the real chain-step framing,
  truncated.
- **Untweaked:** T targets y_k = F_t(a, x_k) under one shared address a.
  The attacker hashes candidates under a and checks each against all T
  targets. Predicted work to the first hit: about 2^t / T.
- **Tweaked, as in Tesseract:** T targets y_k = F_t(a_k, x_k), each under
  its own address. A candidate is tried under one address at a time.
  Predicted work: about 2^t, whatever T is.
- **Grid:** t = 24, 28, 32 and 36; T = 1, 2^8 and 2^16; at least 30 trials
  per cell, run to the first hit.
- **Report:** the median work per cell against the prediction. Every
  claimed hit is re-checked in Python hashlib before it counts.
- **Labels:** the toy sizes are **Measured**. The extrapolation to t = 128
  is an **Estimate**.

Write the probe in `bench/gpu-multitarget/` in the style of the two
existing probes: shared CPU and GPU code, a CPU oracle gate, CI that
compiles it and tests the CPU path. Land it in its own PR before running.

### 3c. Grinding rate (new probe; about 2 hours)

Threat model A3 says grinding is a pure computation contest that GPUs win
for the attacker. Measure the contest.

- **What the attacker does:** a pool that withholds or reorders blocks
  changes the candidate epoch nonce η. For each candidate it evaluates its
  own leader outputs for the next epoch:
  `h("tesseract/ivrf/leader", [commitment, v, η, slot])` for every slot,
  against its stake threshold (`src/ivrf.rs`, `src/leader.rs`).
- **The probe:** one thread per (candidate nonce, slot). The Rust oracle
  computes the leader count for a sample of candidates, and the GPU must
  match it.
- **Report:** candidate nonces fully evaluated per second per GPU at 432,000
  slots and at 10%, 20% and 30% stake.
- **Use:** feed that rate into the simulator's grinding adversary as its
  budget, and into the Phalanx discussion (threat model Q5, A3, and the
  open lookahead gap A7).
- **Synthetic values only:** the test pool's `v` are generated from a
  public seed, and no real key is involved.

## Stage 4: AI-driven attacks, using the resident model

Threat model A1 and A2 say AI makes attackers cheaper at finding gaps
between the proof and the code, and the mitigation is to run the same
tools first. Alien's resident model is that tool, and its inference is the
GPU use here. This stage needs no extra GPU memory.

### 4a. AI-generated adversarial inputs (about half a day)

1. Give the model SPEC §6a's wire formats and `src/wire.rs`. Ask it for
   malformed and boundary encodings of headers, votes, certificates,
   anchors, registrations and AURA seals, each as hex with a one-line
   rationale.
2. Add a corpus entry point to `tests/adversarial.rs`, for example a
   `TESSERACT_FUZZ_CORPUS=<dir>` variable, that runs each file through the
   same predicates as the fuzzer: decode, canonical re-encode, then the
   verifier. It must not panic and must not accept. Land it in its own PR
   with a test.
3. Run the model's corpus. Any panic, non-canonical decode or acceptance is
   a finding: commit the input as a regression test with the fix, in its
   own PR.
4. Report: the corpus size, the rationale categories, the findings (zero
   is a result), and the model and version used.

### 4b. Coverage-guided fuzzing (CPU, overnight)

The threat model lists cargo-fuzz as still to do. Alien's spare cores can
run it overnight.

- Add `fuzz/` targets for each decoder in `src/wire.rs`, with the same
  predicates as `tests/adversarial.rs`.
- Seed them with the existing corpus plus 4a's.
- Run 8 to 24 hours on the cores the model server does not use.
- Report: executions, coverage, and crashes with minimised reproducers.

### 4c. AI code audit, reproduce or discard (about half a day)

- Point the model at `src/wots.rs`, `src/hashkes.rs`, `src/anchor.rs`,
  `src/vote.rs` and `src/wire.rs`.
- A suspected bug counts only if a failing test reproduces it. Everything
  else is discarded and not reported as a finding.
- Report: the reproduced findings with their tests, and how many
  suggestions were discarded.

### 4d. Search adversary against the simulator (design first)

Threat model A2 says to run learned agents against the simulator.

- **Start with a black-box search, not a neural policy:** an evolutionary
  search over the withholding and timing knobs of `netsim`'s adversary,
  scored by chain-quality gain and common-prefix violations, and compared
  with LAM (section 8.3 of the paper).
- **CPU-bound:** the simulator runs on CPU, so this needs no GPU unless a
  neural policy is added later.
- **Report:** whether search finds a strategy that beats LAM at 20% or 30%
  stake. That would be a finding for gap A7.

## Not now: questions for a design PR, not a run

- **Bottom-tree generation on a GPU.** It is the largest compute in the
  protocol (2^17 WOTS+ key pairs, about 15 s per period), but it handles
  secrets. It needs a review of device-memory erasure, isolation and fault
  handling, and it should never run on a GPU shared with other work.
- **Lattice cryptanalysis of the hybrid ML-DSA option with GPU sieving.**
  That belongs to UMBRA's lattice threat-model work; coordinate with Sol
  there rather than duplicating it.

## Order and time

| Order | Stage | Needs new code first | Time on Alien |
|---|---|---|---|
| 1 | 0 preflight | no | 10 min |
| 2 | 1 parity, both probes, both GPUs | no | 30 min |
| 3 | 2 speed tables | no | 1 h |
| 4 | 3a hash-rate estimates | no | 30 min |
| 5 | 4a AI-generated inputs | corpus entry point | half a day |
| 6 | 3b multi-target | probe PR | 2 h |
| 7 | 3c grinding rate | probe PR | 2 h |
| 8 | 4b coverage-guided fuzzing | `fuzz/` targets | overnight |
| 9 | 4c AI audit | no | half a day |
| 10 | 4d search adversary | design PR | later |

Stages 0 to 3a need no new code and fit in one evening.
