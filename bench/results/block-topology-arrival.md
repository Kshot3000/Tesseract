# Blocktopo arrival-delay and rollback-cause decomposition (issue #177)

Measured 2026-12-10, release build of branch hermes/blocktopo-arrival-177
based on d13690c; PR #170's figures were re-confirmed on 3e38712
before instrumenting (the intervening merge touched no netsim or
chain code). Scope: honest runs in this simulator under
this delay model — not a network measurement and not a Delta bound.
The counter definitions were checkpointed on the issue before coding
(claim comment, step-1 comment); this file reports only what the
instrumented runs printed. Registration gossip stays at its default
(`topo` absent) in every run, so the block channel is the only thing
the instrumentation observes. The instrumentation reschedules,
filters and reorders no delivery: with `blocktopo=` absent both
control reports are byte-identical to the same commands on the
pre-instrumentation tree (hand diff below), and the ring/rand reports
gain exactly one line each with every existing figure unchanged.

Instrumentation (checkpointed on the issue before coding):

- **Arrival delay** — for a block B delivered over the blocktopo
  channel (first hop from the forger, or a relayed copy), the arrival
  delay at node i = (the slot at which node i's store first holds B —
  the first `add_block` on a delivered copy returning any result other
  than `Duplicate`, parent-waiting time included) − B's forge slot.
  Recorded once per (node, block) pair. The forger's own forge-time
  store is not an arrival and is excluded. The delivery message now
  carries a `hop` field (first hop = 1; a relayed copy carries the hop
  of the copy its relaying node first accepted, +1), so delays are
  reported per hop bucket. Copies excluded from the delay statistics
  are counted separately: duplicates (already held), rejections
  (parent-state determined), and copies still queued at run end
  (parent never arrived at that node, or the slot never came due).
- **Rollback cause split** — the reported honest rollback total is
  the sum of `ChainStore::rollbacks` over honest nodes; that counter
  increments on four tip-switch paths (`add_validated`, `finalize`,
  `adopt_heaviest`, `adopt_genesis`). In these cells (no `fin=`/`peras=`
  flags, so no finalizations and no boosts; `adv=0`, so every node is
  honest) only the delivery path can fire: `finalize`/`adopt_heaviest`
  sit on the finality/boost paths, `adopt_genesis` is bootstrap-only
  and netsim never calls it, and the forger's own forge-time store
  always rolls back 0 blocks (`forge` sets prev = the view's tip and
  block_no = tip+1). Each recorded rollback event (a delivered block
  accepted as `Added::NewTip { rolled_back > 0 }`) is classified from
  simulator state at the switch, in this priority order (first match
  wins; classes are not independent):
  1. **tie-break** — the switch is an equal-weight slot tie-break win
     under `add_validated`'s rule, recomputed from public store state
     at the switch: weight(B) == weight(old tip), B's slot == old
     tip's slot, B's parent == old tip's parent, B's block_no + 1 ==
     old tip's height, and B's leader output < old tip's leader output.
  2. **stale-tip forge** — not tie-break, and B was forged on a tip
     already superseded at forge time: at the moment B's leader forged
     it (before the forger's own store takes B), the forger's tip
     height was strictly less than the maximum tip height over all
     nodes' stores at that same moment.
  3. **late arrival** — not tie-break, not stale-tip: B's chain is
     strictly heavier than the old tip's chain (the only possibility
     left for a non-tie-break switch — `add_validated` returns
     `SideBranch` at equal weight without a tie-break win), and B was
     forged on the then-frontier: the branch arrived at this node late
     and overtook it.
  4. **other** — residual: reported total − sum of buckets 1–3. A
     cause that cannot be separated from simulator state stays here
     and would be reported as Gap, not allocated.
- New counters and the new report line print only under a ring/rand
  `blocktopo=` (the same gate as the #162 topology line); the default
  and `mesh` reports stay byte-identical.

## PR #170 reproduction (pre-instrumentation, this tree)

The six cells of bench/results/block-topology.md re-run on
3e38712 before instrumenting: every figure matches the published
PR #170 numbers exactly — chain length 323/296/296 (seed 0) and
357/295/336 (seed 1), rollbacks 75/259/124 and 71/249/115, deepest
1/3/2 and 2/2/2, common prefix at depth 20 held in all six. These
outputs are the byte-diff baseline for the post-instrumentation runs.

## Arrival delay and cause split (post-instrumentation)

`netsim pools=10 epochs=3 adv=0 watch=1` (delay 2), plus `seed=0`/`seed=1`
and `blocktopo=ring:1` / `blocktopo=rand:3`. Controls: byte-identical
to the pre-instrumentation outputs (both seeds). The four topology
cells each gain exactly one report line; every existing figure in
those reports is unchanged (hand diff: +1 line, −0 lines per cell).

| figure | ring:1 seed=0 | rand:3 seed=0 | ring:1 seed=1 | rand:3 seed=1 |
| --- | --- | --- | --- | --- |
| first-accept arrivals | 3339 | 3123 | 3375 | 3487 |
| arrival delay mean / max (slots after the forge slot) | 6.6 / 11 | 5.0 / 9 | 6.6 / 11 | 4.3 / 7 |
| hop 1: arrivals, mean / max | 742, 3.0 / 3 | 987, 3.0 / 3 | 750, 3.0 / 3 | 1483, 3.0 / 3 |
| hop 2: arrivals, mean / max | 742, 5.0 / 5 | 1244, 5.0 / 5 | 750, 5.0 / 5 | 1691, 5.0 / 5 |
| hop 3+: arrivals, mean / max | 1855, 8.6 / 11 | 892, 7.2 / 9 | 1875, 8.6 / 11 | 313, 7.0 / 7 |
| copies not first-accepted: duplicates | 741 | 3470 | 750 | 7740 |
| rejected (missing anchor / other) | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 |
| still queued at run end | 1 | 0 | 0 | 15 |
| rollback total (store-reported) | 259 | 124 | 249 | 115 |
| cause: tie-break | 43 | 28 | 29 | 28 |
| cause: stale-tip forge | 7 | 0 | 11 | 1 |
| cause: late arrival | 209 | 96 | 209 | 86 |
| cause: other (residual) | 0 | 0 | 0 | 0 |
| split sums to the total | 43+7+209+0 = 259 | 28+0+96+0 = 124 | 29+11+209+0 = 249 | 28+1+86+0 = 115 |

Copy accounting closes exactly in every cell — scheduled copies
(#162 counters) equal first-acceptances plus duplicates plus the run-end
queue: ring:1 seed=0 742+3339 = 3339+741+1 = 4081; ring:1 seed=1
750+3375 = 3375+750+0 = 4125; rand:3 seed=0 987+5606 = 3123+3470+0 =
6593; rand:3 seed=1 1487+9755 = 3487+7740+15 = 11242.

## What moves, and what does not

Labelled **Measured** (this tree, these runs):

- Late arrivals are the dominant rollback cause in all four cells:
  209/259 (80.7%), 96/124 (77.4%), 209/249 (83.9%), 86/115 (74.8%).
  Tie-break wins are secondary: 43/259 (16.6%), 28/124 (22.6%),
  29/249 (11.6%), 28/115 (24.3%). Stale-tip forgeries are minor:
  7/259 (2.7%), 0/124, 11/249 (4.4%), 1/115 (0.9%).
- The residual bucket is 0 in every cell: no recorded rollback
  escaped classification, and the split sums to the store-reported
  total exactly (the residual is what defines it — see Gap below).
- Hop-1 copies are accepted on arrival in every cell (mean = max =
  1 + delay = 3 slots): parent-waiting never occurred on a direct
  publish here. Hop-2 copies likewise sit at their no-waiting floor
  in every cell (mean 5.0 = 1 + 2·delay, max 5). The hop 3+ bucket
  aggregates every longer path, so its maxima (11 ring, 9/7 rand)
  are consistent with no-waiting paths of 1 + k·delay slots but do
  not by themselves separate path length from parent-waiting inside
  the bucket.
- Duplicate copies scale with graph density: rand:3 (14/19 links)
  schedules far more redundant copies than ring:1 (10 links) — 3470
  and 7740 duplicates against 741/750, and at seed 1 the denser graph
  produces more duplicates (7740) than first-acceptances (3487).
  No general density law is claimed from four cells.
- The run-end queue is small (0–15 copies): copies whose parent never
  arrived at that node, or whose arrival slot never came due. The
  counter does not split the two reasons.
- The controls are untouched: with `blocktopo=` absent both control
  reports are byte-identical to the pre-instrumentation tree, and the
  ring/rand cells' existing figures (chain length, rollbacks, deepest,
  common prefix, settlement latency, delivery counters) are unchanged
  to the line — the instrumentation only adds one report line.

Labelled **Conjectured** (interpretation, consistent with every
figure above but not separately counter-proved): the rollback rise
under the topology-bound channel is primarily a propagation-speed
effect — the frontier moves faster than information reaches every
node, so heavier branches forged on the frontier overtake lagging
local tips when they finally arrive (late arrival), and the tie-break
rule resolves some equal-height sibling races. PR #170's Conjectured
stale-tip mechanism is real but minor in these cells: forgers forging
on tips already superseded account for 0–11 of 115–259 rollback
events. Whether this ordering holds at other densities, delays or
with an adversary is not measured here.

Labelled **Gap**: the split is exhaustive by construction (bucket 4
is the residual), so "other = 0" says no event escaped classification
in these cells — it is not a general proof that every rollback in
every configuration has one of these three causes. Only these four
cells are decomposed: `adv>0` remains unmodelled by the flag (exit 2,
as in #162), the finality/Peras rollback paths (`fin=`/`peras=`) are
not exercised here (their tip switches would land in the residual if
they fired unclassified), and the arrival statistics cover the
blocktopo channel only. Queued copies are not split by reason
(parent-missing vs slot-never-due) nor by hop. The hop field records
topological relays, not link delays; a copy's `at` slot already
carries the schedule. The stale-tip frontier snapshot is taken in
the simulator's sequential leader loop, so in a multi-leader slot an
earlier leader's own forge-time store can make a later leader read
as behind the frontier; that ordering effect is not separated.

## Verdict

Labelled **Measured**: the arrival-delay and rollback-cause split
described above is instrumented in netsim, printed only under a
ring/rand `blocktopo=`, byte-identical elsewhere, and the four cells
above are its observed output: late arrivals dominate the rollback
cause split (74.8–83.9%), tie-breaks are secondary (11.6–24.3%),
stale-tip forgeries are minor (0–4.4%), the residual is 0 in every
cell, and the split sums to the store-reported rollback total exactly
in every cell. No security claim beyond these observed figures.