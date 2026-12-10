# ShortVote finality certificate under registration eclipse (issue #142)

Measured 2026-12-09 on the Hermes Windows seat (rustc 1.100.0, release
build) with the netsim binary of origin/main `8f256fa`. Scenario setup is
the `bench/results/finality-cert.md` configuration: `pools=10 epochs=3`
(7,200 slots), `delay=2`, k=20, settle=20, round=20, vdepth=2 (the last
four are `Params::small` defaults), `fin=1 finsv=1`.

## Step 1 — model (stated from the code before running)

What `eclipse=1` cuts (`src/bin/netsim.rs:236-258, 872, 976-993`;
`bench/results/gossip-eclipse.md`): pool 1's node off from **registration
gossip, both directions** — it never gossips its mempool submissions or
rollback re-queues to peers (netsim.rs:993), and inbound registration
gossip for it is dropped (netsim.rs:872).

What it does not cut: block propagation (a registration carried in a block
body reaches every node with the block, and rollback re-queues happen
independently per node, issue #76); vote delivery and casting (the
`finsv=1` certificate is built from full votes every node receives,
netsim.rs:131); KES period anchors (not gossiped in this simulator at all —
a global known-anchor list is offered to every forger, so the registration
eclipse does not touch them).

Standing ShortVote idealisation: per-seat period anchors are **registered at
startup** — every seat's anchor for every vote period is in `vote::AnchorBook`
before slot 0, first valid anchor wins (netsim.rs:127-131). This packet does
not test anchor delivery (that is the `aeclipse=` path, issue #87; not used
here).

Predictions before running: chain outcomes and finality figures identical
between control and eclipse runs (the certificate's inputs are votes and
startup anchors, neither cut; the eclipsed pool's registrations still land
via block bodies); only the eclipse counters move (gossip deliveries of
pool 1 registrations to peers to 0; re-queues shift from peers to pool 1's
own node). Risk area: the late-commitment starvation mechanism
(gossip-eclipse.md "Late scenario") — predicted not to fire with default
parameters.

## Step 2 — control reproduction at `8f256fa` (no eclipse, `fin=1 finsv=1`)

Published figures from `bench/results/finality-cert.md` (short-vote cert
rows), measured at tree `21bb73f`; this table re-runs the same five
configurations at `8f256fa`. All figures Measured on this host.

| scenario | published | measured at 8f256fa | drift |
|---|---|---|---|
| honest, seed 0 | 319 of 323; 60.3 (52); 319/319; 2,270 fin; 6,485 B; 2,270/0 | 319 of 323; 60.3 (52); 319/319; 2,270 fin; 6,447 B; 2,270/0 | evidence −38 B |
| honest, seed 1 | 353 of 357; 55.6 (50); 353/353; 2,460 fin; 6,462 B; 2,460/0 | 353 of 357; 55.6 (50); 353/353; 2,460 fin; 6,494 B; 2,460/0 | evidence +32 B |
| honest, seed 2 | 331 of 335; 58.5 (51); 331/331; 2,370 fin; 6,504 B; 2,370/0 | 331 of 335; 58.5 (51); 331/331; 2,370 fin; 6,451 B; 2,370/0 | evidence −53 B |
| 20% private-chain, seed 0 | 257 of 260; 70.8 (62); 257/257; 1,737 fin; 6,424 B; 1,737/0 | 257 of 260; 70.8 (62); 257/257; 1,737 fin; 6,431 B; 1,737/0 | evidence +7 B |
| 30% coordinating equivocator, seed 0 | 2 of 245; 131.0 (168); 2/6; 23 fin; 5,757 B; 1,678/1,655 | 2 of 245; 131.0 (168); 2/162; 33 fin; 5,252 B; 1,658/1,625 | PR #78 drift, below |

Column order: fin-settled of final chain; fin latency mean (median);
finalized height min/max; finalizations; mean evidence per finalization;
proof attempts/failed. Finality safety held in all five runs; common prefix
at depth 20 held in the four non-partition runs and is VIOLATED in the
equivocator run (6,400 disagreeing slots), as published.

Drift attribution (bisected, Measured):

- Every chain outcome reproduces exactly at `8f256fa`: finalized heights,
  fin-settled counts, latency means and medians, finalization counts, proof
  counts, common prefix. The only honest/private-chain drift is the mean
  evidence bytes: −38 / +32 / −53 / +7 B (−0.8% to +0.5%), non-systematic.
- The evidence drift is introduced by PR #78 (per-node mempools): honest
  seed 0 gives 6,485 B (the published figure) at `21bb73f`, the tree the
  published table was measured on, and 6,447 B at `91ffeba` (PR #78 merged)
  — the same 6,447 B as current main. Stable from #78 onward.
- The equivocator row's larger drift (heights 2–6 → 2–162, finalizations
  23 → 33, proofs 1,678/1,655 → 1,658/1,625) is the same PR #78 bisect and
  is already recorded in `docs/SPEC.md` §12 ("the exact-target 30% partition
  figures above (heights 2–6) predate PR #78; on main 91ffeba the same run
  gives heights 2–162 (1,625 of 1,658 proofs failed)"). The current-main
  figures measured here match that record exactly.

Why per-node mempools change the certificate's evidence bytes while leaving
every chain outcome identical is not investigated here — recorded as
observed drift, bisected, not explained (Gap).

## Step 3 — eclipse runs (pending)

## Findings (pending)
