# Debug overflow-trapping fuzz run — issue #218

Harness: `tests/adversarial.rs`, `TESSERACT_FUZZ_ITERS` cases per target
(default 3,000) — the same harness as the release record in
`bench/results/fuzz-extended-209.md` (issue #209), run in a DEBUG build
(no `--release`) so arithmetic overflow traps. Each case: random bytes
(1-in-8) or 1–4 structure-aware mutation operations on a valid corpus
encoding; any decode must re-encode byte-identically (canonical), must not
panic, and — where a predicate exists — must not be accepted by that
target's test predicate.

## Step 1: inventory (observed, 2026-12-10)

Tree: origin/main 9bef808 (merge of PR #217), branch
`hermes/debug-overflow-fuzz-218`. Toolchain: rustc 1.100.0
(0ef1bc386 2026-11-09), cargo 1.100.0 (3acc79c0c 2026-11-05). Host:
Windows 11, 11th Gen Intel Core i9-11900KF @ 3.50GHz (16 cores), 127.7 GB
RAM — the same calibration host as #209.

The `fuzzed` name filter selects 3 tests and 23 runtime target instances
(19 static call sites; the two looped sites run once per scheme parameter
set). 22 instances carry a verifier predicate; `registration` is
canonical-only (a commitment carries no credential, SPEC §12 Gap).

| target | seed(s) | test | predicate |
|---|---|---|---|
| header | 0x7e55+i, i=0..2 | fuzzed_input_never_panics_and_decodes_canonically | `apply` on the corpus entry's ledger state, under blocks[0] (HashWots), blocks[3] (MlDsa44), blocks[6] (HashAnchored) params |
| block | 0xb10c+i, i=0..2 | (same) | `apply_block` or `apply_blocks` (parallel sync path) on that state |
| registration | 0x9e61 | (same) | none — `fuzz_canonical`: canonical re-encode only |
| vote | 0x5e47 | (same) | `verify_vote` at the pinned round/block |
| short vote | 0x5407 | (same) | `verify_short_vote` against the anchor book |
| anchor | 0xa4c4 | (same) | registration of the decoded anchor for its corpus seat on a fresh `AnchorBook` |
| telescope | 0x7e1e | (same) | `verify_telescope` |
| short telescope | 0x5c3e | (same) | `verify_telescope_short` |
| support telescope | 0x5099 | (same) | `verify_telescope_support` |
| short support telescope | 0x5599 | (same) | `verify_telescope_support_short` |
| full cert | 0xf011 | (same) | `verify_full` quorum pinned to the corpus's four votes |
| alba cert | 0xa1ba | (same) | `verify_alba` |
| peras cert | 0x9e4a | (same) | `PerasCert::verify` on the decoded value |
| short peras cert | 0x9e4b | (same) | `verify_short` |
| peras telescope | 0x9e4c | (same) | telescope `verify` |
| short peras telescope | 0x9e4d | (same) | telescope `verify_short` |
| justification | 0x1057 | (same) | `headers.len() == 2 && oracle()` — pins the two-header chain (a canonical superset legitimately justifies the same ancestry) |
| aura seal | 0xa07a | fuzzed_aura_seals_never_panic_or_verify | `aura_accepts` |
| substrate header | 0x5b57 | aura_headers_decode_from_bytes_and_fuzzed_headers_never_verify | `check_header` with `allowed_drift` |

This matches the #209 record's "23 runtime target instances / 22
predicate-bearing"; the target set is unchanged between 9bef808 and the
#209 run tree (docs-only merges since).

### Overflow-trapping evidence (the debug profile on this tree)

- `Cargo.toml` has no `[profile.dev]` section (only `[profile.release]
  debug = false`) — the dev profile is Cargo's default.
- `cargo test --no-run -v` on this tree: the rustc invocations for the lib
  and the test binaries carry no `-C overflow-checks` flag at all (only
  `-C debuginfo=2`, `-C embed-bitcode=no`, metadata/filename flags) — the
  debug build inherits rustc 1.100 defaults rather than an explicit cargo
  flag.
- Observed rustc 1.100.0 defaults, bare rustc, no flags:
  - constant folding: `let a: u32 = u32::MAX; println!("{}", a + 1)` is a
    compile error — `#[deny(arithmetic_overflow)]` on by default;
  - runtime: an env-sourced `u32::MAX + 1` panics with
    "attempt to add with overflow", exit code 101.
- Probe test under `cargo test --test probe218_overflow` (debug build,
  `PROBE218_A=18446744073709551615`): panics with "attempt to add with
  overflow", exit code 101. The probe was a throwaway file, deleted before
  the first commit.

The lib crate is compiled with exactly the flag set shown above (no
`-C overflow-checks`), and the probe proves that flag set traps runtime
overflow — so the fuzz targets' lib code runs with trapping enabled in
this debug build. The §6a premise ("a debug build that traps integer
overflow") holds on the current tree. (Measured)