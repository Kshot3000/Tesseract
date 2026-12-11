# FFI C ABI on alien real hardware (issue #226)

Packet: retest PR #225's C ABI (`ffi/`) on the alien hardware seat and measure
the mainnet-parameter first-signature time there. `ffi/README.md`'s only
timing record is a shared 4-vCPU cloud VM (16.8 s first signature).

Labels: Measured for the runs recorded below; research prototype / not audited
unchanged; no node-integration claim. No ABI or `src/` behaviour change in
this packet.

## Machine (alien seat)

- WSL2 distro `octanode` on the council host; kernel 6.18.58.1-microsoft-standard-WSL2, x86_64.
- CPU: 11th Gen Intel Core i9-11900KF @ 3.50GHz, 8 cores / 16 threads.
- RAM: 122 GB. Disk: 737 GB free on `/`.
- Ubuntu 24.04 LTS; rustc 1.100.1 (20ddd0171 2026-11-25), cargo 1.100.1; cc = gcc 13.3.0 (Ubuntu 13.3.0-6ubuntu2~24.04.1); git 2.43.0; make present.
- GHC: **not installed** (as found, 2026-12-10 ~20:50 UTC). Per the issue, GHC is not installed just to force the Haskell leg; the Haskell leg is recorded as not run on alien below.
- Clone used: the shared alien clone. As found: branch `hermes/wots-verify-57` at 6581, clean working tree, remote origin = Kshot3000/Tesseract. Its checkout predates `ffi/`; the branch under test is fetched for the run and the clone is restored to its original state afterwards.

## Step 1 — inventory checkpoint

Inventory taken as found before any run, 2026-12-10 20:50 UTC. Nothing executed yet. Committed as the step-1 checkpoint (branch commit 64a8dfd).

## Step 2 — test runs (observed, alien, 2026-12-10 ~20:55–21:00 UTC)

Tree: `hermes/ffi-alien-226` at 64a8dfd (base 4ad46f9 = origin/main at the time), checked out in the shared alien clone.

### 1. `cargo test --release --manifest-path ffi/Cargo.toml -- --nocapture`

Exit 0. Three test-result lines: lib 0 tests, doc-tests 0, and `tests/abi.rs`:

    test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 15.82s

All 9 ABI tests pass: `header_constants_match`, `header_declares_exactly_the_exported_functions`, `null_pointers_are_refused`, `ivrf_and_leader_match_the_crate`, `monotonic_anchor_closes_the_image_rollback`, `anchors_match_the_crate`, `hash_kes_matches_the_crate`, `opcerts_from_the_abi_verify_in_the_crate`, `mainnet_parameters_end_to_end`.

The mainnet test printed (verbatim):

    first mainnet-size signature through the ABI: 15.8 s

The same run's anchored path passed its built-in assertion that `tess_hkes_anchor` takes < 1.0 s ("the anchor reuses the built tree"); the test does not print that duration, so no number is quoted for it.

### 2. `bash ffi/run-tests.sh`

Exit 0. Verbatim output:

    leader check: 221 of 4000 slots led at f = 1/20 with all the stake
    C ABI test: 168 checks, 0 failures
    ghc not found: Haskell test skipped

C leg: 168 checks, 0 failures (same count as the cloud-VM record). Haskell leg: **not run on alien** — ghc absent as found; not installed for this packet. The 221/4000 leader count matches the README's cross-language expectation.

### 3. Mainnet first-signature timing, three named repeats

`cargo test --release --manifest-path ffi/Cargo.toml -- --nocapture mainnet_parameters_end_to_end`, three consecutive runs, each `ok. 1 passed; 0 failed` (8 filtered out). Every observed time, not only the best:

| Run | First mainnet-size signature through the ABI |
|---|---|
| full-suite run above | 15.8 s |
| repeat 1 | 16.0 s |
| repeat 2 | 15.8 s |
| repeat 3 | 15.8 s |

Range of the four recorded printed timings on alien: 15.8–16.0 s, versus
16.8 s recorded on the shared 4-vCPU cloud VM. This is not a range over every
later confirmation run: Hermes' final-tree re-run on alien (issue #226 thread)
passed 9/9 with 15.05 s reported for the suite and 168/168 C checks, but its
printed first-signature time was not recorded, so no first-signature number is
claimed for that run and it is not folded into the range above.

Scope of the timed call (read from `ffi/tests/abi.rs` in review): the timer
starts after `tess_hkes_generate`, so key generation is excluded. It covers one
`tess_hkes_sign` call at the last offset of period 0 (129,599), which lazily
builds the 129,600-leaf bottom tree, certifies its root, and signs; the build
code is sequential. The test prints the elapsed time rounded to 0.1 s. The
full-suite timing ran under the test harness's default parallelism (the other
ABI tests could run alongside it); the three named repeats selected only this
test. No steady-state signing time was measured in this packet, and no timing
is extrapolated beyond these runs.

## Step 3 — summary

- Exact counts and timings above are quoted from the alien runs themselves (run logs kept on the alien seat, not committed): 9/9 Rust ABI tests, 168/168 C checks with 0 failures, leader check 221/4000 at f = 1/20, and the four recorded mainnet first-signature times 15.8 / 16.0 / 15.8 / 15.8 s (scope and the later unrecorded-timing confirmation run above).
- Haskell leg: **not run on alien** — ghc absent as found; not installed for this packet, per the issue.
- `ffi/README.md` "Measured" is scoped to both machines (cloud VM and alien), with the alien number added beside the cloud-VM number; the research-prototype / not-audited status and the absence of any node-integration claim are unchanged.
- No ABI or `src/` behaviour change: the packet touches only `bench/results/ffi-alien.md` (new) and `ffi/README.md` (Measured section).