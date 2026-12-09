# Pending-set pressure (issue #93)

Measured 2026-12-09 on the Hermes seat host (Intel i9-11900KF @ 3.50GHz,
Windows, release build), netsim binary of branch hermes/pending-pressure-93
(d6280ca, rebased onto main a4c0f93). The sweep is seed-deterministic:
3 scenarios × 11 bounds (default plus 2, 4, 8, 16, 32, 64, 128, 256, 512,
1024) = 33 runs. A bound at or above MAX_PENDING (1,024) clamps to the
default, so the top of the grid is a control, not a new point.

Model: `pending=<n>` builds every node's mempool with
`Mempool::with_capacity(n)` instead of the default bound. Under the flag
the report adds one line splitting the run's evictions by kind —
unprotected fresh submissions (the policy working as designed) versus the
protected re-broadcast fallback (the recovery path the bound discarded) —
plus the fresh submissions refused because the pending set was full of
re-broadcasts. Gossip delivery is unbounded unless `fanout=<f>` is set
(issue #90), so any node's queue can be pressured by any submission: the
pending bound is the only defence this measurement models.

## Scenarios

- honest baseline: `netsim epochs=3 adv=0 seed=0` (10 pools, delay 2)
- late recovery (PR #56 pin): `netsim pools=3 epochs=3 late=1:2 adv=0.3
  seed=0` (delay 2)
- equivocate recovery (PR #26/#76 config): `netsim epochs=3 adv=0.3
  mode=equivocate delay=6 seed=1` — seed 1 is the seed where rollback
  re-queues fire (18 re-submissions at the default bound)

## Equivocate recovery

| bound | evictions fresh / re-broadcast | refusals | re-submissions | own-node recoveries | equivocations | honest chain | rollbacks | prefix @20 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| default (no flag) | — | — | 18 | 2 | 110 | 294 | 556 | held |
| 1024 | 0 / 0 | 0 | 18 | 2 | 110 | 294 | 556 | held |
| 512 | 0 / 0 | 0 | 18 | 2 | 110 | 294 | 556 | held |
| 256 | 0 / 0 | 0 | 18 | 2 | 110 | 294 | 556 | held |
| 128 | 0 / 0 | 0 | 18 | 2 | 110 | 294 | 556 | held |
| 64 | 0 / 0 | 0 | 18 | 2 | 110 | 294 | 556 | held |
| 32 | 0 / 0 | 0 | 18 | 2 | 110 | 294 | 556 | held |
| 16 | 0 / 0 | 0 | 18 | 2 | 110 | 294 | 556 | held |
| 8 | 59 / 0 | 0 | 15 | 0 | 80 | 274 | 450 | held |
| 4 | 179 / 0 | 0 | 9 | 0 | 80 | 262 | 411 | held |
| 2 | 239 / 0 | 0 | 5 | 0 | 80 | 236 | 411 | held |

Bounds 16–1024 reproduce the default report byte-identically (apart from
the conditional pressure line; verified by diff), so the seven identical
rows are the control, listed for the record.

## Honest baseline

| bound | evictions fresh / re-broadcast | refusals | invalid blocks | honest chain | rollbacks | prefix @20 |
| --- | --- | --- | --- | --- | --- | --- |
| default (no flag) | — | — | 0 | 323 | 75 | held |
| 1024 | 0 / 0 | 0 | 0 | 323 | 75 | held |
| 512 | 0 / 0 | 0 | 0 | 323 | 75 | held |
| 256 | 0 / 0 | 0 | 0 | 323 | 75 | held |
| 128 | 0 / 0 | 0 | 0 | 323 | 75 | held |
| 64 | 0 / 0 | 0 | 0 | 323 | 75 | held |
| 32 | 0 / 0 | 0 | 0 | 323 | 75 | held |
| 16 | 0 / 0 | 0 | 0 | 323 | 75 | held |
| 8 | 59 / 0 | 0 | 9 | 317 | 72 | held |
| 4 | 179 / 0 | 0 | 65 | 268 | 65 | held |
| 2 | 239 / 0 | 0 | 94 | 242 | 55 | held |

## Late recovery

| bound | evictions fresh / re-broadcast | refusals | re-submissions | honest chain | prefix @20 |
| --- | --- | --- | --- | --- | --- |
| default (no flag) | — | — | 1 | 204 | held |
| 1024 | 0 / 0 | 0 | 1 | 204 | held |
| 512 | 0 / 0 | 0 | 1 | 204 | held |
| 256 | 0 / 0 | 0 | 1 | 204 | held |
| 128 | 0 / 0 | 0 | 1 | 204 | held |
| 64 | 0 / 0 | 0 | 1 | 204 | held |
| 32 | 0 / 0 | 0 | 1 | 204 | held |
| 16 | 0 / 0 | 0 | 1 | 204 | held |
| 8 | 0 / 0 | 0 | 1 | 204 | held |
| 4 | 0 / 0 | 0 | 1 | 204 | held |
| 2 | 10 / 0 | 0 | 1 | 204 | held |

The late report line is identical at every bound: the commitment lands at
slot 1192 in a block forged by pool 0, its carrying block rolls back at
slot 1398 — after rule 7.1's window closed (last on-time landing slot
1200) — the mempool re-submits, the re-broadcast never lands again, and
pool 1 forges 50 invalid blocks in epoch 2 and leads none on the honest
chain.

## Findings (Measured, simulator-only)

1. **The protection held at every bound tested.** Across all 33 runs:
   zero protected re-broadcast evictions, zero fresh refusals. Every
   eviction that occurred (59–239 per run at bounds ≤ 8) fell on
   unprotected fresh submissions. The SPEC §12 claim — a pool's only
   recovery path is never the first thing the bound discards — is
   measured simulator behaviour down to capacity 2, not merely a stated
   policy.
2. **The break point for outcome preservation is between 8 and 16.** At
   bounds ≥ 16 all three scenarios reproduce the default report
   byte-identically with zero evictions. At bound 8 the equivocate
   recovery already degrades: re-submissions 18 → 15, own-node
   recoveries 2 → 0, honest chain 294 → 274, invalid blocks 0 → 30.
3. **The failure mode below the break is upstream of the re-broadcast
   path.** The bound never refused and never evicted a re-broadcast; what
   broke is fresh registrations being evicted before they are carried
   (94 invalid blocks at baseline bound 2, 82 at equivocate bound 2).
   The in-flight registration set shrinks, fewer carrying blocks exist,
   and rollback re-queues have less to recover: re-submission throughput
   falls (18 → 5 at equivocate bound 2) even though the re-broadcast
   path itself is never pressured into overflow. The
   queue-full-of-re-broadcasts paths (refuse fresh; FIFO among equals)
   never fired at simulator scale in any scenario; they remain pinned
   only by the unit tests in `tests/mempool.rs`
   (`rebroadcasts_survive_eviction_pressure_ahead_of_fresh_submissions`,
   `a_full_pool_of_rebroadcasts_refuses_fresh_but_not_rebroadcasts`).
4. **The late scenario is capacity-independent.** The pinned outcome —
   commitment lost after rule 7.1's deadline — is identical at every
   bound from 2 to 1,024. Even at bound 2, where 10 fresh submissions
   were evicted, the recovery-path re-broadcast itself survived
   (protected), and the chain outcome (204 blocks, prefix held) never
   moved. The loss there is the deadline, not the bound.
5. **Safety is not the casualty; liveness is.** The common prefix at
   depth 20 held at every capacity of every scenario — the pending bound
   does not perturb chain selection or consensus safety in these runs.
   What degrades is settlement: equivocate recovery at bound 8 settles
   254 of 274 final-chain blocks, mean 529.8 slots, versus 274 of 294,
   mean 499.1, at the default bound.

## Still idealised

- One seed per scenario (0 for baseline and late, 1 for equivocate — the
  seed where re-queues fire). The grid is capacities at fixed configs,
  not a distribution over configs.
- Gossip delivery is unbounded by default; it is bounded only when
  `fanout=<f>` is set (issue #90). No fanout × capacity interaction is
  measured here.
- Fee-based eviction stays out of scope (fees are out of scope for the
  simulator).
- MAX_PENDING = 1,024 is the default bound; the grid tops out at exactly
  that value (clamped), so the default behaviour is the control column.

## Commands

```sh
cargo build --release --bin netsim
# honest baseline
./target/release/netsim epochs=3 adv=0 seed=0 pending=<n>
# late recovery (PR #56 pin)
./target/release/netsim pools=3 epochs=3 late=1:2 adv=0.3 seed=0 pending=<n>
# equivocate recovery (PR #26/#76 config)
./target/release/netsim epochs=3 adv=0.3 mode=equivocate delay=6 seed=1 pending=<n>
# n in {2, 4, 8, 16, 32, 64, 128, 256, 512, 1024}; omit pending=<n> for the
# default column
```

Credit: kshot.
