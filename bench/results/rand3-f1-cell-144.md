# The unmeasured combined-gossip cell: fanoutadv=1 at topo=rand:3 (issue #144)

Measured 2026-12-09 on the Hermes seat's Windows host (i9-11900KF @
3.50GHz, release build), netsim binary of branch
`hermes/combined-gossip-cell-144` off origin/main `8f256fa` (the merge of
#141 — the #134 matrix itself). `git diff bb4692a..8f256fa -- src` is empty:
no simulator code changed between the #134 verification tree and this one.
Driver `scripts/combined_cuts_144.py` (extends the #134 runner's CONFIGS),
tables `scripts/rand3_f1_144_tables.py`, raw records
`bench/results/combined-144-rand3-f1.jsonl` (24 runs, every rc=0, 21.7–24.1 s
each, 6 parallel workers). Every figure below is **Measured** on this tree
unless explicitly labelled as a published figure it reproduces. No simulator
code was changed: the composition is measured, not built.

Model (stated on issue #144 before running): the combined cut composes
topology-first — the candidate set is `topo.adj[from]` minus eclipsed nodes,
in index order — then adversarial selection within that set (pending-set
holders first, index order, non-holders after, truncated to f). The bound
bites only under the guard `f < peers.len()`. At rand:3 the recorded mean
degrees are 2.80 (s0), 3.80 (s1) and 4.40 (s2), so
`fanoutadv=1` bites at every node of degree ≥ 2: each biting send reaches
exactly one peer, the one that minimises distinct new holders. The
adversarial path consumes no RNG draws, so the realised graphs are identical
across f values. Standing idealisation: block propagation remains
topology-free — this is a registration-gossip test, not a topology-bound
block channel.

## Step 2 — controls reproduce exactly, no drift

All 18 rand:3 controls (topo-only, fanoutadv=2, fanoutadv=3 × honest and
equivocate × seeds 0/1/2) re-run on this tree: every metric field identical
to the published `combined-134-post137.jsonl` records (checked field-by-field
programmatically), and identical to the published tables in
`combined-gossip-cuts.md`. Zero drift, as the empty src diff predicts. The
realised graphs match too: s0 14 links / mean degree 2.80, s1 19 links / 3.80,
s2 22 links / 4.40, connected 10 of 10 in every run.

## Step 3 — the six f=1 cells beside their same-seed controls

Honest (`pools=10 epochs=3 adv=0 watch=1`, delay 2; "scheduled" is absent
for topo-only rows because the fanout line is only printed under a bound):

| config | deliveries p1 | scheduled | re-sub | own-rec | re-queues own/peer | invalid p1 | pool-1 blocks/epoch | chain/rollbacks | prefix |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| rand3 s0 — topo only | 18 | — | 5 | 1 | 0/1 | 0 | [9, 18, 10] | 323/75 (d1) | held |
| rand3 s0 — f=1 | 3 | 36 | 6 | 4 | 0/0 | 0 | [9, 18, 10] | 323/75 (d1) | held |
| rand3 s0 — f=2 | 6 | 69 | 6 | 2 | 0/0 | 0 | [9, 18, 10] | 323/75 (d1) | held |
| rand3 s0 — f=3 | 9 | 90 | 4 | 1 | 0/0 | 0 | [9, 18, 10] | 323/75 (d1) | held |
| rand3 s1 — topo only | 17 | — | 8 | 1 | 0/1 | 0 | [6, 14, 18] | 357/71 (d2) | held |
| rand3 s1 — f=1 | 4 | 45 | 15 | 4 | 0/1 | 0 | [6, 14, 18] | 357/71 (d2) | held |
| rand3 s1 — f=2 | 8 | 69 | 6 | 2 | 0/1 | 0 | [6, 14, 18] | 357/71 (d2) | held |
| rand3 s1 — f=3 | 12 | 105 | 8 | 1 | 0/1 | 0 | [6, 14, 18] | 357/71 (d2) | held |
| rand3 s2 — topo only | 15 | — | 1 | 0 | 0/0 | 0 | [12, 18, 9] | 335/102 (d1) | held |
| rand3 s2 — f=1 | 4 | 35 | 5 | 3 | 1/0 | 0 | [12, 18, 9] | 335/102 (d1) | held |
| rand3 s2 — f=2 | 6 | 64 | 2 | 0 | 0/0 | 0 | [12, 18, 9] | 335/102 (d1) | held |
| rand3 s2 — f=3 | 9 | 87 | 1 | 0 | 0/0 | 0 | [12, 18, 9] | 335/102 (d1) | held |

Equivocate (`epochs=3 adv=0.3 mode=equivocate delay=6 watch=1`):

| config | deliveries p1 | scheduled | re-sub | own-rec | re-queues own/peer | invalid p1 | equiv/adversary | pool-1 blocks/epoch | chain/rollbacks | prefix |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| rand3 s0 — topo only | 18 | — | 6 | 2 | 0/1 | 0 | 128 / 112 of 294 (38.1%) | [7, 12, 11] | 294/628 (d2) | held |
| rand3 s0 — f=1 | 3 | 37 | 7 | 5 | 0/0 | 0 | 128 / 112 of 294 (38.1%) | [7, 12, 11] | 294/628 (d2) | held |
| rand3 s0 — f=2 | 6 | 69 | 6 | 2 | 0/0 | 0 | 128 / 112 of 294 (38.1%) | [7, 12, 11] | 294/628 (d2) | held |
| rand3 s0 — f=3 | 9 | 93 | 5 | 2 | 0/0 | 0 | 128 / 112 of 294 (38.1%) | [7, 12, 11] | 294/628 (d2) | held |
| rand3 s1 — topo only | 17 | — | 12 | 5 | 0/1 | 0 | 110 / 98 of 294 (33.3%) | [6, 9, 6] | 294/556 (d2) | held |
| rand3 s1 — f=1 | 6 | 54 | 24 | 8 | 2/1 | 0 | 110 / 98 of 294 (33.3%) | [6, 9, 6] | 294/556 (d2) | held |
| rand3 s1 — f=2 | 8 | 77 | 13 | 5 | 0/1 | 0 | 110 / 98 of 294 (33.3%) | [6, 9, 6] | 294/556 (d2) | held |
| rand3 s1 — f=3 | 12 | 116 | 15 | 5 | 0/1 | 0 | 110 / 98 of 294 (33.3%) | [6, 9, 6] | 294/556 (d2) | held |
| rand3 s2 — topo only | 15 | — | 0 | 0 | 0/0 | 0 | 132 / 113 of 317 (35.6%) | [7, 16, 1] | 317/648 (d3) | held |
| rand3 s2 — f=1 | 4 | 37 | 7 | 3 | 0/1 | 0 | 132 / 113 of 317 (35.6%) | [7, 16, 1] | 317/648 (d3) | held |
| rand3 s2 — f=2 | 6 | 62 | 1 | 0 | 0/0 | 0 | 132 / 113 of 317 (35.6%) | [7, 16, 1] | 317/648 (d3) | held |
| rand3 s2 — f=3 | 9 | 84 | 0 | 0 | 0/0 | 0 | 132 / 113 of 317 (35.6%) | [7, 16, 1] | 317/648 (d3) | held |

Structural checks (auto-verified by `scripts/rand3_f1_144_tables.py` against
the same-seed topo-only controls): all 18 bound rows — the six new f=1 rows
plus the twelve reproduced f=2/f=3 rows — are identical to their same-seed
topo-only control on the checked recorded chain fields (chain length,
rollback count, deepest rollback, per-epoch pool-1 block counts, pool-1
invalid count, blocks forged / multi-leader slots, and common-prefix depth,
verdict and disagreeing slots), and the equivocate rows additionally
identical on the full equivocation tuple (count, adversary blocks,
denominator and share). "invalid p1" is the watched pool's count; the
extractor does not record a global invalid total. **Measured.**

## Headline: the smallest adversarial bound moves no recorded chain figure

The six f=1 rand:3 cells — the smallest bound measured at rand:3, biting
at every node of degree ≥ 2 — move only the recorded registration-gossip
traffic counters, none of the checked recorded chain-level figures:

- Deliveries fall to the lowest bound in every cell: honest 3/4/4 (s0/s1/s2)
  against f=2's 6/8/6, f=3's 9/12/9 and topo-only's 18/17/15; equivocate
  3/6/4 against the same columns. Each biting send reaches one recipient;
  the aggregate still varies by seed and scenario, so these rows do not
  establish a topology-independent delivery floor.
- Re-submissions rise at every seed (honest 5→6, 8→15, 1→5; equivocate
  6→7, 12→24, 0→7), own-recovery rises (honest 1/1/0 → 4/4/3; equivocate
  2/5/0 → 5/8/3), and own-node re-queues after rollbacks appear only at f=1
  (honest s2 1/0; equivocate s1 2/1). Holder-first selection is the rule
  in the code when a holder is among the candidates, but per-send recipient
  choices were not recorded, so the counters alone do not prove that
  mechanism for any particular re-queue.
- Chain length, rollbacks, deepest rollback, per-epoch pool-1 blocks,
  pool-1 invalid count, blocks forged / multi-leader slots and
  common-prefix fields are identical to the same-seed topo-only controls
  in all six cells, as is the full equivocation tuple in the three
  equivocate cells
  (294/628 d2, 294/556 d2, 317/648 d3 in equivocate; 323/75 d1, 357/71 d2,
  335/102 d1 in honest). The PR #141 matrix's invariance extends to the
  smallest bound.

## Prediction vs observed (the step-1 comment, kept honest)

Predicted before running: deliveries fall, re-submissions rise, own-recovery
rises or holds, chain figures do not move, controls reproduce exactly. All
observed. One prediction was wrong: scheduled sends were predicted to rise;
observed, they fall to roughly half the f=2 figures (honest 36/45/35 against
69/69/64; equivocate 37/54/37 against 69/77/62). "Scheduled" counts
recipients queued, not send events: a biting f=1 send queues one recipient
where f=2 queues two, but non-biting sends and any change in the number of
originating/re-gossip sends also enter the aggregate, and that send count
was not recorded. The honest ring:1 f=1 rows in the #134 matrix show the
same direction (37/44/34 scheduled against f=2's 76/86/64); the step-1
comment should have read "scheduled falls, re-sub rises".

## What this does not show

- No claim beyond this model: honest/equivocate at 10 pools, 3 epochs and
  fixed delays (2 honest / 6 equivocate). Registration gossip is
  topology-bound, but block propagation remains topology-free. The
  invariance covers the figures recorded here; it is not a proof about
  Cardano or Midnight.
- Identical recorded chain figures are not identical block identities or
  convergence timing — those were not recorded (same scope limit as #134).
- The per-node guard-bite pattern was not recorded; only aggregate counts.
  Which specific nodes received the f=1 send at each step is a Gap, not
  measured here.