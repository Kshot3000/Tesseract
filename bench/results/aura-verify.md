# PQ AURA block-seal verification throughput — measured (issue #115)

`cargo run --release --example bench -- aura-verify`
(`examples/bench.rs`, `aura-verify` mode; default bench output unchanged).
Times `AuraChainState::check_header` — the full sc-consensus-aura
`check_header` path with the hash-KES AURA seal (SPEC §9, `src/aura.rs`):
seal removal, slot extraction, drift and slot-increase checks, author
lookup, and hash-KES verification under the author's turn-indexed key —
single verifies at state N = 10,000 and a sequential batch of 1,000.

Machine: alien seat (octanode WSL2), 11th Gen Intel Core i9-11900KF
@ 3.50GHz, **6 CPUs visible** this session (WSL; earlier sessions saw 16
— `nproc` re-checked before the run), 31 GB RAM, x86_64 Linux,
kernel 6.18.58.1-microsoft-standard-WSL2, rustc/cargo 1.100.1
(20ddd0171 2026-11-25), **single-threaded**, release build. Tree benched:
branch `hermes/aura-verify-115`, commit `e413ea4` (off origin/main
d258a97). Runs 2026-12-19; logs `/root/115-run1.log`, `/root/115-run2.log`.

Parameters (mirroring `examples/aura.rs`): Midnight profile
(`demo_chain("midnight")`), 4 authorities, 1,024 turns/period x 64
periods, allowed_drift 0, turn-indexed hash-KES keys
(`vote_key_seed(.., Protocol::MidnightAura, ..)`). The chain is 10,000
sealed headers over slots 0..9,999: each authority's first block of a
period carries the full seal form, the rest the short form — the built
chain carries **12 full / 9,988 short seals** (4 authorities x 3
periods), so 99.9% of the measured verifies are short-seal verifies
against a cached period anchor, the steady state of a real chain. Keygen,
tree builds and signing are setup and not timed; every measured verify is
asserted to succeed (ok = N in both modes, both runs), so a silently-
failing check cannot produce a fast number.

The crate has no parallel or batched-verify path (no rayon at root);
row (b) is the sequential loop a syncing node would run. No parallelism
was added, so no parallel number is reported.

The resident model on the alien GPUs was not touched: this bench is
CPU-only. GPU memory before/after the runs (nvidia-smi, logged
`/root/115-gpu-before.log` / `/root/115-gpu-after.log`): GPU0
21,759 -> 21,728 MiB (background desktop fluctuation on the display
card), GPU1 constant at 21,313 MiB; the resident model stayed
GPU-resident on both cards.

## Measured times

| row | operation | N | run 1 | run 2 |
|---|---|---|---|---|
| (a) | single seal verify (`check_header`) | 10,000 | 57.4 µs/op (17,435 ops/s) | 55.3 µs/op (18,095 ops/s) |
| (b) | batch: 1,000 sequential seal verifies | 1,000 | 55.2 ms total (55.2 µs/op, 18,101 ops/s) | 52.6 ms total (52.6 µs/op, 19,010 ops/s) |

Run-to-run spread on this machine is ~4–5% on both rows; both runs are
reported as observed. Every verify in both runs returned success
(ok = 10,000 and ok = 1,000).

## Side by side with WOTS+ verify (different constructions — not a ranking)

`bench/results/wots-verify.md` (issue #57) measured the Cardano hash-KES
verify path on the same alien seat on 2026-12-09 (16 CPUs visible then,
single-threaded, release build). The rows below are different
constructions — a Cardano hash-KES header verify vs a Midnight AURA seal
check — measured in different sessions; they are placed side by side for
order-of-magnitude context only, not as a ranking claim.

| construction | operation | N | 2026-12-09 (wots-verify.md) | 2026-12-19 (this file) |
|---|---|---|---|---|
| Cardano hash-KES | single WOTS+ verify (digest + pk recovery) | 10,000 | 48.3–53.1 µs/op | — |
| Cardano hash-KES | full header verify | 1,000 | 110.6–130.2 µs/op | — |
| Cardano hash-KES | anchored `verify_slot`, anchor cached | 1,000 | 55.6–60.4 µs/op | — |
| Midnight AURA | seal verify (`check_header`, 99.9% short form) | 10,000 | — | 55.3–57.4 µs/op |

The AURA seal verify and the WOTS+ single verify sit in the same
~48–60 µs order on this machine. The AURA `check_header` does more than
a bare WOTS+ verify (header clone + hash, seal decode, slot and anchor
bookkeeping), and its short-seal path verifies against a cached period
anchor — the same amortization behind the anchored Cardano `verify_slot`
row (~56–60 µs). Measured; no claim beyond this machine.

## Verdict

- **A PQ AURA seal verify is ~55–57 µs single-threaded** on the alien
  core — the same order as the single WOTS+ verify (48–53 µs) and the
  anchored Cardano per-header path (56–60 µs) measured on the same
  machine. Measured.
- **A sequential batch holds per-op cost**: 1,000 back-to-back seal
  verifies run at 18,101–19,010 ops/s (52.6–55.2 ms total), within ~5%
  of the single-op number — no per-op setup/teardown inflation at batch
  scale. Measured.
- **99.9% of a real chain's seals are the short form** (one full seal per
  author per period, 12 of 10,000 here); the measured path is therefore
  dominated by the cached-anchor short-seal verify. Measured.
- No parallel/batched verify path exists in the crate; these are
  sequential numbers only. Gap if a sync workload needs more.

## Commands

```sh
# alien (octanode WSL2), branch hermes/aura-verify-115 @ e413ea4
cd /root/tesseract-57
export PATH=/root/.cargo/bin:$PATH
cargo build --release --example bench
./target/release/examples/bench aura-verify   # run 1 -> /root/115-run1.log
./target/release/examples/bench aura-verify   # run 2 -> /root/115-run2.log
```

## Raw output

Run 1 (`/root/115-run1.log`):

```
PQ AURA seal verification throughput (issue #115)
parameters: Midnight profile, 4 authorities, 1024 turns/period x 64 periods, turn-indexed hash-KES keys, full+short seal forms
single-threaded, release build
chain: 10000 sealed headers, slots 0..9999, 12 full seals / 9988 short seals
(a) single seal verify (check_header)               57.4 µs/op       17435 ops/s  (N=10000, ok=10000)
(b) batch of 1000 sequential seal verifies           55.2 ms total       18101 ops/s  (ok=1000)
```

Run 2 (`/root/115-run2.log`):

```
PQ AURA seal verification throughput (issue #115)
parameters: Midnight profile, 4 authorities, 1024 turns/period x 64 periods, turn-indexed hash-KES keys, full+short seal forms
single-threaded, release build
chain: 10000 sealed headers, slots 0..9999, 12 full seals / 9988 short seals
(a) single seal verify (check_header)               55.3 µs/op       18095 ops/s  (N=10000, ok=10000)
(b) batch of 1000 sequential seal verifies           52.6 ms total       19010 ops/s  (ok=1000)
```