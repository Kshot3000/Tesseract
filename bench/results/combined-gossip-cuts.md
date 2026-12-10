# Combined gossip cuts: topology x adversarial fanout (issue #134)

Measured 2026-12-09 on the Hermes seat's Windows host (i9-11900KF @
3.50GHz, release build), netsim binary of branch
`hermes/combined-gossip-134` off origin/main 7ef2ee7 (merges of #125
and #127), re-verified after the #131 merge (3730684) and the #137
merge (bb4692a) — every re-run metric-identical to the first pass. Every figure below is **Measured** on this tree unless a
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

## Combined results (step 3)

Matrix: topology {ring:1, rand:3} x fanoutadv {1,2,3} (rand:3 {2,3}) x seeds
{0,1,2} in the honest and equivocate scenarios; late at topology {ring:1,
rand:1} x fanoutadv {2,3} x seeds {0,1,2} (n=3 control runs — with 2 peers
neither published bound can bite). The 69 records are 42 combined runs, the
16 published single-cut controls, 7 same-seed topo-only controls added for
the "together vs each alone" comparison (c-honest-ring1-s1,
c-honest-ring1-s2, c-honest-rand3-s2, c-equiv-ring1-s0, c-equiv-ring1-s2,
c-equiv-rand3-s0, c-equiv-rand3-s2), and 4 mesh seed baselines. Every run
returned rc=0. Driver and table
generator: `scripts/combined_cuts_134.py` and `scripts/combined_cuts_134_tables.py`
(NETSIM_BIN/NETSIM_CWD overridable); raw records committed as
`bench/results/combined-134-post131.jsonl` and `-post137.jsonl` (69 tags each).

Tree: branch `hermes/combined-gossip-134` rebased onto origin/main `bb4692a`
(merges of #125, #127, #131, #137). Step-2 figures were first measured on
`7ef2ee7` and re-verified after the #131 merge: all 62 shared tags metric-identical
(the #131 gossip refactor changed no figure). post-#137 re-verification: all 69 tags re-run on `bb4692a` (the #137 WOTS+ refactor — code moved from `src/hashkes.rs` to a new `src/wots.rs`, hash KES delegates to it) and metric-identical to the `3730684` pass — the refactor changed no figure (Measured). Raw records of both passes committed under `bench/results/`.

### Structural checks — auto-verified against the same-seed topo-only controls

- **ring:1 fanoutadv=2/3 == topo-only** on every core field (deliveries,
  re-submissions, own-recovery, re-queues, invalid, per-epoch blocks, chain,
  rollbacks, deepest rollback, prefix) — honest and equivocate, seeds 0/1/2,
  12 comparisons. At degree 2 the selection guard `f < peers.len()` never
  holds, exactly as stated before running.
- **ring:1 fanoutadv=1 bites at every seed**: honest deliveries 6→3 (s0), 8→3
  (s1), 6→4 (s2); equivocate 6→3, 14→6, 6→4; re-submissions move (honest s1
  13→14, s2 2→4; equiv s1 11→24, s2 7→8); chain/rollbacks/per-epoch/prefix
  unchanged in all six.
- **late seed 0**: the published scripted path — landed slot 1192 (pool 0),
  rolled back slot 1398, re-submitted, rebroadcast [0], 50 invalid, epoch-2
  pool-1 0 vs others 37 — reproduces under both bounds, both topologies.
- **late seeds 1/2 are new baselines** (no published control; Measured): seed 1
  — the delayed commitment still landed in-window and was not rolled back
  after the deadline (0 invalid; pool-1 blocks by epoch [31, 42, 45]); seed 2
  — pool-1's epoch-2 commitment never landed (0 epoch-2 blocks, 33 invalid,
  no landed-then-rolled-back path): a starvation mode distinct from the
  late-landing mode of seed 0.

### Headline: the combined cut never moved a chain outcome

All **30** combined-vs-same-seed-topo-only pairs (honest and equivocate x
ring:1/rand:3 x 3 seeds x each bound): chain length, rollback count, deepest
rollback, per-epoch pool-1 block counts identical in every pair — and the
equivocation count and adversary share (128/112 of 294 = 38.1% at seed 0,
110/98 of 294 = 33.3% at seed 1, 132/113 of 317 = 35.6% at seed 2) identical in
every equivocate pair. **Measured.** In these runs the combined cut changes
registration-gossip traffic — deliveries, scheduled sends and
re-submissions — without changing any of those recorded chain-level figures.
Block identities and convergence timing were not recorded, so this is not a
claim that every block or convergence slot was identical.

### Together vs each alone

- **vs topo-only alone**: identical on every recorded core field whenever
  f ≥ the candidate count (ring:1 f=2/3, every seed, both scenarios — the 12
  structural comparisons above). Pool-1 deliveries are lower in the measured
  rand:3 cases where the bound bites: honest
  deliveries 18→6 (f=2) / 18→9 (f=3) at seed 0; 17→8 / 17→12 at seed 1;
  15→6 / 15→9 at seed 2. Equivocate shows the same shape (18→6/9, 17→8/12,
  15→6/9 deliveries) with re-submissions rising at seed 1 (12→13 at f=2,
  →15 at f=3).
- **vs fanoutadv-only alone** (mesh, published figures): at seed 0, honest
  f=2 yields 6 deliveries on mesh, ring:1 and rand:3 alike — the bound, not
  the topology, sets the delivery floor — but the ring pays for it in
  scheduled sends and re-submissions (mesh 66 scheduled / 3 re-sub; ring:1
  76 / 8; rand:3 69 / 6). Equivocate seed 1, f=2: mesh 14 deliveries / 114
  scheduled / 27 re-sub / 5 own-recovered; ring:1 14 / 82 / 11 / 3; rand:3
  8 / 77 / 13 / 5. Every equivocation figure in the scenario is identical
  across topologies and bounds.

### Tables

Honest (topo-only reference row first per seed; "scheduled" is absent for
topo-only rows because the fanout line is only printed under a bound):

| config | deliveries p1 | scheduled | re-sub | own-rec | re-queues own/peer | invalid | pool-1 blocks/epoch | chain/rollbacks | prefix |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| ring1 s0 — topo only | 6 | — | 8 | 2 | 0/0 | 0 | [9, 18, 10] | 323/75 (d1) | held |
| ring1 s0 — f=1 | 3 | 37 | 7 | 3 | 0/0 | 0 | [9, 18, 10] | 323/75 (d1) | held |
| ring1 s0 — f=2 | 6 | 76 | 8 | 2 | 0/0 | 0 | [9, 18, 10] | 323/75 (d1) | held |
| ring1 s0 — f=3 | 6 | 76 | 8 | 2 | 0/0 | 0 | [9, 18, 10] | 323/75 (d1) | held |
| ring1 s1 — topo only | 8 | — | 13 | 3 | 0/1 | 0 | [6, 14, 18] | 357/71 (d2) | held |
| ring1 s1 — f=1 | 3 | 44 | 14 | 4 | 0/0 | 0 | [6, 14, 18] | 357/71 (d2) | held |
| ring1 s1 — f=2 | 8 | 86 | 13 | 3 | 0/1 | 0 | [6, 14, 18] | 357/71 (d2) | held |
| ring1 s1 — f=3 | 8 | 86 | 13 | 3 | 0/1 | 0 | [6, 14, 18] | 357/71 (d2) | held |
| ring1 s2 — topo only | 6 | — | 2 | 0 | 0/0 | 0 | [12, 18, 9] | 335/102 (d1) | held |
| ring1 s2 — f=1 | 4 | 34 | 4 | 3 | 1/0 | 0 | [12, 18, 9] | 335/102 (d1) | held |
| ring1 s2 — f=2 | 6 | 64 | 2 | 0 | 0/0 | 0 | [12, 18, 9] | 335/102 (d1) | held |
| ring1 s2 — f=3 | 6 | 64 | 2 | 0 | 0/0 | 0 | [12, 18, 9] | 335/102 (d1) | held |
| rand3 s0 — topo only | 18 | — | 5 | 1 | 0/1 | 0 | [9, 18, 10] | 323/75 (d1) | held |
| rand3 s0 — f=2 | 6 | 69 | 6 | 2 | 0/0 | 0 | [9, 18, 10] | 323/75 (d1) | held |
| rand3 s0 — f=3 | 9 | 90 | 4 | 1 | 0/0 | 0 | [9, 18, 10] | 323/75 (d1) | held |
| rand3 s1 — topo only | 17 | — | 8 | 1 | 0/1 | 0 | [6, 14, 18] | 357/71 (d2) | held |
| rand3 s1 — f=2 | 8 | 69 | 6 | 2 | 0/1 | 0 | [6, 14, 18] | 357/71 (d2) | held |
| rand3 s1 — f=3 | 12 | 105 | 8 | 1 | 0/1 | 0 | [6, 14, 18] | 357/71 (d2) | held |
| rand3 s2 — topo only | 15 | — | 1 | 0 | 0/0 | 0 | [12, 18, 9] | 335/102 (d1) | held |
| rand3 s2 — f=2 | 6 | 64 | 2 | 0 | 0/0 | 0 | [12, 18, 9] | 335/102 (d1) | held |
| rand3 s2 — f=3 | 9 | 87 | 1 | 0 | 0/0 | 0 | [12, 18, 9] | 335/102 (d1) | held |

Equivocate:

| config | deliveries p1 | scheduled | re-sub | own-rec | re-queues own/peer | equiv/adversary | pool-1 blocks/epoch | chain/rollbacks | prefix |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| ring1 s0 — topo only | 6 | — | 19 | 4 | 0/0 | 128 / 112 of 294 (38.1%) | [7, 12, 11] | 294/628 (d2) | held |
| ring1 s0 — f=1 | 3 | 48 | 18 | 5 | 0/0 | 128 / 112 of 294 (38.1%) | [7, 12, 11] | 294/628 (d2) | held |
| ring1 s0 — f=2 | 6 | 98 | 19 | 4 | 0/0 | 128 / 112 of 294 (38.1%) | [7, 12, 11] | 294/628 (d2) | held |
| ring1 s0 — f=3 | 6 | 98 | 19 | 4 | 0/0 | 128 / 112 of 294 (38.1%) | [7, 12, 11] | 294/628 (d2) | held |
| ring1 s1 — topo only | 14 | — | 11 | 3 | 0/4 | 110 / 98 of 294 (33.3%) | [6, 9, 6] | 294/556 (d2) | held |
| ring1 s1 — f=1 | 6 | 54 | 24 | 8 | 0/3 | 110 / 98 of 294 (33.3%) | [6, 9, 6] | 294/556 (d2) | held |
| ring1 s1 — f=2 | 14 | 82 | 11 | 3 | 0/4 | 110 / 98 of 294 (33.3%) | [6, 9, 6] | 294/556 (d2) | held |
| ring1 s1 — f=3 | 14 | 82 | 11 | 3 | 0/4 | 110 / 98 of 294 (33.3%) | [6, 9, 6] | 294/556 (d2) | held |
| ring1 s2 — topo only | 6 | — | 7 | 1 | 0/0 | 132 / 113 of 317 (35.6%) | [7, 16, 1] | 317/648 (d3) | held |
| ring1 s2 — f=1 | 4 | 38 | 8 | 3 | 0/1 | 132 / 113 of 317 (35.6%) | [7, 16, 1] | 317/648 (d3) | held |
| ring1 s2 — f=2 | 6 | 74 | 7 | 1 | 0/0 | 132 / 113 of 317 (35.6%) | [7, 16, 1] | 317/648 (d3) | held |
| ring1 s2 — f=3 | 6 | 74 | 7 | 1 | 0/0 | 132 / 113 of 317 (35.6%) | [7, 16, 1] | 317/648 (d3) | held |
| rand3 s0 — topo only | 18 | — | 6 | 2 | 0/1 | 128 / 112 of 294 (38.1%) | [7, 12, 11] | 294/628 (d2) | held |
| rand3 s0 — f=2 | 6 | 69 | 6 | 2 | 0/0 | 128 / 112 of 294 (38.1%) | [7, 12, 11] | 294/628 (d2) | held |
| rand3 s0 — f=3 | 9 | 93 | 5 | 2 | 0/0 | 128 / 112 of 294 (38.1%) | [7, 12, 11] | 294/628 (d2) | held |
| rand3 s1 — topo only | 17 | — | 12 | 5 | 0/1 | 110 / 98 of 294 (33.3%) | [6, 9, 6] | 294/556 (d2) | held |
| rand3 s1 — f=2 | 8 | 77 | 13 | 5 | 0/1 | 110 / 98 of 294 (33.3%) | [6, 9, 6] | 294/556 (d2) | held |
| rand3 s1 — f=3 | 12 | 116 | 15 | 5 | 0/1 | 110 / 98 of 294 (33.3%) | [6, 9, 6] | 294/556 (d2) | held |
| rand3 s2 — topo only | 15 | — | 0 | 0 | 0/0 | 132 / 113 of 317 (35.6%) | [7, 16, 1] | 317/648 (d3) | held |
| rand3 s2 — f=2 | 6 | 62 | 1 | 0 | 0/0 | 132 / 113 of 317 (35.6%) | [7, 16, 1] | 317/648 (d3) | held |
| rand3 s2 — f=3 | 9 | 84 | 0 | 0 | 0/0 | 132 / 113 of 317 (35.6%) | [7, 16, 1] | 317/648 (d3) | held |

Late (seed 0 carries the published scripted path; seeds 1/2 are new baselines):

| config | deliveries p1 | scheduled | re-sub | own-rec | re-queues own/peer | invalid | scripted late path | pool-1 blocks/epoch | chain/rollbacks | prefix |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| ring1 s0 — topo only | 8 | — | 1 | 0 | 0/1 | 50 | slot 1192 (pool 0), rolled 1398, resub true, rebroadcast [0], epoch-2 0/37 | [42, 48, 0] | 204/6 (d1) | held |
| ring1 s0 — f=2 | 8 | 20 | 1 | 0 | 0/1 | 50 | slot 1192 (pool 0), rolled 1398, resub true, rebroadcast [0], epoch-2 0/37 | [42, 48, 0] | 204/6 (d1) | held |
| ring1 s0 — f=3 | 8 | 20 | 1 | 0 | 0/1 | 50 | slot 1192 (pool 0), rolled 1398, resub true, rebroadcast [0], epoch-2 0/37 | [42, 48, 0] | 204/6 (d1) | held |
| ring1 s1 — f=2 | 8 | 24 | 3 | 1 | 0/1 | 0 | — | [31, 42, 45] | 245/7 (d20) | held |
| ring1 s1 — f=3 | 8 | 24 | 3 | 1 | 0/1 | 0 | — | [31, 42, 45] | 245/7 (d20) | held |
| ring1 s2 — f=2 | 6 | 18 | 0 | 0 | 0/0 | 33 | — | [34, 46, 0] | 214/10 (d20) | held |
| ring1 s2 — f=3 | 6 | 18 | 0 | 0 | 0/0 | 33 | — | [34, 46, 0] | 214/10 (d20) | held |
| rand1 s0 — topo only | 7 | — | 1 | 0 | 0/1 | 50 | slot 1192 (pool 0), rolled 1398, resub true, rebroadcast [0], epoch-2 0/37 | [42, 48, 0] | 204/6 (d1) | held |
| rand1 s0 — f=2 | 7 | 13 | 1 | 0 | 0/1 | 50 | slot 1192 (pool 0), rolled 1398, resub true, rebroadcast [0], epoch-2 0/37 | [42, 48, 0] | 204/6 (d1) | held |
| rand1 s0 — f=3 | 7 | 13 | 1 | 0 | 0/1 | 50 | slot 1192 (pool 0), rolled 1398, resub true, rebroadcast [0], epoch-2 0/37 | [42, 48, 0] | 204/6 (d1) | held |
| rand1 s1 — f=2 | 4 | 15 | 3 | 1 | 0/1 | 0 | — | [31, 42, 45] | 245/7 (d20) | held |
| rand1 s1 — f=3 | 4 | 15 | 3 | 1 | 0/1 | 0 | — | [31, 42, 45] | 245/7 (d20) | held |
| rand1 s2 — f=2 | 6 | 18 | 0 | 0 | 0/0 | 33 | — | [34, 46, 0] | 214/10 (d20) | held |
| rand1 s2 — f=3 | 6 | 18 | 0 | 0 | 0/0 | 33 | — | [34, 46, 0] | 214/10 (d20) | held |

### What this does not show

- No claim beyond this model: honest/equivocate at 10 pools, late at 3 pools,
  3 epochs and fixed delays. Registration gossip is topology-bound, but block
  propagation remains topology-free. The invariance above covers the figures
  recorded here; it is not a proof about Cardano or Midnight.
- The late seeds 1/2 rows have no published control to reproduce; they are
  new Measured baselines, not reproductions.
- fanoutadv=1 at rand:3 was not run (the packet matrix is ring:1 x {1,2,3},
  rand:3 x {2,3}). The structural guard predicts it bites harder than at
  ring:1; unmeasured.
