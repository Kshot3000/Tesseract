# WOTS+ / hash-KES verification throughput — measured (issue #57)

`cargo run --release --example bench -- wots-verify`
(`examples/bench.rs`, `wots-verify` mode; default bench output unchanged).
Verification primitives measured: the single WOTS+ verify
(`hashkes::wots_pk_from_sig_for_msg`, the digest + public-key recovery that
`verify` runs twice per header), the full `hashkes::verify`, a sequential
batch of header verifies, and — as labelled reference rows — the anchored
per-header path (`verify_slot` with a cached anchor, and
`verify_anchor` + `verify_slot`).

Machine: alien seat (octanode WSL2), 11th Gen Intel Core i9-11900KF
@ 3.50GHz, 16 cores visible, **single-threaded** timings; x86_64 Linux,
rustc/cargo 1.100.1, release build. Tree benched: branch
`hermes/wots-verify-57`, commit
`eed65812f1e8df7f11ebbe7d74664af66a8d9304`.

Parameters: `Params::cardano_mainnet_like()` — 432,000 slots/epoch, 64 top
WOTS+ keys, 129,600 slots per KES period (36 h), WOTS+ w=16, n=16 B. One
fixed key, one fixed 1,500-byte message. Every measured operation is
asserted to return true, so a silently-failing verify cannot produce a fast
number. Two runs.

The crate has **no parallel or batched verify path** (no rayon in the root
Cargo.toml); row (c) is the sequential loop a relay or indexer would run.
No parallelism was added, so no parallel number is reported.

## Measured times

| row | operation | N | run 1 | run 2 |
|---|---|---|---|---|
| (a) | single WOTS+ verify (digest + pk recovery) | 10,000 | 48.3 µs/op (20,721 ops/s) | 53.1 µs/op (18,822 ops/s) |
| (b) | full hash-KES header verify | 1,000 | 110.6 µs/op (9,045 ops/s) | 130.2 µs/op (7,680 ops/s) |
| (c) | batch: 1,000 sequential header verifies | 1,000 | 109.7 ms total (9,118 ops/s) | 119.6 ms total (8,363 ops/s) |
| (d) | anchored: `verify_slot`, anchor cached | 1,000 | 55.6 µs/op (17,979 ops/s) | 60.4 µs/op (16,564 ops/s) |
| (e) | anchored: `verify_anchor` + `verify_slot` | 100 | 104.6 µs/op (9,559 ops/s) | 104.3 µs/op (9,584 ops/s) |

Run-to-run spread on this machine is up to ~18% on the full verify; both
runs are reported as observed.

## Verdict

- **A full hash-KES header verify is ~0.11–0.13 ms single-threaded** on the
  alien core — the same order as the ~0.11 ms measured on the 2.3 GHz Xeon
  core (`xeon-4core.md`), on a different machine. Measured.
- **The anchored steady-state per-header cost is ~56–60 µs** (`verify_slot`
  with the period anchor cached), because the anchor — one top WOTS+
  recovery plus its path — is verified once per pool per KES period instead
  of riding in every header. Measured.
- **A sequential batch holds per-op cost**: 1,000 back-to-back verifies run
  at 8,363–9,118 ops/s, within ~18% of the single-op number — no per-op
  setup/teardown inflation at batch scale. Measured.
- Batch/parallel verification does not exist in the crate; the numbers
  above are the sequential path only. Gap if a sync workload needs more.

## Raw output

Run 1:

```
WOTS+ / hash-KES verify throughput (issue #57)
parameters: 432000 slots/epoch, 64 KES periods, 129600 slots/period, WOTS+ w=16 n=16 B
single-threaded, release build

(a) single WOTS+ verify (digest + pk recovery)       48.3 µs/op       20721 ops/s  (N=10000, ok=10000)
(b) full hash-KES header verify                     110.6 µs/op        9045 ops/s  (N=1000, ok=1000)
(c) batch of 1000 sequential header verifies            109.7 ms total        9118 ops/s  (ok=1000)
(d) anchored: verify_slot (anchor cached)            55.6 µs/op       17979 ops/s  (N=1000, ok=1000)
(e) anchored: verify_anchor + verify_slot           104.6 µs/op        9559 ops/s  (N=100, ok=100)
```

Run 2:

```
WOTS+ / hash-KES verify throughput (issue #57)
parameters: 432000 slots/epoch, 64 KES periods, 129600 slots/period, WOTS+ w=16 n=16 B
single-threaded, release build

(a) single WOTS+ verify (digest + pk recovery)       53.1 µs/op       18822 ops/s  (N=10000, ok=10000)
(b) full hash-KES header verify                     130.2 µs/op        7680 ops/s  (N=1000, ok=1000)
(c) batch of 1000 sequential header verifies            119.6 ms total        8363 ops/s  (ok=1000)
(d) anchored: verify_slot (anchor cached)            60.4 µs/op       16564 ops/s  (N=1000, ok=1000)
(e) anchored: verify_anchor + verify_slot           104.3 µs/op        9584 ops/s  (N=100, ok=100)
```

Full suite on the same tree (`cargo test --release`): 153 passed, 0 failed.

---

# WOTS+ verify throughput at w=256 — measured (issue #117)

Same protocol as rows (a) and (c) above (packet #57 / PR #86): single WOTS+
verify (header digest + public-key recovery) at N=10,000 and a sequential
batch of 1,000 verifies, two runs each, release build, every measured verify
asserted true — a silently-failing verify cannot produce a fast number.

Difference from the rows above, stated up front: at w=256 the production
`hashkes` path cannot run (production `W` in `src/hashkes.rs` is 16 and
unchanged — this packet changes no production parameter), so the measurement
goes through the bench-only prototype `examples/wots_w256.rs` — the same one
PR #60 used on the VM — which mirrors the `src/hashkes.rs` chain functions
with `w` as a parameter: same domain tags, same tweakable hash, same key
derivation. One fixed key, one fixed 1,500-byte message, addr [1, 0, 0],
period 0, offset 0 — same shape as the rows above. The batch here is bare
WOTS+ verifies; row (c) above batched full header verifies (two recoveries
plus the Merkle path), so the batch ratio against row (c) is indicative —
row (a) is the clean comparison.

Machine: alien seat (octanode WSL2), 11th Gen Intel Core i9-11900KF
@ 3.50GHz, 16 cores visible, **single-threaded** timings; x86_64 Linux,
rustc/cargo 1.100.1, release build. Tree benched: branch
`hermes/wots256-verify-117`, commit 57f16a0ac20e1a1714381e34bb926f73c9d1ecaa.

Parameters: WOTS+ w=256, n=16 B (LEN1=16, LEN2=2 → 18 chains, 288 B bare
signature); all other parameters as `Params::cardano_mainnet_like()` —
432,000 slots/epoch, 64 KES periods, 129,600 slots/period. Production `W`
in `src/hashkes.rs` is unchanged.

## Measured times

| row | operation | N | run 1 | run 2 |
|---|---|---|---|---|
| (a) | single WOTS+ verify (digest + pk recovery), w=256 | 10,000 | PENDING | PENDING |
| (c) | batch: 1,000 sequential WOTS+ verifies, w=256 | 1,000 | PENDING | PENDING |

Label: Measured (alien hardware, this packet) once rows are filled.

## Ratios against existing figures (separate rows, hardware classes not merged)

PENDING — filled after the runs: ratio vs the w=16 alien rows above
(PR #86, production path, same machine) and vs PR #60's VM figures
(`bench/results/wots-w256.md`, ~0.75 ms sign/verify at w=256, AMD EPYC 9D25
shared VM) as a separate hardware class.