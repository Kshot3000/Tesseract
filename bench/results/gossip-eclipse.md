# Gossip-layer eclipse (issue #79)

Measured 2026-12-09 on this VM (AMD EPYC 9D25, release build) with the
netsim binary of PR (branch builder/gossip-eclipse-79). Each scenario
runs twice with identical parameters and seed: a control run
(`watch=<pool>`, which attributes the eclipse counters to the pool
without cutting anything) and the eclipse run (`eclipse=<pool>`).

Model: `eclipse=<pool>` cuts that pool's node off from registration
gossip in both directions — it never gossips its submissions or
rollback re-queues to peers, and it drops all inbound registration
gossip. Block propagation is unaffected: a registration carried in a
block body still reaches every node with the block, and every node
that saw a block roll back re-queues its registrations independently
(issue #76). KES period anchors are not gossiped in this simulator at
all (a global known-anchor list is offered to every forger), so the
eclipse does not touch them.

## Honest baseline

`netsim pools=10 epochs=3` (delay 2), pool 1 watched/eclipsed:

| figure | control | eclipse=1 |
| --- | --- | --- |
| gossip deliveries of pool 1 registrations to peers | 27 | 0 |
| re-queues of pool 1 registrations | 0 | 1, by pool 1's own node only |
| pool 1 blocks invalid for want of a registration | 0 | 0 |
| pool 1 blocks on the honest chain, by epoch | [9, 18, 10] | [9, 18, 10] |
| honest chain length / rollbacks | 323 / 75 (deepest 1) | 323 / 75 (deepest 1) |
| common prefix at depth 20 | held | held |

The outcome is identical. The one figure that moved is the re-queue:
with gossip, pool 1's commitment is carried by many pools' blocks and
no rollback ever strands it; eclipsed, the only carriers are pool 1's
own blocks, one of those blocks rolled back in its own node's chain,
and its own mempool re-queued the registration — which then landed
from a later block of its own. An eclipsed pool that leads regularly
is not starved: its own blocks are a complete registration channel.

## Equivocate recovery scenario

`netsim epochs=3 adv=0.3 mode=equivocate delay=6 seed=1` (10 pools;
the seed where rollback re-queues fire, cf. bench/results/per-node-mempools.md):

| figure | control | eclipse=1 |
| --- | --- | --- |
| gossip deliveries of pool 1 registrations to peers | 45 | 0 |
| re-queues of pool 1 registrations | 2, both by peers | 2, both by pool 1's own node |
| total re-submissions (all pools) | 18 | 18 |
| re-submissions recovered by the submitting pool's own node (all pools) | 2 | 4 |
| pool 1 blocks on the honest chain, by epoch | [6, 9, 6] | [6, 9, 6] |
| honest chain length / rollbacks | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) |
| common prefix at depth 20 | held | held |

Recovery still works under eclipse, but its direction reverses: with
gossip, peers that held pool 1's carrying blocks re-queued its
registrations for it; eclipsed, the only node that can re-queue a
pool 1 registration is pool 1's own (its re-queues demonstrably reach
nobody — 0 gossip deliveries), and peers re-queue none of them. The
eclipsed pool recovers because its own node observes its own
rollbacks, not because the network helps it.

## Late scenario

`netsim pools=3 epochs=3 late=1:2 adv=0.3 seed=0` (withholder; the
PR #56 pin — pool 1 submits its epoch-2 commitment 10 slots before
rule 7.1's deadline, slot 1200):

| figure | control | eclipse=1 |
| --- | --- | --- |
| commitment landed | slot 1192, in a block forged by pool 0 (the withholder, which had received it by gossip) on its private fork | never |
| carrying block rolled back | slot 1398, after the window closed | — |
| re-queues of pool 1 registrations | 1, by node 0 | 0 (nothing was ever in flight) |
| gossip deliveries of pool 1 registrations to peers | 8 | 0 |
| pool 1 blocks in epoch 2 invalid | 50 | 50 |
| pool 1 blocks on the honest chain, by epoch | [42, 48, 0] | [42, 48, 0] |
| honest chain length / rollbacks | 204 / 6 (deepest 1) | 204 / 6 (deepest 1) |
| common prefix at depth 20 | held | held |

The chain outcome is the same starvation the `late=` scenario pins,
but the mechanism is one layer earlier and there is no recovery path
at all: eclipsed, the commitment sits only in pool 1's own mempool,
pool 1 leads no slot in the 10-slot window before the deadline, and
no other node ever holds the registration — so nothing carries it,
nothing can re-queue it, and pool 1's 50 epoch-2 blocks are invalid
for want of it, exactly the `miss=` outcome reached through the
gossip layer instead of through non-submission.

## What this does and does not show

In all three scenarios the eclipse changed no chain outcome — the
same blocks land on the honest chain and depth-20 common prefix holds
throughout. What it changes is who can carry and who can recover a
registration: gossip is redundant capacity in the honest and
equivocation scenarios (block bodies plus the pool's own blocks cover
it), and it is the whole channel in the late scenario, where the only
timely carrier was another pool's block. No claim that eclipse is
prevented or detected; peer selection itself is still uniform among
the non-eclipsed nodes, and one pool at a time is eclipsed.
