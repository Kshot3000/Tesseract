# Timing side-channel check: hash-KES signing and iVRF evaluation (issue #172)

Status: **STEP 1 — model checkpointed BEFORE any measurement.** No timing
data exists yet; the results sections are filled only after the runs, and the
design below is frozen at this commit. Any class added after seeing results
would be labelled exploratory (none is planned).

The question: SPEC §12 "Side channels" and `docs/side-channel-review.md`
reviewed the secret-handling paths at code level (F1: hash-KES signing
control flow is secret-independent) and explicitly left measurement-based
analysis out ("Not reviewed: microarchitectural/measurement-based analysis
(cache, power, EM, timing) of any component"). This file measures timing on
the two paths that consume secret material — `HashKesSecret::sign`
(`src/hashkes.rs`) and `IvrfKey::eval` (`src/ivrf.rs`) — and reports what a
bounded measurement on one machine can and cannot support. **A null result is
Measured absence of detectable secret-dependent timing variation at the stated
floor on this machine/build. It is never Proven constant-time.**

## 1. Paths measured and their input classes (from code reading, pre-measurement)

**Hash-KES signing** — `HashKesSecret::sign(offset, msg)` (`src/hashkes.rs:415`).
Per call: `ensure_bottom` (early-return when the period tree exists), one
`period_secret` hash, one `header_digest` (tweakable hash over `msg`), then
`wots::sign`: 35 `sk` hashes plus `sum(digits(digest))` chain hashes (each a
tweakable-hash call), plus fixed-shape path/sig clones.

- Public inputs: `pub_seed`, `period`, `offset`, `msg` (the digest's 35
  base-16 digits set the chain lengths), key parameters.
- Secret inputs: the period `chain` value only, consumed as hash input in `sk`
  and as chain start values. Per F1 no secret indexes a table, selects a
  branch, or sizes an allocation; allocation shapes are public constants.

**iVRF evaluation** — `IvrfKey::eval(index, nonce)` (`src/ivrf.rs:101`).
Per call: one `value(seed, epoch, index)` hash (secret input), one tree-root
read, two `outputs` hashes, and `tree.prove(index)` = `depth` sibling copies
(no hashing). Work is fixed-shape given the tree depth.

- Public inputs: `epoch`, `index`, `nonce`, tree depth (set by `slots`).
- Secret inputs: the epoch `seed`, consumed only as hash input.

## 2. Predicted timing variation from public values alone (pre-measurement)

- KES signing: (a) `msg` length adds BLAKE2b blocks to `header_digest` — the
  one public knob that can be set deliberately and held across the whole
  sequence; used as control C1. (b) `sum(digits)` of the digest varies per
  offset: each chain step is one hash, and for pseudorandom digests the sum
  over the 32 message digits has mean ~240 (plus ~15 from the checksum
  digits) and SD ~26, so ±10% work swings occur between repetitions. Because
  each master seed derives its own `pub_seed`, the digest — and the digit sum
  — is independent per class per repetition (NOT common-mode); it is recorded
  per class per repetition as a public covariate and regressed, and its
  variance inflates the residual SD that the detection floor is computed from.
  (An earlier draft of this model proposed "LOW/MID/HIGH digit-sum message
  classes"; that cannot work — the digit sum is a property of the pseudorandom
  digest at each offset, not of the message content, so every message draws
  from the same ~N(255, 26) distribution. Caught before measuring; the
  message-length control replaces it.)
- iVRF eval: none within a fixed depth — 3 hashes + `depth` copies regardless
  of index or nonce. Depth changes only the copy count (6 vs 14 sibling
  32-byte copies), expected sub-microsecond.
- Secret-driven variation: **predicted zero beyond measurement noise**, because
  secret material enters only fixed-shape hash calls (F1/F2). Any measured
  secret-class difference above the floor would be a finding requiring
  investigation; a difference below the floor is not evidence of absence.

## 3. Positive controls (expected to move timing; a null is meaningless if these fail)

- **C1 — KES message-length control (within the signing path).** Three test
  messages of 64 B, 8 KiB and 32 KiB, signed with three keys that share one
  seed, so only the public message length differs. `header_digest` hashes the
  message, so the 32 KiB class runs ~255 extra BLAKE2b block compressions per
  sign versus the 64 B class; at BLAKE2b's ~1.5 GB/s single-core streaming
  rate that is ~15–25 µs, roughly 25–45% of the ~55 µs signing baseline
  implied by `wots-verify.md` (~190 ns per tweakable-hash call, ~300 calls
  per sign). Expected: class means ordered 64 B < 8 KiB < 32 KiB,
  approximately linear in message length (slope check across the three
  levels). The control must sit far above the detection floor; if it does
  not, the harness is dead and the seed-class nulls mean nothing.
- **C2 — iVRF depth control (within the eval path).** `eval` on depth-6
  (64 slots) vs depth-14 (16,384 slots) trees, same seed/index/nonce.
  Expected: small positive difference from the extra path copies (8 × 32-byte
  copies, no hashing); may fall below the floor — reported as measured either
  way, and a sub-floor depth effect is itself a useful calibration of what
  the floor excludes.
- **C3 — harness control (clock + interleaving).** The crate hash `h()` over a
  32-byte vs a 4 KiB input, same batch structure as the iVRF phase. Expected:
  clearly measurable difference (BLAKE2b block count). This proves the clock
  and interleaving resolve real workload differences on this machine.
- **Timer overhead.** 100,000 empty `Instant::now()` pairs, reported; per-call
  numbers include this overhead (iVRF batches of 16 amortize it ~16×).

## 4. Design (frozen)

- Machine: **alien seat** (WSL2 distro `octanode` on the bench host:
  i9-11900KF @ 3.50GHz, rustc/cargo 1.100.1), release build (`[profile.release]`
  as committed: opt-level 3 default, `debug = false`, no LTO), single-threaded,
  clock `std::time::Instant`. Alien is the seat of the published timing tables
  (`bench/results/wots-verify.md`), so these numbers are comparable to them.
  Test keys only; all seeds are local test material derived from documented
  constants (`h("tesseract/bench-172/seed", &[k])`). No real keys, no mainnet
  parameters. Timing on one machine/build only.
- KES parameters (test-scale, recorded): `max_periods = 4`,
  `slots_per_period = 2048`, period 0 throughout. Per-signature work is
  parameter-independent except the bottom-path clone length (11 nodes here vs
  17 at mainnet's 129,600 slots — 16-byte nodes, negligible); WOTS+ n=16,
  w=16 are crate constants, same as mainnet-like.
- KES seed classes: 8 test master seeds, identical public inputs otherwise
  (one fixed 64-byte message). Per key, the no-reuse rule forces one strictly
  increasing offset sequence, so: 100 warm-up signs (offsets 0..99, absorbing
  the bottom-tree build and branch predictors), then 1,000 measured signs
  (offsets 100..1099). The same offset sequence runs across all classes.
- KES control classes: C1's three lengths, one key each (shared seed), same
  warm-up/offset plan. Per class per repetition, the actual
  `sum(digits(header_digest))` is recomputed from public information
  (`wots::message_digest` + `wots::digits`, `pub_seed` re-derived from the
  seed exactly as `generate` does) and recorded in the raw data.
- iVRF seed classes: 8 test master seeds, `epoch = 7`, `slots = 1024`
  (depth 10), fixed `index = 42`, fixed nonce. Each measured sample is one
  batch of 16 `eval` calls (per-call = batch/16); 1,000 batches per class.
  100 warm-up evals per class. Correctness of each class's eval/verify round
  trip is asserted once at setup, outside timed regions.
- iVRF control: C2's depth-6/depth-14 pair (same seed/index/nonce, 1,000
  batches of 16 each); C3 hash control (1,000 batches of 16 `h()` calls per
  input size).
- Interleaving: round-robin across all classes of a phase within each
  repetition, so drift (scheduling, thermals) hits classes equally. Phases:
  KES (seed + C1 classes), iVRF (seed + C2), controls (C3 + timer overhead).
  `std::hint::black_box` barriers on inputs and outputs so no class can be
  optimized away and every measured op's result is consumed.
- Two independent full runs (fresh process each): run 1 feeds the results
  tables; run 2 checks run-to-run stability of the floor. `wots-verify.md`
  observed up to ~18% run-to-run spread on full verifies here, so the floor
  is stated per run and both runs are reported.
- Harness: new example `examples/timing_side_channel.rs` (cargo auto-discover;
  `examples/bench.rs` and all production code untouched), raw output
  `bench/results/timing-side-channel-<run>.jsonl` including a meta record
  (machine, build, parameters, seeds, control message lengths).

## 5. Statistics and detection floor (pre-declared)

- Per class: n, mean, SD, median, p05/p95, min/max of per-call times.
- Two-way decomposition (class factor x repetition factor) over the seed
  classes: class mean square vs residual; permutation test for the class
  effect (10,000 permutations, fixed seed, class labels exchanged within
  repetitions); effect size = max pairwise class-mean difference / residual
  SD.
- Detection floor (minimum detectable difference): MDD = (z_0.975 + z_0.80) x
  sqrt(2/n) x residual SD, i.e. alpha = 0.05 two-sided, power 0.80, for a
  two-class comparison at n samples per class; also reported as a percentage
  of the class mean. This is the claim-relevant number for the seed classes.
- Digit-sum regression (public covariate): within-class slope of time vs
  recorded digit sum, cross-checked against the ~190 ns/hash cost implied by
  `wots-verify.md`.
- Power check: C1/C3 observed effects divided by the MDD — the controls must
  sit far above the floor for a null on the seed classes to mean anything.
- Statistical work is done by `bench/model/timing_side_channel.py` (stdlib
  only), which generates the results sections into this file between markers
  and verifies them against the raw JSONL in `--check` mode, so no figure in
  the results sections is hand-transcribed.

## 6. Scope and labelling (pre-declared)

- Timing on one machine, one build profile only; no cache, power, or EM
  measurement; BLAKE2b/allocator/`zeroize` crate internals stay Cited.
- A null result on the seed classes = **Measured** absence of secret-dependent
  timing variation above the stated floor, on this machine/build, at the stated
  power. It is **not** a constant-time proof, and says nothing about
  microarchitectural channels.
- The code-level statements remain those of `docs/side-channel-review.md`
  (F1/F2); this measurement adds no new security claim. SPEC §12's side-channel
  bullet is updated only to record that a bounded timing measurement was
  performed and where its floor lies — the "measurement-based analysis remains
  out of scope" wording shrinks to exactly the unmeasured channels (cache,
  power, EM, other machines/builds).