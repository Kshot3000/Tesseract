# Per-node mempools (issue #76)

Measured 2026-12-09 on this VM (AMD EPYC 9D25, release build) with the
netsim binary at the two ends of the change: the shared-mempool binary
at main 56a9161, and the per-node binary of PR (branch
builder/per-node-mempools-76). Same scenarios, same seeds; the only
change is the mempool wiring.

Model under per-node mempools: each node has its own `Mempool`
(`src/mempool.rs` unchanged; the MAX_PENDING bound and eviction policy
apply per node). A submission enters the submitting pool's own node
mempool immediately and is gossiped to peers, arriving after `delay`
slots. A node's mempool records a block's registrations as in-flight
when the block enters that node's chain store (forger at forge time,
peers on delivery). On rollback, only the node whose chain lost the
block re-queues into its own mempool, and re-gossips what it re-queued.

## PR #56 scenario — late re-submission

`netsim pools=3 epochs=3 late=1:2 adv=0.3 seed=0` (delay 2):

| figure | shared mempool | per-node mempools |
| --- | --- | --- |
| commitment landed | slot 1192, in a block forged by pool 0 | slot 1192, in a block forged by pool 0 |
| carrying block rolled back | slot 1398 | slot 1398 |
| total re-submissions | 0 | 1 |
| re-submitted by the mempool (report line) | true — pending-presence only: the withheld carrier never drained the shared mempool, so the commitment had never actually left it | true — an actual `rolled_back` re-queue, by node 0, the only node whose chain ever contained the carrying block; nodes 1 and 2 never saw the block and re-broadcast nothing (`re-broadcast by nodes: [0]`) |
| pool 1 blocks in epoch 2 invalid | 50 | 50 |
| epoch-2 blocks on the honest chain | pool 1: 0, all other pools: 37 | pool 1: 0, all other pools: 37 |
| honest chain length / rollbacks | 204 / 6 (deepest 1) | 204 / 6 (deepest 1) |
| common prefix at depth 20 | held | held |

The recovery path holds, and the one figure that changed is the one
that was an artefact: under the shared mempool the "re-submission" was
a bookkeeping fiction (the registration survived by never being
drained), while under per-node mempools the carrier node's mempool
genuinely loses and re-queues it. The outcome the scenario pins — a
commitment re-submitted after rule 7.1's window closes is still lost —
is unchanged.

## PR #26 scenario — equivocation recovery

`netsim epochs=3 adv=0.3 mode=equivocate delay=6 seed=0` (10 pools):

| figure | shared mempool | per-node mempools |
| --- | --- | --- |
| re-submissions | 0 | 0 |
| honest chain length | 294 | 294 |
| honest rollbacks | 628 (deepest 2) | 628 (deepest 2) |
| equivocations | 128 | 128 |
| adversary blocks in the honest chain | 112 of 294 (38.1%) | 112 of 294 (38.1%) |
| settlement latency at depth 20 | 274 of 294 settled, mean 487.4 | 274 of 294 settled, mean 487.4 |
| common prefix at depth 20 | held | held |

Identical in every reported figure. Note for the record: the PR #26-era
text in SPEC §8a ("10 re-submissions, one epoch's full commitment set,
across 96 rollbacks") does not reproduce on current main under EITHER
mempool model — the shared-mempool binary at 56a9161 already reports 0
re-submissions and 628 rollbacks in this scenario, a drift from the
PR #71-era simulator changes, not from this change.

## Own-node recovery (issue #76 step 4b)

`netsim epochs=3 adv=0.3 mode=equivocate delay=6 seed=1` (per-node):
18 re-submissions, of which 2 were recovered by the submitting pool's
own node (its chain contained the carrying block, lost it in a
rollback, and its mempool re-queued its own pool's commitment); common
prefix at depth 20 held. A regression test pins this scenario.

## What did not change

Default honest / withhold / equivocate / grind / LAM runs at seed 0
match the SPEC §8a baselines under per-node mempools (0 re-submissions,
common prefix held; the coordinating equivocator at cross=200 still
violates depth-20 common prefix, 6,400 disagreeing slots). No security claim in
SPEC §8a moves: this change removes an idealisation from the model,
it does not strengthen or weaken any measured adversary result.
