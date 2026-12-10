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

## Step 1 — inventory checkpoint (this section)

Inventory taken as found before any run, 2026-12-10 20:50 UTC. Nothing executed yet.

## Step 2 — test runs

(to be filled from the observed output)

## Step 3 — summary

(to be filled)