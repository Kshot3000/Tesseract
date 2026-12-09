# KES period-anchor eclipse (issue #87)

Measured 2026-12-09 on the Hermes seat's Windows host (i9-11900KF, release
build) with the netsim binary of branch `hermes/anchor-eclipse-87`. The
simulation is deterministic in its seed: every run below was repeated once
on the same head and reproduced byte-identically. Each scenario runs three
ways: the default global model (`anchors=global` — the original behaviour,
one global known-anchor list offered to every forger), the relay control
(`anchors=relay watch=1` — per-node anchor delivery, nothing cut), and the
eclipse run (`aeclipse=1` — pool 1's period anchors never leave its own
node through gossip; registration and block gossip untouched).

Model: under `anchors=relay` each pool's next-period anchor enters its own
node's mempool at the period boundary and gossips to peers through the
registration path (arriving after `delay` slots); a forger carries only the
anchors its own node holds that its branch lacks. `aeclipse=<pool>` cuts
that pool's anchors from leaving its own node — neither its period-boundary
submissions nor its own rollback re-queues are gossiped out — while its
blocks still carry them and every other gossip path is untouched. The cut
applies only to the eclipsed pool's own node's gossip: a peer that learned
an anchor from a block body can still re-queue and re-gossip it after its
own rollbacks.

## Control equivalence

The relay control reproduces the global model's chain outcomes in all three
scenarios. In the honest baseline every chain-stat line is byte-identical
(361 blocks forged, 323 on the honest chain, 75 rollbacks deepest 1, common
prefix held, settlement 303/323 mean 450.2 median 455 max 602, pool 1
[9, 18, 10] per epoch). In the equivocate and late scenarios the chain
length, rollbacks, common prefix, settlement latency and the watched
pool's per-epoch blocks are identical; intermediate counters differ, which
the model predicts: per-node delivery with a gossip delay changes which
blocks carry which anchors, so branch-local registration dynamics shift.
Observed differences (global vs relay control): equivocate — registrations
re-submitted after rollbacks 18 vs 30; late — blocks forged 334 vs 325,
re-submissions 1 vs 4, the late commitment's carrying block rolled back at
slot 1398 vs 1369, invalid blocks 50 vs 59, adversary segments abandoned
18 vs 19. The `anchors=global` default is the unchanged original code path.

## Honest baseline

`netsim pools=10 epochs=3 kes=anchored` (delay 2, seed 0), pool 1 watched/eclipsed:

| figure | global control | relay control | eclipse=1 |
| --- | --- | --- | --- |
| gossip deliveries of pool 1 period anchors to peers | none (global list) | 216 | 0 |
| re-queues of pool 1 anchors (own node / peers) | — | 0 / 0 | 0 / 0 |
| headers rejected for a missing anchor on delivery | — | 0 | 0 |
| pool 1 blocks invalid for want of a registration (never published) | — | 0 | 36 |
| pool 1 blocks on the honest chain, by epoch | [9, 18, 10] | [9, 18, 10] | [2, 0, 0] |
| blocks forged (all pools) | 361 | 361 | 320 |
| honest chain length / rollbacks | 323 / 75 (deepest 1) | 323 / 75 (deepest 1) | 290 / 83 (deepest 2) |
| common prefix at depth 20 | held | held | held |
| settlement latency at depth 20 | 303/323, mean 450.2, median 455, max 602 | identical | 270/290, mean 499.5, median 504, max 702 |

The eclipse starves pool 1: it forges only its first two slots' blocks
before the first period boundary strands its anchor, and every header it
forges after that is invalid for want of its own anchor and never published
(36 counted at the forger's pre-publication validity check). Common prefix
at depth 20 still holds — the starvation is of one pool's inclusion, not of
chain agreement.

## Equivocate recovery scenario

`netsim pools=10 epochs=3 kes=anchored adv=0.3 mode=equivocate delay=6 seed=1`
(the PR #85 scenario; delay 6, seed 1 — the seed where rollback re-queues fire):

| figure | global control | relay control | eclipse=1 |
| --- | --- | --- | --- |
| gossip deliveries of pool 1 period anchors to peers | none (global list) | 225 | 0 |
| re-queues of pool 1 anchors (own node / peers) | — | 1 / 0 | 0 / 0 |
| headers rejected for a missing anchor on delivery | — | 0 | 0 |
| pool 1 blocks invalid for want of a registration (never published) | — | 0 | 30 |
| pool 1 blocks on the honest chain, by epoch | [6, 9, 6] | [6, 9, 6] | [1, 0, 0] |
| honest chain length / rollbacks | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) | 283 / 602 (deepest 2) |
| common prefix at depth 20 | held | held | held |
| equivocations | 110 | 110 | 123 |
| adversary blocks in the honest chain | 98 of 294 (33.3%, stake 30%) | 98 of 294 (33.3%) | 110 of 283 (38.9%) |
| registrations re-submitted after rollbacks (all pools) | 18 | 30 | 20 |

Same starvation as the honest baseline, and one measured consequence worth
naming: with pool 1 absent from the honest chain, the equivocating
adversary's blocks are 38.9% of it instead of 33.3% — the eclipse degrades
the eclipsed pool's stake inclusion, which mechanically raises the
adversary's share of what remains. Common prefix at depth 20 still holds.
Recovery of the pool's *registrations* is irrelevant here: its anchors
never leave its node (0 deliveries, 0 re-queues by anyone), so its headers
cannot validate from the first stranded period on.

## Late scenario

`netsim pools=3 epochs=3 kes=anchored late=1:2 adv=0.3 seed=0` (the PR #56
pin — pool 1 submits its epoch-2 commitment 10 slots before rule 7.1's
deadline; 3 pools, so pool 1 leads roughly a third of the slots):

| figure | global control | relay control | eclipse=1 |
| --- | --- | --- | --- |
| gossip deliveries of pool 1 period anchors to peers | none (global list) | 50 | 4 |
| re-queues of pool 1 anchors (own node / peers) | — | 0 / 1 | 0 / 2 |
| headers rejected for a missing anchor on delivery | — | 0 | 0 |
| pool 1 blocks in epoch 2 invalid for want of the commitment | 50 | 50 | 50 |
| pool 1 blocks on the honest chain, by epoch | [42, 48, 0] | [42, 48, 0] | [42, 48, 0] |
| honest chain length / rollbacks | 204 / 6 (deepest 1) | 204 / 6 (deepest 1) | 204 / 6 (deepest 1) |
| common prefix at depth 20 | held | held | held |
| settlement latency at depth 20 | 184/204, mean 663.7, median 580, max 1240 | identical | identical |
| adversary blocks in the honest chain | 0 of 204 (0.0%, stake 30%) | 0 of 204 | 0 of 204 |

The chain outcome is unchanged — every outcome figure matches the relay
control. The eclipse cut pool 1's anchor gossip (50 deliveries become 4) but
the anchors kept circulating anyway: pool 1's own blocks carry them (block
propagation is untouched), peers that adopt those blocks record them, and
when such a block rolls back on a peer's chain the peer re-queues and
re-gossips the anchor — the cut applies only to the eclipsed pool's own
node's gossip. With three pools, pool 1 leads enough slots that its
block-body carriers keep the bootstrap alive. The epoch-2 zero is the
late-commitment starvation this scenario pins (identical in both runs), not
the anchor eclipse.

## Mechanism (why the cut bites where it does)

A header is validated against the branch state *before* the carrying
block's own registrations apply (SPEC §7b, §12; the header-first rule). A
period's anchor can therefore only enter a branch state via a block forged
*before* that period begins. Under `aeclipse` the eclipsed pool's anchor
exists on no other node's mempool, so only its own blocks can carry it —
and its own blocks are publishable only while its current-period headers
validate. Once the honest branch loses the pool's only carrier (a rollback
strips the anchor from the state; the pool's re-queues are cut and no peer
ever held the anchor to re-queue it), every header the pool forges fails
the pre-publication check and is never published, so no block can ever
carry the anchor again — the lockout is self-sustaining across every
following period. That is the [2, 0, 0] and [1, 0, 0] above, measured over
the remaining two epochs with no recovery observed. In the late scenario
the pool's block density keeps carriers landing and the peer re-queue path
(uncut) supplies redundancy, so no lockout forms.

`headers rejected for a missing anchor on delivery: 0` in every run is
itself a measurement: under `aeclipse` the invalid blocks are caught by the
forger's own pre-publication validity check (counted as invalid, never
published), so no peer ever has to reject one. The counter exists for the
general relay case, where a header can arrive on a branch that never
carried the anchor its period half needs.

## What this does and does not show

The anchor path is no longer an unmodelled idealisation of SPEC §12: a
single pool's anchor gossip cut starves that pool in the honest and
equivocate scenarios (structural lockout through the header-first rule),
and changes no chain outcome in the late scenario, where the pool's own
blocks plus peers' uncut re-queues keep its anchors circulating. No claim
that the eclipse is prevented or detected. Peer selection is still uniform
among the non-eclipsed nodes and one pool at a time is eclipsed. The relay
model is itself a new idealisation: anchors ride the registration gossip
path with the same uniform delay, no separate anchor channel, no
prioritisation. The global model remains the default and the control.