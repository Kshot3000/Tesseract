# Debug overflow-trapping fuzz run — issue #218

Harness: `tests/adversarial.rs`, `TESSERACT_FUZZ_ITERS` cases per target
(default 3,000), in a debug build so that integer overflow traps. It is the
harness of the release record in `bench/results/fuzz-extended-209.md`
(issue #209), on a later tree with one more target.

Each case is random bytes (1-in-8) or 1–4 structure-aware mutations of a
valid corpus encoding. The decoder must not panic, and anything that decodes
must re-encode byte-identically. Where a target has a predicate, it must not
panic and must not accept a changed case. The predicates are the tests' own,
not uniformly the verifier a node runs next (SPEC §6a).

## Tree, host and targets (Measured, 2026-12-24)

- Tree: main ba8df33, clean, with no change to targets, predicates, profiles
  or `src/`.
- Host: 4-vCPU Intel Xeon 2.10 GHz cloud VM, Linux 6.18.44, rustc 1.97.0
  (2d8144b78 2026-07-07).
- `--list fuzzed`: 4 tests. From their source, 20 call sites and 24 runtime
  target instances (header and block run once per KES scheme).

| test | instances | seeds | predicate |
|---|---|---|---|
| `fuzzed_input_never_panics_and_decodes_canonically` | header x3, block x3, registration, vote, short vote, anchor, telescope, short telescope, support telescope, short support telescope, full cert, ALBA cert, Peras cert, short Peras cert, Peras telescope, short Peras telescope, justification (21) | 0x7e55–57, 0xb10c–0e, 0x9e61, 0x5e47, 0x5407, 0xa4c4, 0x7e1e, 0x5c3e, 0x5099, 0x5599, 0xf011, 0xa1ba, 0x9e4a, 0x9e4b, 0x9e4c, 0x9e4d, 0x1057 | all but registration |
| `fuzzed_aura_seals_never_panic_or_verify` | AURA seal (1) | 0xa07a | yes |
| `aura_headers_decode_from_bytes_and_fuzzed_headers_never_verify` | Substrate header (1) | 0x5b57 | yes |
| `fuzzed_genesis_never_panics_and_decodes_canonically` | genesis (1) | 0x6e5e | none; also rebuilds a ledger from what decodes |

22 instances carry a predicate; registration and genesis are canonical-only.
Genesis is the instance added since the #209 record.

## The debug build traps overflow (Measured)

- `Cargo.toml` has only `[profile.release] debug = false`. There is no dev or
  test profile section. The verbose build passes no `overflow-checks` flag,
  no `RUSTFLAGS` or cargo config was set, and cargo reports
  `unoptimized + debuginfo`.
- A throwaway test adding 1 to an environment-supplied `u64::MAX` panicked
  with "attempt to add with overflow", exit 101.
- Planted bug, in a throwaway worktree: an unused `v * 2` in the wire
  reader's `u64()`. At 3,000 per target the debug run failed with "attempt to
  multiply with overflow" on header case 12 (seed 32341) and genesis case 27
  (seed 28254). In release the same plant passed all 4 tests.
- A narrower plant in the same place, `v + 1`, traps only on exactly
  `u64::MAX`. At 300 per target it was missed. At 100,000 per target it was
  caught, on header case 1,116 (seed 32341) and genesis case 43,729 (seed
  28254). The two AURA tests passed with either plant, so the plants say
  nothing about those targets' reach.

## Calibration (Measured), projection (Conjectured)

Each test alone in a debug process, `--test-threads=1`, up to four processes
at once:

| test | low N | high N | projected at 100,000 |
|---|---|---|---|
| main (21 instances) | 500: 187.00 s | 3,000: 250.08 s | 2,698 s |
| genesis | 500: 60.72 s | 3,000: 65.49 s | 251 s |
| AURA seal | 500: 0.85 s | 5,000: 2.67 s | 41 s |
| Substrate header | 500: 0.86 s | 5,000: 2.64 s | 40 s |

Two-point linear fits summed to about 3,030 s, so 100,000 per target, the
debug count SPEC §6a already used, was chosen before the run.

An earlier attempt on 9bef808 (branch `hermes/debug-overflow-fuzz-218`,
eaf8b29) stopped after its own calibration with no result recorded. None of
its numbers are used here.

## The 100,000-per-target run (Measured, 2026-12-24)

Command: `TESSERACT_FUZZ_ITERS=100000 cargo test --test adversarial fuzzed --
--test-threads=1` (debug, no `--release`), on the tree and host above.

- Start 2026-12-24T04:12:26Z, end 2026-12-24T05:09:49Z, exit code 0.
- Harness: 4 passed; 0 failed; 0 ignored; 0 measured; 23 filtered out;
  finished in 3443.05 s.
- Coverage: 24 instances × 100,000 = 2,400,000 cases.
- Result: no overflow trap, no decoder or predicate panic, no non-canonical
  re-encoding and, in the 22 predicate-bearing instances, no changed case
  accepted.
- The projection was about 3,030 s; the run took about 14% longer. The
  repository's release suite, lint and the 100,000-count plant run shared the
  VM for part of it, so the duration is not a benchmark.

## Scope

- Measured evidence at fixed seeds, not proof that no overflow exists. The
  missed plant at 300 per target shows a narrow overflow needs a high count
  to be reached.
- The harness prints no per-target decoded counts. The main test asserts
  only that its aggregate is nonzero; the other three assert their own.
- The trap covers the arithmetic operators. Explicit `wrapping_*` and
  `saturating_*` calls and lossy `as` casts do not trap in any build.
- Only the fuzz tests ran at this length, not the rest of the debug suite.
