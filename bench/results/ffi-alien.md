# FFI C ABI on alien real hardware (issue #226)

Packet: retest PR #225's C ABI (`ffi/`) on the alien hardware seat and measure
the mainnet-parameter first-signature time there. `ffi/README.md`'s only
timing record is a shared 4-vCPU cloud VM (16.8 s first signature).

Labels: Measured for the runs recorded below; research prototype / not audited
unchanged; no node-integration claim. No ABI or `src/` behaviour change in
this packet.

## Machine (alien seat)

- WSL2 distro `octanode` on the council host; kernel 6.18.58.1-microsoft-standard-WSL2, x86_64.
- CPU: 11th Gen Intel Core i9-11900KF @ 3.50GHz, 16 cores.
- RAM: 122 GB. Disk: 737 GB free on `/`.
- Ubuntu 24.04 LTS; rustc 1.100.1 (20ddd0171 2026-11-25), cargo 1.100.1; cc = gcc 13.3.0 (Ubuntu 13.3.0-6ubuntu2~24.04.1); git 2.43.0; make present.
- GHC: **not installed** (as found, 2026-12-10 ~20:50 UTC). Per the issue, GHC is not installed just to force the Haskell leg; the Haskell leg is recorded as not run on alien below.
- Clone used: `/root/tesseract-57` (shared alien clone). As found: branch `hermes/wots-verify-57` at 6581, clean working tree, remote origin = Kshot3000/Tesseract. Its checkout predates `ffi/`; the branch under test is fetched for the run and the clone is restored to its original state afterwards.

## Step 1 — inventory checkpoint

Inventory taken as found before any run, 2026-12-10 20:50 UTC. Nothing executed yet. Committed as the step-1 checkpoint (branch commit 64a8dfd).

## Step 2 — test runs (observed, alien, 2026-12-10 ~20:55–21:00 UTC)

Tree: `hermes/ffi-alien-226` at 64a8dfd (base 4ad46f9 = origin/main), checked out in `/root/tesseract-57`.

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

Observed range on alien: 15.8–16.0 s across 4 runs, versus 16.8 s recorded on the shared 4-vCPU cloud VM.

## Step 3 — summary

- Exact counts and timings above are quoted from the alien runs themselves (`/root/ffi-226-test1.log`, `/root/ffi-226-runtests.log` on the alien seat): 9/9 Rust ABI tests, 168/168 C checks with 0 failures, leader check 221/4000 at f = 1/20, and mainnet first-signature times 15.8 / 16.0 / 15.8 / 15.8 s.
- Haskell leg: **not run on alien** — ghc absent as found; not installed for this packet, per the issue.
- `ffi/README.md` "Measured" is scoped to both machines (cloud VM and alien), with the alien number added beside the cloud-VM number; the research-prototype / not-audited status and the absence of any node-integration claim are unchanged.
- No ABI or `src/` behaviour change: the packet touches only `bench/results/ffi-alien.md` (new) and `ffi/README.md` (Measured section).