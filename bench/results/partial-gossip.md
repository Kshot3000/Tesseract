# Partial gossip fanout (issue #90)

Measured 2026-12-09 on this VM (AMD EPYC 9D25, release build) with the
netsim binary of this PR (branch builder/partial-gossip-90). Every
scenario runs unbounded (no `fanout` flag) and at `fanout=2` and
`fanout=3` on the same tree, same seeds; the unbounded column is
measured here, not copied from the older bench files (the equivocate
scenario's rollback count, for example, is 556 on this tree where
bench/results/gossip-eclipse.md's tree reported a different total —
the chain length, re-submission count and adversary share agree).

Model: `fanout=<f>` bounds one gossip send event — an initial
submission (`submit_reg`) or a rollback re-gossip — to at most `f`
peers instead of every peer. Recipients are picked deterministically
from the run seed (a splitmix64 stream seeded from the run nonce,
partial Fisher–Yates), so the same seed and arguments reach the same
peers every run. A peer not reached by gossip can still learn a
registration from a block body that carries it; gossip is one of two
channels, and this measurement is about what happens when the gossip
channel gets thin. With `fanout` absent, or `f` at least the peer
count, the send takes the original all-peers path in the original
order — a regression test pins the full report as byte-identical to
the unbounded run apart from the fanout report line itself.

## Honest baseline

`netsim pools=10 epochs=3 watch=1` (delay 2):

| figure | unbounded | fanout=2 | fanout=3 |
| --- | --- | --- | --- |
| gossip deliveries of pool 1 registrations to peers | 27 | 8 | 15 |
| total registration gossip deliveries scheduled | — (not printed) | 74 | 105 |
| re-queues of pool 1 registrations | 0 | 1, by a peer | 2, by peers |
| pool 1 blocks invalid for want of a registration | 0 | 0 | 0 |
| pool 1 blocks on the honest chain, by epoch | [9, 18, 10] | [9, 18, 10] | [9, 18, 10] |
| honest chain length / rollbacks | 323 / 75 (deepest 1) | 323 / 75 (deepest 1) | 323 / 75 (deepest 1) |
| common prefix at depth 20 | held | held | held |

Outcome identical; only the traffic moved. The re-queues that appear
under fanout are the mirror image of the eclipse finding
(bench/results/gossip-eclipse.md): with fewer holders of a
registration, a rollback of its carrying block is more likely to leave
some node's mempool needing the re-queue path — recovery still
happens, it just goes through re-queue instead of prior possession.

## Late re-submission (PR #56 scenario)

`netsim pools=3 epochs=3 late=1:2 adv=0.3 seed=0` (delay 2):

| figure | unbounded | fanout=2 | fanout=3 |
| --- | --- | --- | --- |
| commitment landed | slot 1192, block forged by pool 0 | slot 1192, pool 0 | slot 1192, pool 0 |
| carrying block rolled back | slot 1398 | slot 1398 | slot 1398 |
| total re-submissions | 1 (by node 0) | 1 (by node 0) | 1 (by node 0) |
| pool 1 blocks in epoch 2 invalid | 50 | 50 | 50 |
| epoch-2 blocks on the honest chain | pool 1: 0, others: 37 | pool 1: 0, others: 37 | pool 1: 0, others: 37 |
| honest chain length / rollbacks | 204 / 6 (deepest 1) | 204 / 6 (deepest 1) | 204 / 6 (deepest 1) |
| common prefix at depth 20 | held | held | held |

Stated plainly: at 3 pools there are only 2 peers, so fanout 2 and 3
cannot bite — this scenario is a control, not a stress. Its value is
that the scripted path (another pool's block carrying the commitment
because gossip delivered it there in time) is exactly the path the
eclipse cut in PR #85; bounded fanout at this pool count leaves it
intact by construction. A fanout stress of the late path would need
the same scenario at 10 pools, where the deadline race is staged
differently; not measured here.

## Equivocate recovery (PR #26/#76 scenario)

`netsim epochs=3 adv=0.3 mode=equivocate delay=6 seed=1 watch=1`
(10 pools; the seed where rollback re-queues fire):

| figure | unbounded | fanout=2 | fanout=3 |
| --- | --- | --- | --- |
| gossip deliveries of pool 1 registrations to peers | 45 | 8 | 12 |
| total registration gossip deliveries scheduled | — (not printed) | 104 | 135 |
| re-queues of pool 1 registrations | 2, both by peers | 1, by a peer | 1, by a peer |
| total re-submissions (all pools) | 18 | 22 | 15 |
| re-submissions recovered by the submitting pool's own node | 2 | 5 | 2 |
| pool 1 blocks on the honest chain, by epoch | [6, 9, 6] | [6, 9, 6] | [6, 9, 6] |
| honest chain length / rollbacks | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) |
| equivocations / adversary share | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) |
| common prefix at depth 20 | held | held | held |

Every outcome figure is unchanged. The re-submission total is not
monotone in the fanout (18 → 22 → 15): which nodes hold a
registration when its carrying block rolls back decides how many
re-queues fire, and that is a property of the particular recipient
sets the seed picks, not a trend. Reported as measured; no claim is
made that thinner gossip raises or lowers re-queue counts in
general.

## Eclipse under fanout

`netsim epochs=3 adv=0.3 mode=equivocate delay=6 seed=1 eclipse=1
fanout=2`: pool 1's figures are exactly its eclipse-only figures from
PR #85 — 0 gossip deliveries, 2 re-queues both by its own node, 0
invalid blocks, [6, 9, 6] on the honest chain, chain 294, common
prefix held. The fanout bound and the eclipse cut compose: the
eclipsed node is excluded from recipient sets before the bound
applies. (Total re-submissions across all pools rise to 41 here vs
18 in the unbounded control, because the bound applies to every
pool's gossip, not just the eclipsed pool's — the same recipient-set
effect as above, at larger amplitude.)

## Verdict

Labelled **Measured** (this tree, these scenarios): the PR
#26/#56/#85 recovery outcomes survive bounded fanout at 2 and 3 in
every scenario measured — no commitment that landed under unbounded
gossip fails to land, no pool is starved, common prefix holds
throughout. What bounded fanout changes is the recovery *traffic*:
deliveries fall roughly in proportion to the bound, and re-queue
counts shift in either direction depending on the recipient sets.
Still idealised: recipients are chosen uniformly by the seeded
stream (no topology, no adversarial peer selection), gossip is
single-hop (a recipient never re-forwards a submission it received —
re-gossip happens only on rollback), and every send still arrives
after the same `delay`.
