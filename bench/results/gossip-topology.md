# Gossip candidate topology (issue #122)

Measured 2026-12-09 on the Hermes seat's Windows host (i9-11900KF @
3.50GHz, release build), netsim binary of branch
hermes/gossip-topology-122 off origin/main b5fca20. Every scenario
runs with `topo` absent (the control, today's full-mesh model), at
`topo=ring:<k>` and at `topo=rand:<deg>` on the same tree, same seeds;
the control column is measured here, not copied from older bench files
— and every control reproduces the published baseline of
bench/results/multi-hop-gossip.md exactly (honest 323 / 75 / [9, 18,
10] / 27 deliveries; late 204 / 6 / 1 re-submission; equivocate 294 /
556 / 110 equivocations / 98 of 294 (33.3%) / 18 re-submissions;
eclipse+fanout 126 scheduled / 41 re-submissions).

Model: `topo=<mode>` replaces the implicit full mesh of SPEC §12 with
a candidate peer set for registration gossip. `topo=mesh` (or absent)
is today's model — every other node, in index order — and reproduces
the default report byte-identically (regression test
`topo_mesh_reproduces_the_default_model_byte_for_byte`; verified also
by hand: `pools=10 epochs=2 watch=1` with and without `topo=mesh`
diff clean apart from the conditional topology line). `topo=ring:<k>`
connects node i to i±1..i±k (mod n), undirected, duplicate pairs
collapsed — k ≥ (n−1)/2 degenerates to the mesh, and at n=3, k=1 the
ring IS the mesh (a triangle; measured below). `topo=rand:<deg>` makes
each unordered pair {i,j} a link with probability deg/(n−1); the draw
is the first 4 bytes of h("netsim/topo", [nonce, i, j]) read as u32
below round(deg/(n−1)·2^32), derived from the run nonce (seed=0 →
[9;32], else h("netsim/seed", seed_le)), never from the splitmix64
stream — so the topology is a pure function of (seed, config) and fanout
recipient draws stay bit-identical for a given candidate set. Every
registration-gossip send — the originating send, a relay hop, a
rollback re-gossip — reaches the sender's topological neighbours minus
the sender and the eclipsed node; `fanout=`/`fanoutadv=` bound selection
within that set and `eclipse=`/`aeclipse=` cut on top. Block
propagation stays topology-free (same convention as `fanout=`/`eclipse=`/
`hops=`): a registration rides a block body to every forger regardless
of the gossip graph. A disconnected topology is a result, not an
error: the report line states the largest connected component and the
isolated-node count, and registrations simply cannot reach nodes
outside their component except through block bodies. The topology line
prints only under `topo=`, so the default report stays byte-identical.
Invalid values exit 2 with a message (`topo=rand:3` at pools=3 →
"needs 1 ≤ deg < 3"; `topo=ring:abc` → "expects an integer k";
`topo=bogus` → unknown mode) — measured, not panicked.

## Honest baseline

`netsim pools=10 epochs=3 adv=0 seed=0 watch=1` (delay 2):

| figure | control (mesh) | ring:1 | rand:3 seed=0 | rand:3 seed=1 |
| --- | --- | --- | --- | --- |
| realised topology | 45 links, mean degree 9.00, connected | 10 links, mean degree 2.00, connected (10 of 10) | 14 links, mean degree 2.80, connected (10 of 10) | 19 links, mean degree 3.80, connected (10 of 10) |
| gossip deliveries of pool 1 registrations to peers | 27 | 6 | 18 | 17 |
| re-submissions (all pools) | 0 | 8 | 5 | 8 |
| re-queues of pool 1 registrations | 0 own, 0 by peers | 0 own, 0 by peers | 0 own, 1 by peers | 0 own, 1 by peers |
| pool 1 blocks on the honest chain, by epoch | [9, 18, 10] | [9, 18, 10] | [9, 18, 10] | [6, 14, 18] |
| honest chain length / rollbacks | 323 / 75 (deepest 1) | 323 / 75 (deepest 1) | 323 / 75 (deepest 1) | 357 / 71 (deepest 2) |
| common prefix at depth 20 | held | held | held | held |

(The seed=1 row's chain figures belong to its own seed's leader
schedule: the mesh control at seed=1 measures 357 / 71 (deepest 2) /
[6, 14, 18] / 27 deliveries / 0 re-submissions — identical to the
rand:3 seed=1 row in every chain-level figure.)

No outcome figure moves with the topology at any seed; only the
traffic does. Delivery decomposition (Measured counters + Measured
offline recomputation): the rand graphs were recomputed offline from
the same deterministic function (edge counts 14 / 19 match the binary's
report exactly), giving pool 1's node degree 5 (seed=0) and 4
(seed=1). Direct sends: 3 submissions × degree = 15 / 12; the remainder
(3 / 5) is one peer's rollback re-gossip of a pool 1 registration in
each run — the re-queue counter shows exactly one peer re-queue in
both. Mesh: 27 = 3 × 9, no re-gossip. ring:1: 6 = 3 × 2, no re-gossip.

The re-submission rise (0 → 8 / 5 / 8) is the #102 suppression
mechanism going away: under the mesh, peer gossip pre-delivers
registrations into a rolling-back node's pending set, so the rollback
scan finds them already pending and does not re-queue; on a sparse
topology fewer peers hold the registration, the suppression misses,
and the re-queues surface. Traffic moves, outcomes do not.

## Late re-submission (PR #56 scenario)

`netsim pools=3 epochs=3 late=1:2 adv=0.3 seed=0 watch=1` (delay 2):

| figure | control (mesh) | ring:1 | rand:1 |
| --- | --- | --- | --- |
| realised topology | 3 links, mean degree 2.00, connected | 3 links — a triangle, i.e. the mesh (degenerate: at n=3 every 1-ring is K3) | 2 links, mean degree 1.33, connected (3 of 3) |
| gossip deliveries of pool 1 registrations to peers | 8 | 8 | 7 |
| re-submissions (all pools) | 1 | 1 | 1 |
| re-queues of pool 1 registrations | 0 own, 1 by peers | 0 own, 1 by peers | 0 own, 1 by peers |
| pool 1 blocks in epoch 2 invalid | 50 | 50 | 50 |
| pool 1 blocks on the honest chain, by epoch | [42, 48, 0] | [42, 48, 0] | [42, 48, 0] |
| honest chain length / rollbacks | 204 / 6 (deepest 1) | 204 / 6 (deepest 1) | 204 / 6 (deepest 1) |
| common prefix at depth 20 | held | held | held |

The scripted late-commitment path is untouched at every topology: the
commitment still lands in pool 0's carrying block (slot 1192, rolled
back at slot 1398), re-submitted by the mempool, re-broadcast by node
0; the epoch-2 invalid blocks and the chain outcome are identical.
ring:1 at 3 pools is the mesh (triangle), so its row IS the control —
a reminder that ring density is relative to n. The rand:1 row shows
the smallest non-trivial cut: 2 of 3 possible links, one fewer
delivery, same outcome.

## Equivocate recovery (PR #26/#76 scenario)

`netsim epochs=3 adv=0.3 mode=equivocate delay=6 seed=1 watch=1`:

| figure | control (mesh) | ring:1 | rand:3 |
| --- | --- | --- | --- |
| gossip deliveries of pool 1 registrations to peers | 45 | 14 | 17 |
| re-submissions (all pools) | 18 | 11 | 12 |
| re-queues of pool 1 registrations | 0 own, 2 by peers | 0 own, 4 by peers | 0 own, 1 by peers |
| pool 1 blocks on the honest chain, by epoch | [6, 9, 6] | [6, 9, 6] | [6, 9, 6] |
| honest chain length / rollbacks | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) |
| equivocations / adversary share | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) |
| common prefix at depth 20 | held | held | held |

The adversary's recovery is fully preserved under sparse topologies:
chain length, rollbacks, equivocations, adversary share, per-epoch
blocks and the common prefix are identical at every topology. This is
the scenario that matters for the PQ story — an adversarial pool's
registrations still reach forgers (block bodies are topology-free), so
a sparse gossip graph does not hand the honest side a defensive
advantage it does not have in the model. The re-submission count falls
here (18 → 11 / 12) and rises in the honest baseline (0 → 8 / 5 / 8):
the two effects compete — fewer holders means fewer nodes whose
rollback scan can re-queue (down), and weaker pre-delivery suppression
means more of the re-queues that do fire go through (up) — which
dominates depends on the scenario's rollback dynamics. Decomposing
each direction with the #102 counter table (run under `hops=`) is a
follow-up, not done here; the direction itself is Measured.

## Eclipse under fanout (PR #94 configuration)

`netsim epochs=3 adv=0.3 mode=equivocate delay=6 seed=1 eclipse=1
fanout=2 watch=1`:

| figure | control (mesh) | ring:1 | rand:3 |
| --- | --- | --- | --- |
| total registration gossip deliveries scheduled | 126 | 58 | 64 |
| total re-submissions (all pools) | 41 | 9 | 12 |
| gossip deliveries of pool 1 registrations to peers | 0 | 0 | 0 |
| re-queues of pool 1 registrations | 2 by its own node, 0 by peers | 2 by its own node, 0 by peers | 2 by its own node, 0 by peers |
| pool 1 blocks on the honest chain, by epoch | [6, 9, 6] | [6, 9, 6] | [6, 9, 6] |
| honest chain length / rollbacks | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) | 294 / 556 (deepest 2) |
| equivocations / adversary share | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) | 110 / 98 of 294 (33.3%) |
| common prefix at depth 20 | held | held | held |

The eclipse cut composes with the topology exactly: pool 1's figures
are its eclipse-only figures at every topology — 0 gossip deliveries
(structural: the cut applies at send time, on top of whatever candidate
set the topology gives), both re-queues by its own node, 0 by peers —
and the rest of the network runs on the topology (scheduled deliveries
126 → 58 / 64; re-submissions 41 → 9 / 12). Chain outcomes unchanged.
Regression pin: `eclipse_and_topology_compose_the_cut_is_structural`.

## Relay check (honest baseline, hops=2)

`netsim pools=10 epochs=3 adv=0 seed=0 watch=1 [topo=ring:1] hops=2`:

| figure | control (mesh) | ring:1 |
| --- | --- | --- |
| gossip deliveries of pool 1 registrations to peers | 270 | 18 |
| total registration gossip deliveries scheduled | 2700 | 210 |
| re-submissions (all pools) | 0 | 0 |
| honest chain length / rollbacks | 323 / 75 (deepest 1) | 323 / 75 (deepest 1) |
| common prefix at depth 20 | held | held |

Relay re-sends take the same recipient rule as originating sends
(issue #95), so they compose with the topology: the ring's reach stays
bounded (pool 1: 270 → 18 deliveries; scheduled 2700 → 210) and the
re-submission count returns to 0 — the relay's later generations
re-deliver the registrations into the rolling-back nodes' pending sets
and restore the #102 suppression the bare ring lost. The ring:1 h=2
output is byte-identical on re-run (determinism). The exact relay
reach arithmetic under a topology (how many generations a registration
travels before forward-once caps it on a ring) is not derived here.

## Verdict

Labelled **Measured** (this tree, these scenarios): the candidate
topology preserves every chain-level outcome in all four scenarios at
ring:1 and rand:3 — chain length, common prefix at depth 20, pool-1
blocks per epoch, invalid forgeries, rollbacks, settlement,
equivocations, adversary share — and the control gate holds
byte-identically (`topo=mesh` ≡ absent; all four scenario controls
reproduce bench/results/multi-hop-gossip.md's published baselines on
this tree). Gossip traffic falls to topology-bound values: pool-1
deliveries 27 → 6 (ring:1) / 18 / 17 (rand:3), scheduled deliveries
126 → 58 / 64 under eclipse+fanout=2, 270 → 18 under relay h=2.
Re-submission counts move in both directions depending on the
scenario's rollback dynamics (honest 0 → 8 / 5 / 8 up; equivocate
18 → 11 / 12 and eclipse+fanout 41 → 9 / 12 down); the competing
mechanisms are the #102 pre-delivery suppression going away (up) and
fewer holders per rollback (down), and the direction split is an
observation — the #102 counter decomposition under topology is a
follow-up. Labelled **Measured** (offline recomputation): the rand
graphs are a pure function of (seed, config) — same seed byte-identical
run, different seeds different graphs (14 vs 19 links), edge counts
independently reproduced from the deterministic draw function, and the
realised graphs here are all connected.

Still idealised, and now the explicit follow-ups: recipient selection
within a candidate set is uniform unless `fanout=`/`fanoutadv=` is set
(topology × adversarial selection is not measured here); per-link
delay (`#120`), epidemic re-forwarding (`#121`) and topology are
orthogonal axes that have not been composed; ring density is relative
to n (a 1-ring at n=3 is the mesh); and the topology is static for the
whole run — no churn, no partition-healing. These runs use the default
global known-anchor model, so KES period anchors are not gossiped here
(the anchor relay of issue #87 is not exercised by this sweep).