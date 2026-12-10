# Adversarial fanout with full local knowledge (issue #124)

Measured 2026-12-09 on this VM (AMD EPYC 9D25, release build) with
the netsim binary of this PR (branch `builder/fanout-knowledge-124`,
off main ea79ce2). Every scenario runs three ways on the same tree,
same seeds, same configs: uniform selection (`fanout=`), the
pending-only adversary (`fanoutadv=`, PR #116) and the full-knowledge
adversary (`fanoutknow=`, this packet). The uniform and pending-only
columns reproduce `bench/results/adversarial-fanout.md`'s published
figures exactly on this tree (verified before coding — see the
reproduction check below), so the new column is read against
baselines measured here, not copied.

Model: `fanoutknow=<f>` keeps the issue #90 bound — every gossip send
event (initial submission, relay re-send under `hops=`, rollback
re-gossip) reaches `min(f, eligible)` peers, sender and eclipsed node
excluded — but the adversary ranks every eligible peer by everything
its local view knows about the gossiped registration, least new
coverage first:

0. **settled** — a block on the peer's own chain already carries the
   registration identity;
1. **in-flight** — an undelivered gossip copy of the identity is
   already queued for that peer (at a relay re-send the in-flight
   set is the queue snapshot from the start of the slot's delivery
   phase, so copies landing in the same slot count as in flight);
2. **pending** — the peer's mempool pending set holds the identity
   (exactly the `fanoutadv=` class);
3. **fresh** — none of the above.

Index order inside each class; selection is a pure function of
simulator state and consumes no random draws, so runs are
reproducible from seed and config alone. The adversary still picks
WHICH peers, not HOW MANY.

## Reproduction check (controls vs PR #116)

`bench/results/adversarial-fanout.md`'s published figures reappear
exactly in the control columns of every scenario below: honest
fanout=2 pool-1 deliveries 8 / total 74 / re-submissions 7;
fanout=3 15 / 105 / 5; fanoutadv=2 6 / 66 / 3; fanoutadv=3 9 / 99 / 3;
equivocate fanout=2 8 / 104 / 22; fanout=3 12 / 135 / 15;
fanoutadv=2 14 / 114 / 27 (4 peer re-queues); fanoutadv=3 15 / 171 /
27. The late scenario's scripted path (landed slot 1192, rolled back
1398, re-submitted by node 0, 50 invalid epoch-2 blocks) is identical
in all runs. After the refactor behind this packet, spot-checked
`fanout=` and `fanoutadv=` reports are byte-identical to the
pre-change binary's.

## Honest baseline

`netsim pools=10 epochs=3 watch=1` (delay 2):

| figure | fanout=2 | fanout=3 | fanoutadv=2 | fanoutadv=3 | fanoutknow=2 | fanoutknow=3 |
| --- | --- | --- | --- | --- | --- | --- |
| gossip deliveries of pool 1 registrations to peers | 8 | 15 | 6 | 9 | 6 | 9 |
| total registration gossip deliveries scheduled | 74 | 105 | 66 | 99 | 66 | 99 |
| re-queues of pool 1 registrations | 0 own, 1 peer | 0 own, 2 peers | 0 own, 0 | 0 own, 0 | 0 own, 0 | 0 own, 0 |
| total re-submissions (all pools) | 7 | 5 | 3 | 3 | 3 | 3 |
| pool 1 blocks on the honest chain, by epoch | [9, 18, 10] | [9, 18, 10] | [9, 18, 10] | [9, 18, 10] | [9, 18, 10] | [9, 18, 10] |
| honest chain length / rollbacks | 323 / 75 (deepest 1) | 323 / 75 (deepest 1) | 323 / 75 (deepest 1) | 323 / 75 (deepest 1) | 323 / 75 (deepest 1) | 323 / 75 (deepest 1) |
| common prefix at depth 20 | held | held | held | held | held | held |

The full-knowledge column is the pending-only column, figure for
figure — in fact the full reports are byte-identical apart from the
fanout rule line, here and in every scenario below.

## Late re-submission (PR #56 scenario — control, not a stress)

`netsim pools=3 epochs=3 late=1:2 adv=0.3 seed=0` (delay 2): all six
columns are identical, as in PR #116 — commitment landed slot 1192
(pool 0's block), carrying block rolled back slot 1398, 1
re-submission (node 0), 20 total deliveries, 50 invalid epoch-2
blocks, epoch-2 honest chain pool 1: 0 / others: 37, chain 204 / 6
rollbacks, common prefix at depth 20 held. At 3 pools there are only
2 peers, so no bound bites; this scenario is the scripted-path
control.

## Equivocate recovery (PR #26/#76 scenario)

`netsim epochs=3 adv=0.3 mode=equivocate delay=6 seed=1 watch=1`
(10 pools):

| figure | fanout=2 | fanout=3 | fanoutadv=2 | fanoutadv=3 | fanoutknow=2 | fanoutknow=3 |
| --- | --- | --- | --- | --- | --- | --- |
| gossip deliveries of pool 1 registrations to peers | 8 | 12 | 14 | 15 | 14 | 15 |
| total registration gossip deliveries scheduled | 104 | 135 | 114 | 171 | 114 | 171 |
| re-queues of pool 1 registrations | 0 own, 1 peer | 0 own, 1 peer | 0 own, 4 peers | 0 own, 2 peers | 0 own, 4 peers | 0 own, 2 peers |
| total re-submissions (all pools) | 22 | 15 | 27 | 27 | 27 | 27 |
| pool 1 blocks on the honest chain, by epoch | [6, 9, 6] | [6, 9, 6] | [6, 9, 6] | [6, 9, 6] | [6, 9, 6] | [6, 9, 6] |
| honest chain length / rollbacks | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) |
| equivocations / adversary share | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) |
| common prefix at depth 20 | held | held | held | held | held | held |

## Relay supplement — where the extra classes actually fire

Byte-identity in the single-hop scenarios could be vacuous if the
settled/in-flight classes never occurred, so the class counters were
counted with a temporary instrumented build of this same tree (the
instrumentation is not in the shipped code). Peer rankings evaluated
at `fanoutknow=2`:

| run | settled | in-flight | pending | fresh |
| --- | --- | --- | --- | --- |
| honest (single-hop) | 0 | 0 | 27 | 270 |
| equivocate (single-hop) | 0 | 3 | 240 | 270 |
| equivocate with `hops=3` | 13 | 186 | 629 | 900 |

In the single-hop scenarios the settled class is dormant and the
in-flight class nearly so, for structural reasons the counts make
visible: a registration's initial send precedes any settlement, a
rollback re-gossip fires only after the carrying block has left the
re-gossiping node's chain, and with one send per propagation the
first copies have landed (delay 2–6 slots) long before any second
send of the same identity. Relay re-sends are the decisions that
happen while sibling copies are still queued and some peers have
already settled the registration — there the extra classes fire 199
times in one run. The three-way comparison for that configuration
(`hops=3`, f=2, otherwise the equivocate scenario above):

| figure | fanout=2 | fanoutadv=2 | fanoutknow=2 |
| --- | --- | --- | --- |
| gossip deliveries of pool 1 registrations to peers | 38 | 48 | 48 |
| total registration gossip deliveries scheduled | 416 | 384 | 384 |
| re-queues of pool 1 registrations | 0 own, 0 | 0 own, 3 peers | 0 own, 3 peers |
| total re-submissions (all pools) | 3 | 18 | 18 |
| relay suppression: landed / already pending / no record | 15 / 2 / 606 | 88 / 9 / 600 | 88 / 9 / 600 |
| pool 1 blocks on the honest chain, by epoch | [6, 9, 6] | [6, 9, 6] | [6, 9, 6] |
| honest chain length / rollbacks | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) |
| common prefix at depth 20 | held | held | held |

Even there — with the extra knowledge exercised, not dormant — the
full-knowledge report is byte-identical to the pending-only report
apart from the rule line. What is observed is that no figure in any
report moved; per-send recipient sets were not individually logged,
so the claim is about outcomes and traffic, not about every
individual pick.

## Verdict

Labelled **Measured** (this tree, these scenarios, these seeds):
strengthening the fanout adversary from pending-set membership to
full local knowledge — settled and in-flight state included —
changes no chain outcome and no traffic figure in any scenario
measured, including the relay configuration where the extra classes
fire. The pending-only adversary of PR #116 was already worst-case
for this simulator's gossip channel in these scenarios: the
registrations a second channel is about to deliver are, at send
time, already ranked at the front by pending membership or are not
among the marginal picks. The block channel still carries every
registration regardless of what gossip does, and common prefix at
depth 20 holds in every run.

Still idealised after this measurement: no network topology
(eligible peers are the mesh minus sender and eclipsed node), gossip
is single-hop by default and relay forwarding is once per
propagation (no epidemic re-forwarding), and every send still
arrives after the same delay.
