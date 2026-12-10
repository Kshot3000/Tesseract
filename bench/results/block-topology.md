# Topology-bound honest block propagation (issue #162)

Measured 2026-12-10, release build of branch hermes/block-topology-162;
every figure below was independently re-run in review on the branch
merged with origin/main a0a435a (the ring:1 seed=1 cell, missing from
the first draft, was measured then). Scope: honest runs in this
simulator under this delay model — not a network measurement and not
a Delta bound. Registration gossip stays at its default (`topo`
absent) in every run, so the block channel is the only thing that
moves. The controls reproduce the published baselines of
bench/results/gossip-topology.md exactly (seed 0: 323 / 75 (deepest 1)
/ [9, 18, 10] / 27 deliveries; seed 1: 357 / 71 (deepest 2) /
[6, 14, 18] / 27 deliveries) — measured here, not copied — and with
`blocktopo` absent both control reports are byte-identical to the
same commands on origin/main a0a435a (hand diff in review).

Model (checkpointed on the issue before coding): `blocktopo=<mode>`
replaces SPEC §12's implicit "the block goes to every other node" with
a topology-bound honest block channel. The graph is built by the same
`build_topo` adjacency construction over the same run nonce as `topo=`
(seed=0 → [9;32], else h("netsim/seed", seed_le)), so the block graph
is a pure function of (seed, config) — `blocktopo=rand:3` realises
exactly the registration-topology baseline's graph for the same nonce,
and if `topo=` and `blocktopo=` are given the same mode they are the
same graph, not independent draws. `blocktopo=mesh` (or absent) is
today's model and reproduces the default report byte-identically,
including with an adversary (regression tests
`blocktopo_mesh_reproduces_the_default_model_byte_for_byte` and
`blocktopo_mesh_with_adversary_is_the_default_and_errors_name_the_flag`;
mesh at the seed-0 table settings also diffed clean by hand). Delivery
rule: the leader's block goes to its topological neighbours only,
arriving `1 + delay` slots after forging (hop 1, the default model's
arrival formula); a node that first genuinely accepts a block — any
`ChainStore::add_block` result other than `Duplicate`, every one of
which stores the block — relays it once to its neighbours excluding
the sender, arriving `delay` slots after acceptance. A copy awaiting
its parent stays queued and is relayed only if and when that copy is
the one accepted; rejections (parent-state determined in the
simulator) and duplicates are not relayed, and the forger, which
stored its own block at forge time, never re-relays an echo. A node
therefore forwards at most once per block. A disconnected graph is a
result, not an error: the report line states links, mean degree,
largest component and isolated count, and blocks cannot cross
components; every graph below is connected. The topology line prints
only under a ring/rand graph, so the default report stays
byte-identical. A ring/rand `blocktopo=` combined with `adv>0` exits 2
with a message: the adversary modes publish and release blocks on
their own paths (withhold release, LAM segment release, grind publish,
equivocate twins, coordinate halves), which this flag does not model —
rejected, not silently claimed.

## Honest baseline (gossip-topology.md settings)

`netsim pools=10 epochs=3 adv=0 watch=1` (delay 2), plus `seed=1`
and/or `blocktopo=ring:1` / `blocktopo=rand:3` per column:

| figure | control seed=0 | ring:1 seed=0 | rand:3 seed=0 | control seed=1 | ring:1 seed=1 | rand:3 seed=1 |
| --- | --- | --- | --- | --- | --- | --- |
| realised block topology | mesh (direct delivery, no relay) | 10 links, mean degree 2.00, connected (10 of 10, isolated 0) | 14 links, mean degree 2.80, connected (10 of 10, isolated 0) | mesh | 10 links, mean degree 2.00, connected (10 of 10, isolated 0) | 19 links, mean degree 3.80, connected (10 of 10, isolated 0) |
| first-hop / relayed block deliveries | — (direct: n−1 per block) | 742 / 3339 | 987 / 5606 | — | 750 / 3375 | 1487 / 9755 |
| blocks forged / slots with more than one leader | 361 / 12 | 371 / 13 | 347 / 7 | 397 / 6 | 375 / 7 | 389 / 8 |
| honest chain length | 323 | 296 | 296 | 357 | 295 | 336 |
| honest rollbacks (deepest) | 75 (1) | 259 (3) | 124 (2) | 71 (2) | 249 (2) | 115 (2) |
| common prefix at depth 20 | held | held | held | held | held | held |
| pool 1 blocks on the honest chain, by epoch | [9, 18, 10] | [8, 15, 15] | [9, 18, 9] | [6, 14, 18] | [5, 11, 5] | [6, 13, 15] |
| gossip deliveries of pool 1 registrations | 27 | 27 | 27 | 27 | 27 | 27 |
| settlement latency (mean / max slots) | 450.2 / 602 | 493.5 / 742 | 487.2 / 732 | 412.7 / 628 | 499.6 / 654 | 436.3 / 630 |

Delivery counters count scheduled copies, including copies still
queued or duplicated at run end; per-node arrival slots and a
cause split of the rollbacks were not recorded.

## What moves, and what does not

Labelled **Measured** (this tree, these runs):

- The control gate holds: absent ≡ origin/main a0a435a and
  `blocktopo=mesh` ≡ absent, byte-for-byte as scoped above; both
  controls reproduce the published baselines.
- The block graph is a pure function of (seed, config): rand:3
  realises 14 links / mean degree 2.80 at seed 0 and 19 links / 3.80
  at seed 1 — the same graphs the registration-topology baseline
  measured for the same nonces, from the same deterministic draw.
- Pool 1's registration-gossip deliveries stay 27 in every run (no
  `topo=` flag is set anywhere in this sweep); block bodies still
  carry registrations, so which registrations land can move with
  the block channel even though the gossip path does not.
- The topology-bound block channel changes honest chain outcomes at
  these densities — this is the measurement the issue asked for,
  each cell against its own seed's control:
  - seed 0: ring:1 chain 323 → 296, rollbacks 75 → 259 (deepest
    1 → 3), settlement mean 450.2 → 493.5 slots, max 602 → 742;
    rand:3 chain 323 → 296, rollbacks 75 → 124 (deepest 2).
  - seed 1: ring:1 chain 357 → 295, rollbacks 71 → 249 (deepest 2),
    settlement mean 412.7 → 499.6; rand:3 chain 357 → 336,
    rollbacks 71 → 115 (deepest 2).
  - The common prefix at depth 20 held in these six runs (slots with
    honest chains disagreeing: 0 in each; deepest observed rollback
    3 — the store refuses online rollbacks past k = 20, so that
    bound itself is not evidence).
- Relay traffic: scheduled relayed deliveries exceed first-hop
  deliveries in every topology cell above (3339 vs 742; 3375 vs 750;
  5606 vs 987; 9755 vs 1487). No general density law is claimed
  from four cells.

Labelled **Conjectured** (mechanism, consistent with every figure
above but not decomposed by counters here): the chain shortening and
rollback rise follow from multi-hop arrival — absent parent-waiting,
a block reaches a node h hops from the leader `1 + h·delay` slots
after forging, and later when a relaying node first had to wait for
the parent — so leaders forge on stale tips more often, producing
more parallel blocks; when the delayed blocks arrive, nodes roll
back, and more forged blocks end up off the final chain. Splitting
the rollback rise by cause (stale-tip forgeries vs late arrivals vs
tie-breaks) is a follow-up, not done here.

Labelled **Gap**: adversary modes are not modelled by this flag and a
ring/rand value is rejected with `adv>0` (exit 2, message states
why) — the withhold/LAM private-release paths, grind publication,
equivocate twins and coordinate halves all bypass the honest publish
path, so a topology-bound adversary channel is future work. Other
channels are not topology-bound either and were not composed here:
finality/Peras votes (`fin=`/`peras=`) still go directly to every
node, the default `anchors=global` list is still offered to every
forger, and `eclipse=`/`aeclipse=`/`fanout*`/`hops=` cut or bound
registration (and relayed-anchor) gossip only, never the block
channel. The topology is static for the whole run (no churn, no
partition-healing); the gossip per-link-delay (#120) and epidemic
re-forwarding (#121) packets and spanning-tree block relay instead of exclude-sender
flooding are orthogonal axes not composed here. Degenerate values
(a ring k ≥ (n−1)/2, rand deg = n−1) have mesh adjacency but still
schedule relays and print the report line; only `mesh`/absent is the
default model.

## Verdict

Labelled **Measured**: an opt-in topology-bound honest block channel
exists in netsim, pinned byte-identically to the default model when
absent or `mesh`, and its effect at gossip-topology densities is
quantified above — in the ring:1 and rand:3 cells at seeds 0 and 1
the common prefix at depth 20 held, at the cost of shorter final
chains (296/296 vs 323; 295/336 vs 357) and higher rollback pressure
(259/124 vs 75; 249/115 vs 71), deepest observed rollback 3. The
block graph is a pure function of (seed, config) and the registration
gossip path is untouched. No security claim beyond these observed
figures.
