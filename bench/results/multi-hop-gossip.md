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
chain outcome are identical at every h. Mechanism — **Measured**
(issue #102; counter table below): the relay's second generation
re-delivers the commitment into the rolling-back node's pending set
after pool 0's block consumed it at forge time, so the rollback scan
finds it already pending and does not re-queue (already-pending
0 → 1, landed 0 → 0 — the counters account for the whole loss,
remainder 0). At 3 pools there are only 2 peers, so this scenario is a
control for reach, not a stress — the same caveat as in
bench/results/partial-gossip.md.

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
mechanism as the late scenario at larger amplitude — **Measured**
(issue #102; counter table below): of the 17 lost re-submissions, 16
are suppressions-by-landing and 1 already-pending; remainder 0.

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

## Relay suppression counters (issue #102)

The re-submission collapses above (late 1 → 0 at h=2; equivocate
18 → 1 at h=3) were labelled Conjectured in the first measurement of
this file. Issue #102 instruments the rollback scan instead: every
rolled-back registration that is NOT re-queued is attributed to one
of three reasons inside `Mempool::rolled_back_detail` — landed on the
chain that replaced the block; already pending on the rolling-back
node; carrying block with no in-flight record on that node — and the
two relay-side candidate mechanisms are counted too: re-gossips fired
with every recipient already holding the registration, and relay
re-sends suppressed by the forward-once key within rollback re-gossip
propagations. The counters print only under `hops=`, so the default
report stays byte-identical; the control column carries none, and the
h=1 column is the control's own state (h=1 is byte-identical to the
control in both scenarios apart from the two conditional lines —
re-verified on this tree). Measured on branch
hermes/relay-suppression-102 @ d7d617a (rebased onto #101's head
349a137, which absorbed #103 two-pool eclipse and a main merge —
all eight scenario outputs re-run on the rebased tree are
byte-identical to the measurements below), same commands and seeds
as the tables above.

`netsim pools=3 epochs=3 late=1:2 adv=0.3 seed=0 watch=1 [hops=N]`:

| counter | control | h=1 | h=2 | h=3 |
| --- | --- | --- | --- | --- |
| re-submissions (all pools) | 1 | 1 | 0 | 0 |
| not re-queued: landed on the replacing chain | — | 0 | 0 | 0 |
| not re-queued: already pending on the rolling-back node | — | 0 | 1 | 1 |
| not re-queued: carrying block with no in-flight record | — | 174 | 174 | 174 |
| re-gossips fired with every recipient already holding | — | 1 | 0 | 0 |
| relay re-sends suppressed by the forward-once key in re-gossip propagations | — | 0 | 0 | 0 |

Loss at h=2 = 1 − 0 = 1; the deltas vs h=1 are already-pending +1,
landed +0, no-record +0 — the counters account for the whole loss,
remainder 0. The control's single re-queue (a peer re-broadcasting
pool 1's late commitment after pool 0's carrying block rolls back at
slot 1398) is suppressed because a relay re-send delivers the
commitment back into that node's pending set after its own block
consumed it at forge time; at h=1 no re-send ever fires and the node
re-queues.

`netsim epochs=3 adv=0.3 mode=equivocate delay=6 seed=1 watch=1 [hops=N]`:

| counter | control | h=1 | h=2 | h=3 |
| --- | --- | --- | --- | --- |
| re-submissions (all pools) | 18 | 18 | 18 | 1 |
| not re-queued: landed on the replacing chain | — | 12 | 12 | 28 |
| not re-queued: already pending on the rolling-back node | — | 0 | 0 | 1 |
| not re-queued: carrying block with no in-flight record | — | 612 | 612 | 612 |
| re-gossips fired with every recipient already holding | — | 18 | 18 | 1 |
| relay re-sends suppressed by the forward-once key in re-gossip propagations | — | 0 | 0 | 80 |

Loss at h=3 = 18 − 1 = 17; the deltas vs h=1 are landed +16,
already-pending +1, no-record +0 — exact, remainder 0. At h=2 nothing
moves (loss 0, deltas 0). The collapse threshold is h=3 here and h=2
in the late scenario because what matters is whether a relay
generation arrives before the scan, which depends on send time, delay
and rollback slot; per-registration delivery timing is not
instrumented, so the threshold itself stays an observation, not a
measurement.

Reading of the candidate mechanisms, all Measured on this tree:

- **Scan suppression (the packet's mechanism (a)) is the whole
  story.** Both sub-paths fire: landed dominates equivocate (16 of
  the 17 lost re-submissions — the relay's later generations reach
  more forgers, so more rolled-back registrations are already on the
  chain that replaced the block), already-pending dominates late
  (1 of 1 — the relay re-delivers the registration into the
  rolling-back node's pending after its own block consumed it). The
  attribution to the relay follows from the design: h=1 is
  byte-identical to the control, so every delta is relay-caused.
- **The forward-once key (mechanism (c)) is ruled out as the
  cause.** A rollback re-gossip mints a fresh propagation id and a
  fresh hop budget, so the key can never suppress the re-gossip's own
  send — it only bounds relay re-sends inside a propagation.
  Measured: 0 suppressions at h ≤ 2 in both scenarios (at h=1 no
  re-send ever fires; at h=2 re-sends fire but every node sees each
  copy once), and 80 at equivocate h=3 — all inside the single
  re-gossip that still fired (a 9-re-sender × 9-peer mesh produces
  duplicate arrivals at nodes that already re-sent for that
  propagation). Nothing correlates with the 17 lost re-submissions:
  the re-submission count is fixed at the scan, before any re-gossip
  fires.
- **The "every recipient already holds" condition is measured but
  is not the loss.** At equivocate h=1/h=2 all 18 re-gossips fired
  with every recipient already holding the registration — the
  control's re-gossip traffic was entirely redundant — yet
  re-submissions stayed 18. At late h=1 the single re-gossip had both
  peers holding already; at h ≥ 2 no re-gossip fires at all because
  the scan suppresses the re-queue first.
- **No-in-flight-record is structural, not part of the collapse.**
  612 (equivocate) / 174 (late) blocks fell off a node's chain with
  no in-flight record on that node at scan time — identical at every
  h, so zero contribution to the loss; those registrations were never
  re-queued by that node in the control either (the old `rolled_back`
  returned 0 for them; the counter only made the existing behaviour
  visible).

Regression pins hold in every run: chain length 204 / 294, rollbacks
6 (deepest 1) / 556 (deepest 2), common prefix at depth 20 held,
pool-1 blocks per epoch [42, 48, 0] / [6, 9, 6], adversary share 0 of
204 / 98 of 294 (33.3%), equivocations 110, invalid blocks 50 / 0,
delivery totals 20/54/72 and 432/4320/3069 — all exactly the figures
in the tables above. `cargo test --release` on this tree: 180 passed,
0 failed (the rebased base carries one extra test from #103).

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
rollback re-gossips). Labelled **Measured** (issue #102 counters,
table above): the re-queues are suppressed at the rollback scan — the
registration landed on the chain that replaced the block, or was
already pending on the rolling-back node after a relay re-delivery —
and the two paths account for every lost re-submission in both
scenarios (equivocate 16 + 1 = 17; late 1 = 1; remainders 0). The
forward-once key is ruled out: it never suppresses a re-gossip's own
send (a re-gossip mints a fresh propagation id), and its 80 measured
suppressions at equivocate h=3 are re-send traffic inside the single
re-gossip that still fired. Still idealised: recipients are uniform (no
topology, no adversarial peer selection), forwarding is once per
propagation (no epidemic re-forwarding), every hop still arrives after
the same `delay`, relay copies are deduped by mempool identity (no
fee- or nonce-based admission), and these runs use the default global
known-anchor model, so KES period anchors are not gossiped here (the
opt-in per-node anchor relay of issue #87 is not exercised by this
sweep).