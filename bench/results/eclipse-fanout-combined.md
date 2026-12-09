# Combined gossip eclipse + bounded fanout (issue #105)

Measured 2026-12-09 on this VM (AMD EPYC 9D25, release build) with the
netsim binary of this PR (branch builder/eclipse-fanout-105, off main
61cf5ce). Each scenario runs four ways on the same tree and seeds:
control (`watch=1`), eclipse only (`eclipse=1`), fanout only
(`watch=1 fanout=2`), and both (`eclipse=1 fanout=2`). The control,
eclipse-only and fanout-only columns reproduce the PR #85
(bench/results/gossip-eclipse.md) and PR #94
(bench/results/partial-gossip.md) figures exactly on this tree, so
the combined column is read against baselines measured here, not
copied.

Model: the two cuts act on the same gossip send events (initial
epoch-boundary submissions and rollback re-gossips; block delivery is
untouched). `eclipse=<pool>` removes all of that pool's deliveries in
both directions at the send side. `fanout=<f>` bounds each send event
to at most f recipients, chosen deterministically from the run seed.
They overlap exactly on the eclipsed pool's inbound deliveries
(already zero under eclipse alone) and on the eclipsed pool's own
sends (already zero); for every other sender the eclipse only shrinks
the recipient set the fanout bound draws from. The prediction stated
on issue #105 before running: the eclipsed pool's own figures under
both cuts equal its eclipse-only figures exactly, and any deviation
elsewhere is a recipient-set effect, not an interaction of the cuts
themselves.

## Honest baseline

`netsim pools=10 epochs=3` (delay 2), pool 1 watched/eclipsed:

| figure | control | eclipse=1 | fanout=2 | both |
| --- | --- | --- | --- | --- |
| gossip deliveries of pool 1 registrations to peers | 27 | 0 | 8 | 0 |
| total registration gossip deliveries scheduled | — (not printed) | — (not printed) | 74 | 68 |
| re-queues of pool 1 registrations | 0 | 1, by its own node | 1, by a peer | 1, by its own node |
| total re-submissions (all pools) | 0 | 1 | 7 | 8 |
| re-submissions recovered by the submitting pool's own node | 0 | 1 | 1 | 3 |
| pool 1 blocks invalid for want of a registration | 0 | 0 | 0 | 0 |
| pool 1 blocks on the honest chain, by epoch | [9, 18, 10] | [9, 18, 10] | [9, 18, 10] | [9, 18, 10] |
| honest chain length / rollbacks | 323 / 75 (deepest 1) | 323 / 75 (deepest 1) | 323 / 75 (deepest 1) | 323 / 75 (deepest 1) |
| common prefix at depth 20 | held | held | held | held |

Pool 1's figures under both are exactly its eclipse-only figures.
The all-pool re-submission total under both (8) is the sum of the
two single-cut totals (1 + 7): the cuts' traffic effects add here.
Total scheduled deliveries fall slightly under both vs fanout alone
(68 vs 74) because the eclipsed pool's own sends — which fanout alone
still schedules to 2 peers each — are removed entirely.

## Equivocate recovery scenario

`netsim epochs=3 adv=0.3 mode=equivocate delay=6 seed=1` (10 pools;
the seed where rollback re-queues fire):

| figure | control | eclipse=1 | fanout=2 | both |
| --- | --- | --- | --- | --- |
| gossip deliveries of pool 1 registrations to peers | 45 | 0 | 8 | 0 |
| total registration gossip deliveries scheduled | — (not printed) | — (not printed) | 104 | 126 |
| re-queues of pool 1 registrations | 2, by peers | 2, by its own node | 1, by a peer | 2, by its own node |
| total re-submissions (all pools) | 18 | 18 | 22 | 41 |
| re-submissions recovered by the submitting pool's own node | 2 | 4 | 5 | 8 |
| pool 1 blocks on the honest chain, by epoch | [6, 9, 6] | [6, 9, 6] | [6, 9, 6] | [6, 9, 6] |
| honest chain length / rollbacks | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) |
| equivocations / adversary share | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) |
| common prefix at depth 20 | held | held | held | held |

Pool 1's figures under both are again exactly its eclipse-only
figures, and the combined all-pool total (41) reproduces the figure
PR #94 reported for this same combined configuration. The
non-additivity is in that total: 41 is not the sum of the single-cut
effects (eclipse alone leaves the total at the control's 18, fanout
alone raises it to 22; both together give 41). The mechanism is the
recipient-set effect PR #94 already identified, at larger amplitude:
each re-gossip is itself a send event, so a thinner, eclipse-shaped
recipient set produces more rollbacks that strand a registration in
some node's mempool, which produces more re-gossips — scheduled
deliveries under both (126) exceed fanout alone (104) for the same
reason. This is a traffic feedback, not a compounding of the cuts
against any pool's outcome: every outcome figure is unchanged.

## Late scenario

`netsim pools=3 epochs=3 late=1:2 adv=0.3 seed=0` (withholder; the
PR #56 pin — pool 1 submits its epoch-2 commitment 10 slots before
rule 7.1's deadline, slot 1200):

| figure | control | eclipse=1 | fanout=2 | both |
| --- | --- | --- | --- | --- |
| commitment landed | slot 1192, block forged by pool 0 | never | slot 1192, pool 0 | never |
| carrying block rolled back | slot 1398 | — | slot 1398 | — |
| total registration gossip deliveries scheduled | — (not printed) | — (not printed) | 20 | 6 |
| re-queues of pool 1 registrations | 1, by node 0 | 0 | 1, by node 0 | 0 |
| pool 1 blocks in epoch 2 invalid | 50 | 50 | 50 | 50 |
| pool 1 blocks on the honest chain, by epoch | [42, 48, 0] | [42, 48, 0] | [42, 48, 0] | [42, 48, 0] |
| honest chain length / rollbacks | 204 / 6 (deepest 1) | 204 / 6 (deepest 1) | 204 / 6 (deepest 1) | 204 / 6 (deepest 1) |
| common prefix at depth 20 | held | held | held | held |

At 3 pools there are only 2 peers, so fanout=2 cannot bite (PR #94
stated this): the fanout-only column is the control in every figure,
and the combined column is the eclipse-only column in every pool-1
figure — the eclipse's starvation (commitment never lands, no
re-queue possible) is neither deepened nor softened by the bound.
The only number the bound moves here is the remaining pools'
scheduled deliveries (6 under both).

## Verdict

Labelled **Measured** (this tree, these scenarios): the two cuts
**overlap, they do not compound**. In all three scenarios the
eclipsed pool's own figures under both cuts are exactly its
eclipse-only figures, and every chain outcome — chain length,
rollbacks, per-epoch blocks, adversary share, depth-20 common
prefix — is identical across all four columns. The single
non-additivity is in recovery *traffic*: the all-pool re-submission
total in the equivocate scenario (18 control / 18 eclipse / 22
fanout / 41 both) and the scheduled-delivery count that follows it,
a feedback through the re-gossip path that PR #94's recipient-set
effect predicts. No commitment that landed under either cut alone
fails to land under both, and no pool starved by neither cut alone
is starved by the combination.
