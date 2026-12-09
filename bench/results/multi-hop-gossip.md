# Multi-hop registration gossip relay (issue #95)

Measured 2026-12-09 on the Hermes seat's Windows host (i9-11900KF @
3.50GHz, release build), netsim binary of branch
hermes/multi-hop-gossip-95 @ 592a971 — rebased onto origin/main
8459bf2 (merges of #87 anchor relay and #93 pending pressure) and
re-verified there: all 16 runs reproduce every figure below exactly,
and the h=1 report stays byte-identical to the control in all four
scenarios. (The original measurement was @ 6fb7263, fresh off
origin/main a4c0f93, before those merges.) Every scenario runs with
`hops` absent (the control, today's single-hop model), at `hops=1`,
`hops=2` and `hops=3` on the same tree, same seeds; the control column
is measured here, not copied from older bench files.

Model: `hops=<h>` replaces the single-hop registration gossip with a
relay. The originating send — an epoch-boundary submission or a
rollback re-gossip — is hop 1, reaching each recipient `delay` slots
after the send. A recipient of a hop-k delivery with k < h re-sends
the registration, arriving `delay` slots later at its own peers (hop
k+1); a registration advances one hop per delay step and dies after h
send events. A node re-sends a registration it did not originate at
most once per propagation — the first time it receives a copy in
flight — keyed on (forwarding node, mempool registration identity,
propagation id); a rollback re-gossip starts a fresh propagation with
a fresh hop budget. Relay sends take the same recipient rule as
originating sends, so `fanout=<f>` bounds them too and `eclipse=<pool>`
still cuts both directions: the eclipsed node is never a recipient and
never relays. With `hops` absent, or `h` = 1, no re-send ever fires and
the run is the single-hop model; a regression test pins the full report
as byte-identical to the control run apart from the conditional relay
line (also for `hops` large enough to cover the network — in a fully
connected mesh the relay copies are duplicates the mempool dedupes).

Delivery arithmetic, honest baseline (10 pools, 3 epochs, 30
submissions, no re-gossip): h=1 → 9 deliveries per propagation (270
total); h=2 → 90 (9 direct + 9 first-hop recipients × 9; 2700 total);
h=3 → 99 (the originating node, receiving its own registration in
flight for the first time, relays once: +9; 2970 total); h=4 → 2970,
identical — the per-node forward-once rule caps a propagation at
(10 forwarders × 9 + 9) = 99 deliveries in a 10-node mesh, so h ≥ 3 is
the ceiling. Every figure below matches this arithmetic exactly.

## Honest baseline

`netsim pools=10 epochs=3 adv=0 seed=0 watch=1` (delay 2):

| figure | control | h=1 | h=2 | h=3 |
| --- | --- | --- | --- | --- |
| gossip deliveries of pool 1 registrations to peers | 27 | 27 | 270 | 297 |
| total registration gossip deliveries scheduled | — (not printed) | 270 | 2700 | 2970 |
| re-submissions (all pools) | 0 | 0 | 0 | 0 |
| re-queues of pool 1 registrations | 0 | 0 | 0 | 0 |
| pool 1 blocks invalid for want of a registration | 0 | 0 | 0 | 0 |
| pool 1 blocks on the honest chain, by epoch | [9, 18, 10] | [9, 18, 10] | [9, 18, 10] | [9, 18, 10] |
| honest chain length / rollbacks | 323 / 75 (deepest 1) | 323 / 75 (deepest 1) | 323 / 75 (deepest 1) | 323 / 75 (deepest 1) |
| common prefix at depth 20 | held | held | held | held |

No outcome figure moves at any h; only the traffic does. This is the
byte-identical case: in a fully connected mesh the relay copies are
duplicates the mempool dedupes, and the chain never needed them.

## Late re-submission (PR #56 scenario)

`netsim pools=3 epochs=3 late=1:2 adv=0.3 seed=0 watch=1` (delay 2):

| figure | control | h=1 | h=2 | h=3 |
| --- | --- | --- | --- | --- |
| gossip deliveries of pool 1 registrations to peers | 8 | 8 | 18 | 24 |
| total registration gossip deliveries scheduled | — (not printed) | 20 | 54 | 72 |
| total re-submissions (all pools) | 1 | 1 | 0 | 0 |
| re-queues of pool 1 registrations | 0 own, 1 by a peer | 0 own, 1 by a peer | 0, 0 | 0, 0 |
| pool 1 blocks in epoch 2 invalid | 50 | 50 | 50 | 50 |
| pool 1 blocks on the honest chain, by epoch | [42, 48, 0] | [42, 48, 0] | [42, 48, 0] | [42, 48, 0] |
| honest chain length / rollbacks | 204 / 6 (deepest 1) | 204 / 6 (deepest 1) | 204 / 6 (deepest 1) | 204 / 6 (deepest 1) |
| adversary share of the honest chain | 0 of 204 | 0 of 204 | 0 of 204 | 0 of 204 |
| common prefix at depth 20 | held | held | held | held |

Smallest h where any figure changes: **h=2**, where the re-submission
(1 → 0) and with it the peer's re-queue of pool 1's registration
disappear. The scripted path is untouched — the commitment still lands
in pool 0's carrying block (slot 1192, rolled back at slot 1398 per
bench/results/partial-gossip.md), the epoch-2 invalid blocks and the
chain outcome are identical at every h. Conjectured mechanism (not
instrumented — labelled as such): the re-queue fires only when the
rolled-back block's registration did not land on the chain that
replaced it; relay raises the number of nodes holding the registration
at rollback time, so the re-queue is no longer needed. At 3 pools there
are only 2 peers, so this scenario is a control for reach, not a
stress — the same caveat as in bench/results/partial-gossip.md.

## Equivocate recovery (PR #26/#76 scenario)

`netsim epochs=3 adv=0.3 mode=equivocate delay=6 seed=1 watch=1`
(10 pools; the seed where rollback re-queues fire):

| figure | control | h=1 | h=2 | h=3 |
| --- | --- | --- | --- | --- |
| gossip deliveries of pool 1 registrations to peers | 45 | 45 | 450 | 297 |
| total registration gossip deliveries scheduled | — (not printed) | 432 | 4320 | 3069 |
| total re-submissions (all pools) | 18 | 18 | 18 | 1 |
| re-submissions recovered by the submitting pool's own node | 2 | 2 | 2 | 0 |
| re-queues of pool 1 registrations | 0 own, 2 by peers | 0 own, 2 by peers | 0 own, 2 by peers | 0, 0 |
| pool 1 blocks on the honest chain, by epoch | [6, 9, 6] | [6, 9, 6] | [6, 9, 6] | [6, 9, 6] |
| honest chain length / rollbacks | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) |
| equivocations / adversary share | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) |
| common prefix at depth 20 | held | held | held | held |

Smallest h where any figure changes: **h=3**, where the re-submissions
collapse 18 → 1 (and pool 1's two peer re-queues with them). The chain
outcome — length, rollbacks, equivocations, adversary share, common
prefix — is identical at every h. The delivery totals are not monotone
in h (4320 at h=2 vs 3069 at h=3) and the reason is the re-submission
collapse itself: a rollback re-gossip is a propagation, so fewer
re-queues mean fewer propagations. Exactly: h=2 runs 30 submissions +
18 re-gossips = 48 propagations × 90 = 4320; h=3 runs 30 + 1 = 31 × 99
= 3069. Pool 1's deliveries follow the same split (450 = 3 × 90
submissions + 2 × 90 re-gossips at h=2; 297 = 3 × 99 at h=3). Same
conjectured mechanism as the late scenario, at larger amplitude.

## Eclipse under fanout (PR #94 configuration)

`netsim epochs=3 adv=0.3 mode=equivocate delay=6 seed=1 eclipse=1
fanout=2 watch=1`:

| figure | control | h=1 | h=2 | h=3 |
| --- | --- | --- | --- | --- |
| gossip deliveries of pool 1 registrations to peers | 0 | 0 | 0 | 0 |
| total registration gossip deliveries scheduled | 126 | 126 | 210 | 404 |
| total re-submissions (all pools) | 41 | 41 | 10 | 9 |
| re-submissions recovered by the submitting pool's own node | 8 | 8 | 5 | 4 |
| re-queues of pool 1 registrations | 2 by its own node, 0 by peers | 2 own, 0 | 2 own, 0 | 2 own, 0 |
| pool 1 blocks invalid for want of a registration | 0 | 0 | 0 | 0 |
| pool 1 blocks on the honest chain, by epoch | [6, 9, 6] | [6, 9, 6] | [6, 9, 6] | [6, 9, 6] |
| honest chain length / rollbacks | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) |
| equivocations / adversary share | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) |
| common prefix at depth 20 | held | held | held | held |

The eclipse cut composes with the relay exactly: pool 1's figures are
its eclipse-only figures at every h — 0 gossip deliveries, both
re-queues by its own node, 0 by peers, 0 invalid blocks — because relay
sends take the same recipient rule as originating sends (the eclipsed
node is excluded from recipient sets before fanout or the hop budget
apply, and never relays). This is the scenario where the relay changes
reach rather than traffic: under `fanout=2` the originating send reaches
2 of 9 peers, and the re-queue load it leaves behind (41 re-submissions
vs 18 in the unbounded control — the fanout cost measured in
bench/results/partial-gossip.md) falls to 10 at h=2 and 9 at h=3 as
relay generations 2–3 spread the registrations to nodes the direct send
missed. Chain outcomes are unchanged. Smallest h where any figure
changes: **h=2**.

## Verdict

Labelled **Measured** (this tree, these scenarios): the relay preserves
every chain-level outcome in all four scenarios at h = 1, 2, 3 — chain
length, common prefix at depth 20, pool-1 blocks per epoch, invalid
forgeries, rollbacks, settlement, equivocations, adversary share. The
smallest h at which any reported figure changes: late — h=2 (the
re-submission 1 → 0); equivocate — h=3 (18 → 1); eclipse+fanout=2 —
h=2 (41 → 10); honest baseline — no change at any h (deliveries only).
The delivery arithmetic matches the model exactly in every scenario
(forward-once per node per propagation; 99-delivery ceiling per
propagation in a 10-node mesh; propagations = submissions +
rollback re-gossips). Labelled **Conjectured** (not instrumented):
why the re-queues are suppressed — relay raises the number of nodes
holding a registration when its carrying block rolls back, and a
re-queue fires only when the registration did not land on the chain
that replaced the block. Still idealised: recipients are uniform (no
topology, no adversarial peer selection), forwarding is once per
propagation (no epidemic re-forwarding), every hop still arrives after
the same `delay`, relay copies are deduped by mempool identity (no
fee- or nonce-based admission), and these runs use the default global
known-anchor model, so KES period anchors are not gossiped here (the
opt-in per-node anchor relay of issue #87 is not exercised by this
sweep).