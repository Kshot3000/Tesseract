# Combined gossip cuts: topology x adversarial fanout (issue #134)

Measured 2026-12-09 on the Hermes seat's Windows host (i9-11900KF @
3.50GHz, release build), netsim binary of branch
`hermes/combined-gossip-134` off origin/main 7ef2ee7 (merges of #125
and #127). Every figure below is **Measured** on this tree unless a
cell is explicitly labelled as a published figure it reproduces.

Model (stated on issue #134 before coding): the combined cut composes
topology-first — the candidate set is `topo.adj[from]` minus sender and
eclipsed nodes (issue #122) — then adversarial selection within that
set (issue #113: pending-set holders first, index order, non-holders
after, truncated to f). That is the order `gossip_recipients` already
implements; the topology is reachability, and the adversary picks which
reachable peers get the registration. No new code: the composition is
measured, not built.

Structural fact stated before running: the selection branch is guarded
by `f < peers.len()`, so a bound bites only when strictly below the
candidate count. At `topo=ring:1` (degree 2) neither published bound
(fanoutadv=2/3) can bite; `fanoutadv=1` is the smallest bound that does.
At `topo=rand:3` both published bounds bite on every node above the
bound.

## Reproduction check — both single-cut controls reproduce exactly

Step 2 of the packet: verify each single-cut control reproduces its
published figures exactly. All 16 published control cells re-run on
this tree, every figure exact:

- **topo-only honest** (`pools=10 epochs=3 adv=0 watch=1`, delay 2 —
  gossip-topology.md): mesh 27 deliveries / 0 re-submissions / re-queues
  0-0 / invalid 0 / [9, 18, 10] / chain 323 / 75 rollbacks (deepest 1);
  ring:1 6 / 8 / 0-0 / [9, 18, 10] / 323 / 75, topology line 10 links,
  mean degree 2.00, connected 10 of 10; rand:3 seed=0 18 / 5 / 0-1 /
  [9, 18, 10] / 323 / 75, 14 links, mean degree 2.80; rand:3 seed=1
  17 / 8 / 0-1 / [6, 14, 18] / 357 / 71 (deepest 2), 19 links, mean
  degree 3.80.
- **topo-only late** (`pools=3 epochs=3 late=1:2 adv=0.3 seed=0
  watch=1`): mesh 8 deliveries / 1 re-submission / re-queues 0-1 / 50
  invalid / [42, 48, 0] / 204 / 6, landed slot 1192 (pool 0), rolled
  back slot 1398; ring:1 identical (at n=3 the 1-ring is the triangle,
  i.e. the mesh); rand:1 7 deliveries, 2 links, mean degree 1.33,
  connected 3 of 3, every other figure identical.
- **topo-only equivocate** (`epochs=3 adv=0.3 mode=equivocate delay=6
  seed=1 watch=1`): mesh 45 / 18 / 0-2 / [6, 9, 6] / 294 / 556 (deepest
  2) / 110 equivocations, adversary 98 of 294 (33.3%); ring:1 14 / 11 /
  0-4, every chain figure identical; rand:3 17 / 12 / 0-1, every chain
  figure identical (its realised graph is the seed=1 rand graph: 19
  links, mean degree 3.80 — the rand draw is a pure function of
  (seed, config), so the honest table's seed=1 graph is the same one).
- **fanoutadv-only honest** (`pools=10 epochs=3 watch=1`, delay 2 —
  adversarial-fanout.md): fanoutadv=2 6 deliveries / 66 scheduled /
  re-queues 0-0 / 3 re-submissions / [9, 18, 10] / 323 / 75;
  fanoutadv=3 9 / 99 / 0-0 / 3 / [9, 18, 10] / 323 / 75.
- **fanoutadv-only late** (`pools=3 epochs=3 late=1:2 adv=0.3 seed=0`):
  both bounds — landed 1192 (pool 0), rolled back 1398, 1 re-submission,
  20 scheduled deliveries, 50 invalid, pool 1 0 / others 37 in epoch 2,
  chain 204 / 6, identical in both runs (at 3 pools there are 2 peers,
  so neither bound bites).
- **fanoutadv-only equivocate** (same invocation as the topo-only
  equivocate control, plus the bound): fanoutadv=2 14 deliveries / 114
  scheduled / re-queues 0-4 / 27 re-submissions, 5 recovered by the
  submitting pool's own node / [6, 9, 6] / 294 / 556 / 110 / 98 of 294;
  fanoutadv=3 15 / 171 / 0-2 / 27 / 3 recovered, every chain figure
  identical.
- **Mesh seed baselines**: the honest mesh at seed=1 reproduces
  gossip-topology.md's own seed=1 note (27 deliveries / 0 re-submissions
  / [6, 14, 18] / 357 / 71, deepest 2). The mesh at honest seed=2,
  equivocate seed=0 and equivocate seed=2 had no published figures and
  are new baselines (Measured): honest seed=2 — 27 deliveries / 0
  re-submissions / [12, 18, 9] / chain 335 / 102 rollbacks (deepest 1) /
  prefix held; equivocate seed=0 — 27 deliveries / 0 re-submissions /
  [7, 12, 11] / chain 294 / 628 rollbacks (deepest 2) / 128
  equivocations, adversary 112 of 294 (38.1%) / prefix held; equivocate
  seed=2 — 27 deliveries / 0 re-submissions / [7, 16, 1] / chain 317 /
  648 rollbacks (deepest 3) / 132 equivocations, adversary 113 of 317
  (35.6%) / prefix held.

## Combined results (step 3) — being filled

Honest and equivocate at {ring:1 x fanoutadv in {1,2,3}, rand:3 x
fanoutadv in {2,3}} x seeds 0/1/2; late at {ring:1, rand:1} x
fanoutadv in {2,3} x seeds 0/1/2 (control runs at n=3 — the bound
cannot bite with 2 peers).