# Extended-length fuzz run — issue #209

Harness: `tests/adversarial.rs`, length set by `TESSERACT_FUZZ_ITERS`
(default 3,000 cases per target). Each case: random bytes (1-in-8) or 1–4
structure-aware mutation operations on a valid corpus encoding (a mutation
can leave the bytes unchanged; exact corpus matches are exempt from the
predicate); any decode must re-encode byte-identically (canonical), must
not panic, and — where a predicate exists — must not be accepted by that
target's test predicate (the tests' own, not uniformly the verifier a node
runs next; see SPEC §6a).

SPEC §6a record (`docs/SPEC.md`): "the targets that existed at §6a's merge
ran 3,000,000 per target clean before merging, in release and, at 100,000,
in a debug build that traps integer overflow". §6a's merge is 89c34b2
(2026-12-09, "Strict wire decoding and an adversarial test harness").

## Targets at §6a's merge (the 3,000,000-record set)

From `git show 89c34b2:tests/adversarial.rs` — 7 fuzz calls, 9 runtime
target instances. At that commit the harness had NO verifier predicates
(added afterwards by 634c722, "fuzz the verifier, not only the decoders");
the §6a record is tied to §6a's merge text, and this inventory makes no
claim about what form the 3,000,000-per-target run covered beyond that text.

| target | seed(s) | corpus |
|---|---|---|
| header (x2: HashWots, MlDsa44) | 0x7e55+i | all headers, mixed schemes |
| block (x2) | 0xb10c+i | all blocks, mixed schemes |
| vote | 0x5e47 | 8 votes |
| short vote | 0x5407 | 8 short votes |
| anchor | 0xa4c4 | 8 anchors |
| telescope | 0x7e1e | 1 plain certificate |
| short telescope | 0x5c3e | 1 short certificate |

Their predicates in the run tree (5527823), which the step-3 run exercised:
header `apply` on the corpus entry's ledger state; block `apply_block` or
`apply_blocks` (the parallel sync path) on that state; vote `verify_vote`
at the pinned round/block; short vote `verify_short_vote` against the
anchor book at the pinned round/block; anchor registration of the decoded
anchor for its corpus seat on a fresh `AnchorBook`; telescope
`verify_telescope` and short telescope `verify_telescope_short`, both at
the pinned round/block.

## Targets added after §6a (no extended-run record before this run) — 14 runtime instances

The header/block loop grew a third scheme (HashAnchored, d897d13, 2026-12-09,
issue #33 — merged after 89c34b2), and 12 singleton targets were added
after it (aura seal 2026-12-09, the other 11 on 2026-12-10). Predicates
are the run tree's (5527823).

| target | predicate | seed | introduced by |
|---|---|---|---|
| header (x1: HashAnchored, third loop iteration) | `apply` | 0x7e57 | d897d13 (issue #33) |
| block (x1: HashAnchored, third loop iteration) | `apply_block` or `apply_blocks` | 0xb10e | d897d13 (issue #33) |
| support telescope | `verify_telescope_support`, target-equality oracle | 0x5099 | 3f3119a (issue #163) |
| short support telescope | `verify_telescope_support_short` | 0x5599 | 3f3119a (issue #163) |
| justification | `headers.len()==2 && oracle(target,tip)` (two-header chain pinned) | 0x1057 | 3f3119a (issue #163) |
| registration | NONE — canonical re-encoding only (unauthenticated commitment, SPEC §12 Gap) | 0x9e61 | 8c7f8bd (issue #178) |
| full cert | `verify_full`, quorum pinned to the corpus's 4 votes | 0xf011 | 98a3796 (issues #180/#181) |
| alba cert | `verify_alba` | 0xa1ba | 98a3796 (issues #180/#181) |
| peras cert | real verifier `verify(&peras_pc)` | 0x9e4a | 012ae81 (issue #184) |
| short peras cert | real verifier `verify_short` | 0x9e4b | 012ae81 (issue #184) |
| peras telescope | real verifier `verify` | 0x9e4c | 012ae81 (issue #184) |
| short peras telescope | real verifier `verify_short` | 0x9e4d | 012ae81 (issue #184) |
| aura seal | `aura_accepts` (Substrate `check_header` path) | 0xa07a | 634c722 (2026-12-09) |
| substrate header | `check_header`, full+short seal corpus | 0x5b57 | d81f2ee (issue #169) |

## Totals (run tree, 5527823)

- 19 fuzz calls: 23 runtime target instances (header x3, block x3, 17 singletons).
- 9 runtime instances predate §6a's merge record; 14 do not.
- `TESSERACT_FUZZ_ITERS` appears only in `tests/adversarial.rs` (checked
  `src/`, `tests/`); `tests/consensus.rs` only references fuzzing in a comment.

## Step 2: calibration and chosen iteration count (observed)

Machine: this host — Windows 11 Home, 11th Gen Intel Core i9-11900KF @ 3.50GHz
(16 cores), 127.7 GB RAM, rustc 1.100.0, release profile,
`--test-threads=1`. 2026-12-10.

Command (both calibration runs): `TESSERACT_FUZZ_ITERS=<N> cargo test --release
--test adversarial fuzzed -- --test-threads=1` — the `fuzzed` filter selects all
3 fuzz tests (23 runtime target instances); 18 other adversarial tests filtered out.

- N=3,000 (the harness default): 3 passed, 0 failed, finished in 6.81 s.
- N=30,000 (10x): 3 passed, 0 failed, finished in 34.24 s.

Two-point linear fit (fixed corpus setup + per-iteration cost):
34.24 - 6.81 = 27.43 s over 27,000 extra iterations -> ~1.016 ms per unit of N
across all 23 runtime instances; fixed overhead ~3.8 s. Projected wall for
N=3,000,000: ~3.8 s + ~3,048 s ~= 51 min (projection; the run's own wall time
is the observation in step 3).

Chosen count: 3,000,000 per target — the §6a scale — release. Started
2026-12-10 17:08:59 UTC on this host. If the run does not complete cleanly,
the recorded count is whatever actually finished, never the target number.

## Step 3: the 3,000,000-per-target run (observed, 2026-12-10)

The run step 2 recorded as started at 17:08:59 UTC produced no artifact and
was not running by 17:33 UTC (its session ended); no numbers are recorded
from it. Step 3 is a clean restart on the same tree: hermes/fuzz-extended-209
@ 18fe8e1, code identical to 5527823 (the two branch commits are docs-only).

Command: `TESSERACT_FUZZ_ITERS=3000000 RUST_BACKTRACE=1 cargo test --release
--test adversarial fuzzed -- --test-threads=1`. Host and toolchain: same as
step 2 (Windows 11 Home, i9-11900KF @ 3.50GHz, 16 cores, 127.7 GB RAM,
rustc 1.100.0, release profile, `--test-threads=1`).

- Start 2026-12-10T17:36:49Z, end 2026-12-10T18:28:50Z; exit code 0.
- Harness: 3 passed; 0 failed; 0 ignored; 0 measured; 18 filtered out;
  finished in 3121.29 s (52 min 01 s).
- Coverage: 23 runtime target instances × 3,000,000 cases = 69,000,000
  cases. Per case (`fuzz_checked`, tests/adversarial.rs): random bytes with
  probability 1-in-8, else 1–4 structure-aware mutation operations on a
  corpus encoding (a mutation can leave the bytes unchanged; exact corpus
  matches are exempt from the predicate). The decoder must not panic, and
  anything that decodes must re-encode byte-identically. For the 22
  predicate-bearing instances, the test predicate must not panic and must
  reject every changed case that decodes; the registration instance is
  canonical-only (no predicate, SPEC §12 Gap) and contributes
  panic/canonical evidence only.
- Result (Measured): all three fuzz tests passed — zero decoder panics and
  zero canonical re-encoding violations across the 69,000,000 cases, and,
  over the changed cases that decoded in the 22 predicate-bearing
  instances, zero predicate panics and zero accepted cases. `iters()` is
  read per fuzz call, so each of the 23 instances ran its own
  3,000,000-case loop.
- Prediction check: step 2's two-point fit projected ~3,051.8 s; observed
  3121.29 s, ~2.3% above the projection.
- Scope label: this record ties to 5527823's predicates and corpus
  (fuzz targets, predicates and corpora unchanged by #211/#215/#216
  through 98f0059), not to §6a's merge text; the §6a record (89c34b2)
  covered its own 9-instance set as written there.
- Not in this record: no debug overflow-trapping run was made (tracked as
  issue #218; SPEC §6a's 100,000 debug figure still covers only the
  §6a-merge targets), and the harness prints no per-target decoded counts
  — the main test asserts only that the aggregate decoded count is nonzero
  (the two AURA tests assert theirs individually), so per-target
  success-path reach in the main test is not evidenced here. Fuzzing is
  Measured evidence, not proof.
