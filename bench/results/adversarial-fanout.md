# Adversarial fanout peer selection (issue #113)

Measured 2026-12-09 on the Windows seat (i9-11900KF @ 3.50GHz, release
build) with the netsim binary of branch `hermes/adversarial-fanout-113`
(code commit 9a84a0c, rebased onto main e9ff648 — PR #111's relay-
suppression instrumentation landed mid-session; all twelve scenario
outputs re-ran byte-identical before and after the rebase). Every
scenario runs the PR #94 control (`fanout=2`, `fanout=3`) and the
adversarial selection mode (`fanoutadv=2`, `fanoutadv=3`) on the same
tree, same seeds, same configs — the control columns reproduce
`bench/results/partial-gossip.md` exactly (see the reproduction check
below).

Model: `fanoutadv=<f>` keeps the issue #90 bound — every gossip send
event (initial submission, relay re-send under `hops=`, rollback
re-gossip) reaches at most `f` eligible peers, sender and eclipsed node
excluded — but the recipients are chosen adversarially: the `f` peers
that minimise distinct new holders of the gossiped registration. Peers
whose mempool pending set already holds the registration's identity come
first (index order), remaining slots go to non-holders (index order).
The adversary picks WHICH peers, not HOW MANY: the send still delivers
to `min(f, eligible)` peers, so delivery counts are comparable with the
uniform control and the experiment isolates selection from suppression.
Selection consumes no random draws — it is a pure function of mempool
state — so runs are reproducible from seed and config alone.

Limitation (stated in the step-1 rule on issue #113 before coding):
"holder" means pending-set membership. A peer that already carries the
registration in a block (in flight or settled) is covered by the block
channel and is not distinguished from a non-holder by this rule — the
mempool exposes no in-flight identities and the change is scoped to
`src/bin/netsim.rs`. The rule is worst-case w.r.t. the gossip channel's
own state, not w.r.t. everything a node could know. There is still no
network topology: eligible peers are the fully connected mesh minus the
sender and the eclipsed node.

## Reproduction check (control vs PR #94)

`bench/results/partial-gossip.md`'s published figures reappear exactly
in the control columns of every scenario below: honest fanout=2 pool-1
deliveries 8 / total 74 / re-queues 1 by peers / [9, 18, 10] / chain
323 / 75 rollbacks; fanout=3 15 / 105 / 2 by peers; equivocate
fanout=2 8 / 104 / re-queues 1 / re-submissions 22 / [6, 9, 6] / chain
294 / 556 rollbacks / adversary 98 of 294; fanout=3 12 / 135 / 1 / 15.
The late scenario's scripted path (landed slot 1192, rolled back 1398,
re-submitted by node 0, 50 invalid epoch-2 blocks) is identical in all
eight runs.

## Honest baseline

`netsim pools=10 epochs=3 watch=1` (delay 2):

| figure | fanout=2 | fanout=3 | fanoutadv=2 | fanoutadv=3 |
| --- | --- | --- | --- | --- |
| gossip deliveries of pool 1 registrations to peers | 8 | 15 | 6 | 9 |
| total registration gossip deliveries scheduled | 74 | 105 | 66 | 99 |
| re-queues of pool 1 registrations | 0 own, 1 peer | 0 own, 2 peers | 0 own, 0 | 0 own, 0 |
| total re-submissions (all pools) | 7 | 5 | 3 | 3 |
| pool 1 blocks invalid for want of a registration | 0 | 0 | 0 | 0 |
| pool 1 blocks on the honest chain, by epoch | [9, 18, 10] | [9, 18, 10] | [9, 18, 10] | [9, 18, 10] |
| honest chain length / rollbacks | 323 / 75 (deepest 1) | 323 / 75 (deepest 1) | 323 / 75 (deepest 1) | 323 / 75 (deepest 1) |
| common prefix at depth 20 | held | held | held | held |

Every chain-level outcome is the uniform control's. What moves is
traffic, and it moves DOWN under adversarial selection: fewer new
holders means fewer nodes whose mempool held a registration when its
carrying block rolled back, so fewer re-queues fire (pool 1: 1 → 0 and
2 → 0), fewer re-submissions overall (7 → 3 and 5 → 3), and — because
each re-submission is one re-gossip send event — fewer total deliveries
(74 → 66 and 105 → 99). The delivery arithmetic closes exactly: the
drop is Δre-submissions × f in both columns (4 × 2 = 8, 2 × 3 = 6).
The delivery count is not a proxy for spread here: the adversary
concentrates gossip on holders, so the same bound buys less new
coverage per delivery than the uniform pick.

## Late re-submission (PR #56 scenario — control, not a stress)

`netsim pools=3 epochs=3 late=1:2 adv=0.3 seed=0` (delay 2):

| figure | fanout=2 | fanout=3 | fanoutadv=2 | fanoutadv=3 |
| --- | --- | --- | --- | --- |
| commitment landed | slot 1192, pool 0 | slot 1192, pool 0 | slot 1192, pool 0 | slot 1192, pool 0 |
| carrying block rolled back | slot 1398 | slot 1398 | slot 1398 | slot 1398 |
| total re-submissions | 1 (node 0) | 1 (node 0) | 1 (node 0) | 1 (node 0) |
| total gossip deliveries scheduled | 20 | 20 | 20 | 20 |
| pool 1 blocks in epoch 2 invalid | 50 | 50 | 50 | 50 |
| epoch-2 blocks on the honest chain | pool 1: 0, others: 37 | pool 1: 0, others: 37 | pool 1: 0, others: 37 | pool 1: 0, others: 37 |
| honest chain length / rollbacks | 204 / 6 (deepest 1) | 204 / 6 (deepest 1) | 204 / 6 (deepest 1) | 204 / 6 (deepest 1) |
| common prefix at depth 20 | held | held | held | held |

All eight runs are identical, as expected: at 3 pools there are only 2
peers, so neither bound bites (the issue's own note — this scenario is
the scripted-path control, and a fanout stress of the late path would
need 10 pools, where the deadline race stages differently; not measured
here).

## Equivocate recovery (PR #26/#76 scenario)

`netsim epochs=3 adv=0.3 mode=equivocate delay=6 seed=1 watch=1`
(10 pools; the seed where rollback re-queues fire):

| figure | fanout=2 | fanout=3 | fanoutadv=2 | fanoutadv=3 |
| --- | --- | --- | --- | --- |
| gossip deliveries of pool 1 registrations to peers | 8 | 12 | 14 | 15 |
| total registration gossip deliveries scheduled | 104 | 135 | 114 | 171 |
| re-queues of pool 1 registrations | 0 own, 1 peer | 0 own, 1 peer | 0 own, 4 peers | 0 own, 2 peers |
| total re-submissions (all pools) | 22 | 15 | 27 | 27 |
| re-submissions recovered by the submitting pool's own node | 5 | 2 | 5 | 3 |
| pool 1 blocks on the honest chain, by epoch | [6, 9, 6] | [6, 9, 6] | [6, 9, 6] | [6, 9, 6] |
| honest chain length / rollbacks | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) |
| equivocations / adversary share | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) |
| common prefix at depth 20 | held | held | held | held |

Every chain-level outcome is unchanged again. The recovery traffic moves
UP here, in the opposite direction from the honest scenario: adversarial
selection concentrates deliveries on holders, which changes WHO is
holding a registration when a carrying block rolls back, and with 556
rollbacks in this scenario that shifts re-queue counts materially —
pool 1's peer re-queues 1 → 4 (f=2) and 1 → 2 (f=3), total
re-submissions 22 → 27 and 15 → 27. The delivery arithmetic closes
again exactly: Δtotal = Δre-submissions × f (5 × 2 = 10, 12 × 3 = 36).
As in PR #94's own finding, the re-submission total is not monotone in
the bound (15 at fanout=3 uniform vs 27 at fanoutadv=3; 27 at both
adversarial bounds) — which nodes hold a registration when its carrying
block rolls back decides how many re-queues fire, and that is a
property of the recipient sets, not a trend. Reported as measured; no
claim is made that adversarial selection raises or lowers re-queue
counts in general.

## Verdict

Labelled **Measured** (this tree, these scenarios, these seeds): the
PR #94 recovery outcomes survive adversarial fanout selection at 2 and
3 in every scenario measured — no commitment that landed under uniform
gossip fails to land, no pool is starved (pool 1 forges [9, 18, 10] and
[6, 9, 6] on the honest chain in every run), common prefix at depth 20
holds throughout, and the chain length, rollback and equivocation-share
figures are identical to the uniform control in all twelve runs. What
adversarial selection changes is recovery traffic, in both directions
depending on the scenario: down in the honest run (fewer holders →
fewer re-queues → fewer deliveries), up in the equivocate-recovery run
(different holders at rollback time → more re-queues → more
deliveries). The block channel carries every registration regardless of
what gossip does — that is why no chain-level outcome moves — and the
gossip channel's thinning shows up only in re-queue and re-submission
counts.

Still idealised after this measurement: no network topology (eligible
peers are the mesh minus sender and eclipsed node), holder means
pending-set membership only (in-flight and settled knowledge is not
modelled as a recipient preference), gossip is single-hop by default
and relay forwarding is once per propagation, and every send still
arrives after the same delay.