# Topology-bound honest block propagation (issue #162)

Measured 2026-12-10 on the Hermes seat's Windows host (i9-11900KF @
3.50GHz, release build), netsim binary of branch
hermes/block-topology-162 off origin/main efc6634. Every scenario runs
with `blocktopo` absent (the control — SPEC §12's direct-delivery
model), at `blocktopo=mesh` and at `blocktopo=ring:1` /
`blocktopo=rand:3` on the same tree, same seeds; registration gossip
stays at its default (`topo` absent) in every run, so the block channel
is the only thing that moves. The controls reproduce the published
baselines of bench/results/gossip-topology.md exactly (seed 0: 323 /
75 (deepest 1) / [9, 18, 10] / 27 deliveries; seed 1: 357 / 71
(deepest 2) / [6, 14, 18] / 27 deliveries) — measured here, not copied.

Model (checkpointed on the issue before coding): `blocktopo=<mode>`
replaces SPEC §12's implicit "the block goes to every other node" with
a topology-bound honest block channel. The graph is built by the same
`build_topo` adjacency construction over the same run nonce as `topo=`
(seed=0 → [9;32], else h("netsim/seed", seed_le)), so the block graph
is a pure function of (seed, config) — `blocktopo=rand:3` realises
exactly the registration-topology baseline's graph for the same nonce.
`blocktopo=mesh` (or absent) is today's model and reproduces the
default report byte-identically (regression test
`blocktopo_mesh_reproduces_the_default_model_byte_for_byte`; verified
also by hand: `pools=10 epochs=2 watch=1` with and without
`blocktopo=mesh` diff clean). Delivery rule: the leader's block goes
to its topological neighbours only, arriving `1 + delay` slots after
forging (hop 1); a node that first genuinely accepts a block — any
`ChainStore::add_block` result other than `Duplicate` — relays it once
to its neighbours excluding the sender, arriving `delay` slots after
acceptance. Blocks awaiting a parent stay queued (not relayed);
rejections and duplicates are not relayed; a node forwards at most once
per block (the store's Duplicate rule enforces it). The topology line
prints only under `blocktopo=` with a ring/rand graph, so the default
report stays byte-identical. `blocktopo=` combined with `adv>0` exits
2 with a message: the adversary modes publish and release blocks on
their own paths (withhold release, LAM segment release, grind publish,
equivocate twins, coordinate halves), which this flag does not model —
rejected, not silently claimed.

## Honest baseline (gossip-topology.md settings)

`netsim pools=10 epochs=3 adv=0 watch=1` (delay 2), seeds 0 and 1:

| figure | control seed=0 | ring:1 seed=0 | rand:3 seed=0 | rand:3 seed=1 | control seed=1 |
| --- | --- | --- | --- | --- | --- |
| realised block topology | mesh (direct delivery, no relay) | 10 links, mean degree 2.00, connected (10 of 10, isolated 0) | 14 links, mean degree 2.80, connected (10 of 10, isolated 0) | 19 links, mean degree 3.80, connected (10 of 10, isolated 0) | mesh |
| first-hop / relayed block deliveries | — (direct: n−1 per block) | 742 / 3339 | 987 / 5606 | 1487 / 9755 | — |
| blocks forged / leader battles | 361 / 12 | 371 / 13 | 347 / 7 | 389 / 8 | 397 / 6 |
| honest chain length | 323 | 296 | 296 | 336 | 357 |
| honest rollbacks (deepest) | 75 (1) | 259 (3) | 124 (2) | 115 (2) | 71 (2) |
| common prefix at depth 20 | held | held | held | held | held |
| pool 1 blocks on the honest chain, by epoch | [9, 18, 10] | [8, 15, 15] | [9, 18, 9] | [6, 13, 15] | [6, 14, 18] |
| gossip deliveries of pool 1 registrations | 27 | 27 | 27 | 27 | 27 |
| settlement latency (mean / max slots) | 450.2 / 602 | 493.5 / 742 | 487.2 / 732 | 436.3 / 630 | 412.7 / 628 |

(The seed=1 chain figures belong to its own seed's leader schedule:
the mesh control at seed=1 measures 357 / 71 (deepest 2) / [6, 14, 18]
— identical to the published rand:3 seed=1 control row of
gossip-topology.md, whose block channel was already topology-free.)

## What moves, and what does not

Labelled **Measured** (this tree, these runs):

- The control gate holds: `blocktopo=mesh` ≡ absent, byte-for-byte
  (test + hand diff); both controls reproduce the published baselines.
- The block graph is a pure function of (seed, config): rand:3
  realises 14 links / mean degree 2.80 at seed 0 and 19 links / 3.80
  at seed 1 — the same graphs the registration-topology baseline
  measured for the same nonces, from the same deterministic draw.
  Re-running ring:1 is byte-identical (determinism, hand diff).
- Registration gossip is untouched by the flag: pool 1's 27 mesh
  deliveries in every blocktopo run (no `topo=` flag is set anywhere
  in this sweep).
- The topology-bound block channel changes honest chain outcomes at
  these densities — this is the measurement the issue asked for:
  - ring:1 (seed 0): chain 323 → 296, rollbacks 75 → 259 (deepest
    1 → 3), pool-1 per-epoch [9, 18, 10] → [8, 15, 15]; settlement
    mean 450.2 → 493.5 slots, max 602 → 742.
  - rand:3 (seed 0): chain 323 → 296, rollbacks 75 → 124 (deepest
    2), pool-1 per-epoch [9, 18, 10] → [9, 18, 9].
  - rand:3 (seed 1): chain 357 → 336, rollbacks 71 → 115 (deepest
    2), pool-1 per-epoch [6, 14, 18] → [6, 13, 15].
  - The common prefix at depth 20 holds at every topology and seed
    (deepest rollback 3 ≤ k = 20; slots with honest chains
    disagreeing: 0 everywhere).
- Relay traffic: relayed deliveries exceed first-hop deliveries at
  every topology (ring 3339 vs 742; rand:3 5606 vs 987 / 9755 vs
  1487) — forward-once flooding on a sparse graph re-sends each block
  across every edge it crosses, so the delivery count grows with graph
  density faster than the first-hop count.

Labelled **Conjectured** (mechanism, consistent with every figure
above but not decomposed by counters here): the chain shortening and
rollback rise follow from multi-hop arrival — a block takes
1 + delay + (hops−1)·delay slots to reach a node h hops from the
leader, so leaders forge on stale tips more often, producing more
parallel blocks; when the delayed blocks arrive, nodes roll back to
the heavier chain (more rollbacks, deepest 3 ≤ k), and more forged
blocks end up orphaned off the final chain (323 → 296). Splitting the
rollback rise by cause (stale-tip forgeries vs late arrivals vs
tie-breaks) is a follow-up, not done here.

Labelled **Gap**: adversary modes are not modelled by this flag and
are rejected with `adv>0` (exit 2, message states why) — the
withhold/LAM private-release paths, grind publication, equivocate
twins and coordinate halves all bypass the honest publish path, so a
topology-bound adversary channel is future work, not a missing flag
value. The topology is static for the whole run (no churn, no
partition-healing); per-link delay (#120), epidemic re-forwarding
(#121) and block-level relay chains (e.g. a spanning tree instead of
exclude-sender flooding) are orthogonal axes not composed here. Ring
density is relative to n (a 1-ring at n=3 is the mesh).

## Verdict

Labelled **Measured**: an opt-in topology-bound honest block channel
exists in netsim, pinned byte-identically to the default model when
the graph is the mesh, and its effect at gossip-topology densities is
quantified above — at ring:1 and rand:3 the honest chain stays common
-prefix at depth 20 in every run, at the cost of shorter final chains
(296/336 vs 323/357) and higher rollback pressure (259/124/115 vs
75/71), deepest rollback 3 ≤ k. The block graph is a pure function of
(seed, config) and the registration channel is untouched. No security
claim beyond these observed figures.