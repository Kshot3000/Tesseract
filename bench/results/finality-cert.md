# Finality by Telescope certificate vs full vote collection (netsim)

Measured 2026-12-09 on this machine (AMD EPYC 9D25 126-Core Processor,
shared VM; rustc 1.99.0, release build) at the merged-tree head the
`fincert=1` wiring landed on. Raw output: the netsim runs below; the
same runs without `fincert=1` are the comparison.

Setup: `netsim`, pools=10, epochs=3 (7,200 slots), delay=2, k=20,
settle=20, round=20 slots, vdepth=2 — the same scenario as PR #49's
finality-latency runs. The tally runs reproduce PR #49's published
numbers exactly (honest fin-settled means 60.3 / 55.6 / 58.5 over
seeds 0–2; 20% private-chain 70.6), so the comparison is on one tree.

What `fincert=1` changes: at the finality decision only, a block
finalizes only when a Telescope certificate built from one round's
votes *for that exact block* verifies. The stake trigger is unchanged
(exact-target votes in the round must hold > 2/3 of stake), but
descendant votes no longer count toward ancestors. Vote transport and
casting are unchanged — each node builds the certificate from its own
collection. Parameters chosen at startup for this committee:
n_p 7, n_f 3, chain length u 56, starts 955, model soundness −64.1
bits, model failure −20.0 bits. That soundness is a toy figure for a
10-seat committee, not a production parameter; the soundness argument
remains the union bound labelled Gap in SPEC §12.

"Evidence per finalization" is what the deciding node rested on for
one finalization: the deciding round's full vote collection (tally),
or the certificate's encoded length (cert). A single vote is 1,620 B
at these vote-key parameters.

| scenario | path | fin-settled (of final chain) | fin latency mean (median) | finalized height min/max | finalizations | evidence per finalization | proof attempts / failed |
|---|---|---|---|---|---|---|---|
| honest, seed 0 | tally | 319 of 323 | 60.3 (52) | 319 / 319 | 2,270 | 12,960 B | — |
| honest, seed 0 | cert | 319 of 323 | 60.3 (52) | 319 / 319 | 2,270 | 12,585 B | 2,270 / 0 |
| honest, seed 1 | tally | 353 of 357 | 55.6 (50) | 353 / 353 | 2,460 | 12,960 B | — |
| honest, seed 1 | cert | 353 of 357 | 55.6 (50) | 353 / 353 | 2,460 | 12,539 B | 2,460 / 0 |
| honest, seed 2 | tally | 331 of 335 | 58.5 (51) | 331 / 331 | 2,370 | 12,960 B | — |
| honest, seed 2 | cert | 331 of 335 | 58.5 (51) | 331 / 331 | 2,370 | 12,622 B | 2,370 / 0 |
| 20% private-chain, seed 0 | tally | 257 of 260 | 70.6 (61) | 257 / 257 | 1,746 | 12,960 B | — |
| 20% private-chain, seed 0 | cert | 257 of 260 | 70.8 (62) | 257 / 257 | 1,737 | 12,465 B | 1,737 / 0 |
| 30% coordinating equivocator, seed 0 | tally | 3 of 245 | 112.3 (94) | 3 / 243 | 932 | 12,946 B | — |
| 30% coordinating equivocator, seed 0 | cert | 2 of 245 | 131.0 (168) | 2 / 6 | 23 | 11,160 B | 1,678 / 1,655 |
| honest, seed 0 | short-vote cert | 319 of 323 | 60.3 (52) | 319 / 319 | 2,270 | 6,485 B | 2,270 / 0 |
| honest, seed 1 | short-vote cert | 353 of 357 | 55.6 (50) | 353 / 353 | 2,460 | 6,462 B | 2,460 / 0 |
| honest, seed 2 | short-vote cert | 331 of 335 | 58.5 (51) | 331 / 331 | 2,370 | 6,504 B | 2,370 / 0 |
| 20% private-chain, seed 0 | short-vote cert | 257 of 260 | 70.8 (62) | 257 / 257 | 1,737 | 6,424 B | 1,737 / 0 |
| 30% coordinating equivocator, seed 0 | short-vote cert | 2 of 245 | 131.0 (168) | 2 / 6 | 23 | 5,757 B | 1,678 / 1,655 |

Short-vote certificates (`finsv=1`, added 2026-12-09, issue #67):
the certificate is built from `ShortVote`s verified against per-seat
period anchors registered at startup (a deployment would register
them in ledger state; here every seat's anchor for every vote period
is registered before slot 0). Findings:

- **Identical outcomes, ~half the evidence.** In every scenario the
  short-vote path reproduces the full-vote certificate's finalized
  heights, fin-settled counts and latency means exactly (to the
  printed digit), including the partition stall (same 1,678 attempts,
  same 1,655 failures, same heights 2–6). Evidence per finalization
  falls from ~12.5 KB to ~6.5 KB honest — the per-vote saving PR #41
  measured at the vote level, carried through the certificate. The
  500-seat compression (134 KB vs 260 KB) still does not appear at
  10 seats and is not claimed here; what appears is the constant
  per-vote factor.

Findings:

- **Honest and private-chain regimes: the paths are indistinguishable.**
  Same finalized heights, same fin-settled counts, latency means equal
  to within 0.2 slots, zero failed proofs in 8,837 attempts. The
  certificate costs ~3% less evidence per finalization at this scale
  (it carries the chain's ~7 distinct votes plus 116 B of chain
  overhead, against the round's ~8 collected votes). The large
  committee compression measured in `bench/results/vote-cert.md`
  (500 seats) does not appear at 10 seats, and is not claimed here.
- **Under the coordinating-equivocator partition the certificate path
  stalls where the tally path does not.** Each half's branch draws
  only its own half's exact-target votes — about half the committee,
  below the n_p the lottery parameters assume — so 1,655 of 1,678
  proof attempts fail and finalization stops at the pre-split prefix
  (heights 2–6), while the tally path's ancestor counting finalizes
  the larger half's branch (height 243). Finality safety held in
  both; depth-20 common prefix was violated in both (6,400
  disagreeing slots) — the certificate changes the finality evidence,
  not the underlying Praos split. Labelled as what it is: at toy
  committee size, exact-target certification is strictly more
  fragile under partition than ancestor-counted tallies. Whether
  descendant-support certificates (a vote for a descendant certifying
  its ancestors) close that gap is unmodelled.
