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

## Step 3 — eclipse runs: 9 scenario×seed pairs, control vs eclipse=1

Method: per pair, a control run (`watch=1`, attributes the counters
without cutting) and an eclipse run (`eclipse=1`), both `fin=1 finsv=1`,
same tree and binary. The binary was verified to carry the eclipse model
(the first batch of these runs was invalidated and re-run: it had been
built at an older bisect checkout whose netsim silently ignores unknown
flags, so `eclipse=1` was a no-op there — no result from that batch is
used; every figure below comes from the verified binary). Determinism
spot-check: `ecl-equiv-s1` re-run byte-identical.

Cross-check against the published eclipse model (`gossip-eclipse.md`):
the honest seed-0 control reports 27 gossip deliveries of pool 1
registrations (the published figure), and the honest seed-0 eclipse run
reports pool 1 blocks on the honest chain by epoch [9, 18, 10] with 1
re-queue by its own node — exactly the published eclipse column. The
eclipse model behaves as documented at this tree.

### Finality figures (control → eclipse=1), all Measured

| scenario, seed | finalized height min/max | finalizations | proofs failed/total | evidence B/finalization | fin latency mean (median) | common prefix |
|---|---|---|---|---|---|---|
| honest, 0 | 319/319 → 319/319 | 2,270 → 2,270 | 0/2,270 → 0/2,270 | 6,447 → 6,459 | 60.3 (52) → 60.3 (52) | held → held |
| honest, 1 | 353/353 → 353/353 | 2,460 → 2,460 | 0/2,460 → 0/2,460 | 6,494 → 6,464 | 55.6 (50) → 55.6 (50) | held → held |
| honest, 2 | 331/331 → 331/331 | 2,370 → 2,370 | 0/2,370 → 0/2,370 | 6,451 → 6,454 | 58.5 (51) → 58.5 (51) | held → held |
| 20% private-chain, 0 | 257/257 → 257/257 | 1,737 → 1,737 | 0/1,737 → 0/1,737 | 6,431 → 6,424 | 70.8 (62) → 70.8 (62) | held → held |
| 20% private-chain, 1 | 259/259 → 259/259 | 1,809 → 1,809 | 0/1,809 → 0/1,809 | 6,384 → 6,374 | 70.4 (63) → 70.4 (63) | held → held |
| 20% private-chain, 2 | 279/279 → 279/279 | 1,863 → 1,863 | 0/1,863 → 0/1,863 | 6,387 → 6,327 | 66.7 (57) → 66.7 (57) | held → held |
| 30% coord. equivocator, 0 | 2/162 → 2/59 | 33 → 23 | 1,625/1,658 → 1,645/1,668 | 5,252 → 5,873 | 131.0 (168) → 131.0 (168) | VIOLATED 6,400 → VIOLATED 6,400 |
| 30% coord. equivocator, 1 | 3/78 → 3/26 | 28 → 23 | 1,680/1,708 → 1,685/1,708 | 5,459 → 5,873 | 67.0 (59) → 67.0 (59) | VIOLATED 6,396 → VIOLATED 6,396 |
| 30% coord. equivocator, 2 | 2/154 → 2/2 | 14 → 9 | 1,700/1,714 → 1,720/1,729 | 5,365 → 6,368 | 31.5 (41) → 31.5 (41) | VIOLATED 6,659 → VIOLATED 6,659 |

Finality safety held in all 18 runs (0 conflicting-finalized slots, 0
refusals). Proof column order is failed/total.

### Eclipse counters (control → eclipse=1), all Measured

Pool 1 watched/eclipsed; "invalid" = blocks forged on a branch missing
the registration (never published).

| scenario, seed | gossip deliveries to peers | re-queues own/peers | invalid | pool 1 honest-chain blocks by epoch |
|---|---|---|---|---|
| honest, 0 | 27 → 0 | 0/0 → 1/0 | 0 → 0 | [9, 18, 10] → [9, 18, 10] |
| honest, 1 | 27 → 0 | 0/0 → 0/0 | 0 → 0 | [6, 14, 18] → [6, 14, 18] |
| honest, 2 | 27 → 0 | 0/0 → 1/0 | 0 → 0 | [12, 18, 9] → [12, 18, 9] |
| 20% private-chain, 0 | 27 → 0 | 0/0 → 0/0 | 0 → 0 | [9, 16, 22] → [9, 16, 22] |
| 20% private-chain, 1 | 36 → 0 | 0/1 → 0/0 | 0 → 0 | [6, 13, 10] → [6, 13, 10] |
| 20% private-chain, 2 | 27 → 0 | 0/0 → 0/0 | 0 → 0 | [9, 17, 8] → [9, 17, 8] |
| 30% coord. equivocator, 0 | 27 → 0 | 0/0 → 0/0 | 0 → 0 | [9, 15, 7] → [9, 15, 7] |
| 30% coord. equivocator, 1 | 27 → 0 | 0/0 → 0/0 | 0 → 11 | [6, 12, 10] → [6, 12, 0] |
| 30% coord. equivocator, 2 | 27 → 0 | 0/0 → 0/0 | 0 → 0 | [10, 15, 7] → [10, 15, 7] |

## Findings

- **Honest and 20% private-chain regimes (6 of 9 pairs): the registration
  eclipse changes nothing that finalizes.** Identical finalized heights,
  finalization counts, latency means and medians, zero failed proofs,
  common prefix held, and identical per-epoch block counts. Only the
  counters moved (gossip deliveries 27–36 → 0; re-queues shift to the
  eclipsed pool's own node or vanish), plus a small non-systematic drift
  in mean evidence bytes (−60 B to +12 B, ≤0.9%): the certificate's
  vote-set composition shifts slightly because registrations land through
  different paths, while every finality decision is unchanged. The step-1
  prediction held in these regimes — the eclipsed pool's own blocks are a
  complete registration channel for its own commitments (0 invalid blocks
  in all six pairs).
- **30% coordinating-equivocator partition (3 of 9 pairs): the eclipse
  changes what finalizes.** Max finalized height falls 162 → 59 (seed 0),
  78 → 26 (seed 1), 154 → 2 (seed 2); finalizations 33 → 23, 28 → 23,
  14 → 9; proof failures rise 1,625 → 1,645, 1,680 → 1,685, 1,700 →
  1,720; mean evidence per finalization rises 5,252 → 5,873, 5,459 →
  5,873, 5,365 → 6,368 B. The latency mean/median of what does finalize
  is unchanged in all three. Finality safety held everywhere; the common
  prefix is violated identically under control and eclipse per seed
  (6,400 / 6,396 / 6,659 slots) — the eclipse neither repairs nor worsens
  the underlying Praos split.
- **Mechanism, observed where the chain composition moved (seed 1):**
  under eclipse pool 1 forged 11 blocks on branches missing its
  registration (invalid, never published) and landed 0 epoch-3 blocks
  (control: 10); longest honest chain 246 → 236. This is the
  late-commitment risk area of step 1, realized under partition rather
  than through the scripted `late=` path: pool 1's own blocks stop being
  a complete registration channel when the network is split, because its
  blocks sit on the partitioned branch (reaching only its own half and
  subject to rollback) and gossip — the redundant carrier — is cut.
- **What this does and does not show.** In the honest and private-chain
  regimes the ShortVote finality certificate is insensitive to
  registration eclipse: its inputs (votes, startup-registered anchors)
  are uncut, and registrations land via block bodies. Under the
  coordinating-equivocator partition the certificate path is already
  fragile (1,625–1,700 failed proofs per control run — the
  exact-target stall of `finality-cert.md`), and the eclipse adds
  registration-delivery failures on top, so less finalizes. This is a
  compound-adversary observation (network split + eclipse of one pool)
  in a 10-seat toy simulator; it is not a claim that eclipse breaks
  finality in general. No tally-path comparison was run (out of packet
  scope), so no claim is made about tally vs certificate under eclipse.
  No security claim beyond: finality safety held in all 18 runs.
- **Gaps.** Anchor delivery under eclipse (`aeclipse=`) untested — the
  standing idealisation keeps anchors startup-registered; why partition
  certificate evidence rises (5,873/6,368 B) while finalizations fall is
  not dissected here; the tally path under eclipse unmeasured.
