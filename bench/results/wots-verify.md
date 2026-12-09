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