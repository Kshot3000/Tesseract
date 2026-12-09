# Descendant-support finality certificates and stake-proportional seats

Measured 2026-12-09 on this VM (AMD EPYC 9D25, shared, release build) at
main 91ffeba plus this change. Same scenario as `finality-cert.md`:
`netsim pools=10 epochs=3 delay=2`, k = 20, settle = 20, round = 20 slots,
vdepth = 2, seed 0 unless stated.

Two additions to `netsim`, both opt-in; the defaults reproduce every
published run:

- `findesc=1` (with `fincert=1` or `finsv=1`): the certificate counts a
  round vote for a block *or any descendant* toward that block, which is
  GRANDPA's rule and the tally path's rule. The node certifies the
  highest block whose supporters hold more than 2/3 of stake (the block
  the tally picks). Each ballot carries the block it signs
  (`vote::Support`, +32 B); the verifier checks the signature on that
  block and that the block descends from the target in its own store.
  The Telescope hashes stay keyed by the target, so a seat cannot grind
  its choice of descendant; one vote per seat per round still holds.
- `seats=<S>`: S committee seats dealt to pools in proportion to stake
  (largest remainder), each seat carrying an equal share of its pool's
  stake. The default is one seat per pool. With one seat per pool the
  30% adversary is a single seat, so a certificate (which counts seats)
  and the 2/3 trigger (which counts stake) disagree. That distorted the
  `finality-cert.md` partition runs. At `seats=40` the adversary holds
  12 seats, the Telescope parameters are n_p 27, n_f 13, chain length
  125, starts 96,325, and the model soundness is -128.0 bits, the
  production target, against -64.1 bits at 10 seats.

## 40 stake-proportional seats

Finalized height is min / max over honest nodes, and latency is the mean
time to finalization in slots. Evidence is the mean bytes per finalization.
"Proofs" means failed of attempted.

| Scenario | Path | Finality safety | Finalized height | Finalizations | Latency | Evidence | Proofs |
|---|---|---|---|---|---|---|---|
| honest, seed 0 | tally | held | 319 / 319 | 2,270 | 60.3 | 51,840 | n/a |
| honest, seed 0 | exact-block cert | held | 319 / 319 | 2,270 | 60.3 | 46,499 | 0 / 2,270 |
| honest, seed 0 | descendant cert | held | 319 / 319 | 2,270 | 60.3 | 47,828 | 0 / 2,270 |
| honest, seed 0 | descendant cert, short votes | held | 319 / 319 | 2,270 | 60.3 | 25,116 | 0 / 2,270 |
| honest, seed 1 | tally / exact / descendant / short | held | 353 / 353 | 2,460 | 55.6 | 51,840 / 46,583 / 48,051 / 25,232 | 0 failed |
| honest, seed 2 | tally / exact / descendant / short | held | 331 / 331 | 2,370 | 58.5 | 51,840 / 46,522 / 47,860 / 25,133 | 0 failed |
| 20% private chain | tally | held | 257 / 257 | 1,746 | 70.6 | 51,840 | n/a |
| 20% private chain | exact-block cert | held | 257 / 257 | 1,737 | 70.8 | 45,795 | 0 / 1,737 |
| 20% private chain | descendant cert (full / short) | held | 257 / 257 | 1,746 | 70.6 | 47,343 / 24,862 | 0 / 1,746 |
| 20% coordinating equivocator | tally | held | 82 / 82 | 253 | 211.6 | 48,766 | n/a |
| 20% coordinating equivocator | exact-block cert | held | 81 / 81 | 135 | 317.8 | 43,310 | 0 / 135 |
| 20% coordinating equivocator | descendant cert (full / short) | held | 82 / 82 | 253 | 211.6 | 46,130 / 24,229 | 0 / 253 |
| 30% coordinating equivocator | tally | held | 3 / 243 | 932 | 112.3 | 51,673 | n/a |
| 30% coordinating equivocator | exact-block cert | held | 2 / 243 | 888 | 131.0 | 36,285 | 0 / 888 |
| 30% coordinating equivocator | descendant cert (full / short) | held | 3 / 243 | 932 | 112.3 | 37,220 / 19,572 | 0 / 932 |
| 33% coordinating equivocator | tally | held | 0 / 268 | 1,010 | n/a | 51,840 | n/a |
| 33% coordinating equivocator | descendant cert | held | 0 / 268 | 1,010 | n/a | 36,971 | 0 / 1,010 |
| 41% coordinating equivocator | tally | **VIOLATED** | 243 / 275 | 1,779 | n/a | 51,764 | n/a |
| 41% coordinating equivocator | descendant cert | **VIOLATED** | 243 / 275 | 1,779 | n/a | 37,258 | 0 / 1,779 |
| 45% coordinating equivocator | tally | **VIOLATED** | 247 / 272 | 1,754 | n/a | 51,805 | n/a |
| 45% coordinating equivocator | descendant cert | **VIOLATED** | 247 / 272 | 1,754 | n/a | 38,449 | 0 / 1,754 |

Common prefix at depth 20 held in the honest and private-chain runs and
was violated in every coordinating run, on every path. The certificate
changes the finality evidence, not the Praos split underneath it.

## 10 seats, one per pool (the published configuration)

| Scenario | Path | Finalized height | Finalizations | Latency | Proofs failed |
|---|---|---|---|---|---|
| 30% coordinating | tally | 3 / 243 | 932 | 112.3 | n/a |
| 30% coordinating | exact-block cert | 2 / 162 | 33 | 131.0 | 1,625 of 1,658 |
| 30% coordinating | descendant cert (full and short) | 3 / 162 | 37 | 379.0 | 1,705 of 1,742 |
| 20% coordinating | tally / descendant cert | 82 / 82 | 253 | 211.6 | 0 of 253 |
| 20% coordinating | exact-block cert | 81 / 81 | 135 | 317.8 | 0 of 135 |
| 41% / 45% coordinating | tally | VIOLATED (243 / 275, 247 / 272) | 1,779 / 1,754 | n/a | n/a |
| 41% / 45% coordinating | descendant cert | held (0 / 198, 0 / 190) | 5 / 5 | n/a | 3,135 of 3,140 / 3,173 of 3,178 |

The honest and private-chain runs at 10 seats are identical across all
four paths, with the same heights and latencies as the 40-seat table, and
no proof failed.

At 10 seats, a branch backed by more than 2/3 of stake can still have
fewer supporting seats than the Telescope's n_p = 7. The adversary's one
seat carries 30% to 45% of stake. So the certificate path refuses
finalizations the tally makes: it stalls at 30%, and it seems "safer" at
41% and 45%. Both effects come from the seat/stake mismatch, not from the
certificate rule. With stake-proportional seats they disappear.

**Drift recorded.** The exact-block certificate's 30% partition result in
`finality-cert.md` (heights 2 to 6, 1,655 of 1,678 proofs failed) was
measured before PR #78 (per-node mempools). The same command on main
91ffeba gives heights 2 to 162 with 1,625 of 1,658 failed. A rebuild at
56a9161, the commit before #78, reproduces 2 to 6, so the change comes
from that simulator change, not from the certificate code. The tally path
is unchanged (3 / 243).

## Findings

- **Descendant-support certificates finalize exactly what the tally
  finalizes.** With stake-proportional seats, all nine scenarios match the
  tally path: finalized heights, number of finalizations and latency are
  identical, and 0 of 24,605 proofs failed (14,574 with full votes, 10,031
  with short votes). They match where the tally
  breaks too: at 41% and 45% both violate finality safety the same way. A
  certificate is evidence for the tally's decision. It does not change
  which decision is safe, so it is not a stronger rule.
- **The draft 0.5 "stall under partition" was mostly an artefact.**
  With stake-proportional seats, even the exact-block certificate
  finalizes the larger half's branch at 30% (2 to 243). What remains is
  a cost, not a stall: under partition the exact-block path makes fewer
  finalizations (135 against 253 at 20%, 888 against 932 at 30%) and is
  slower (317.8 against 211.6 slots at 20%, 131.0 against 112.3 at 30%).
  Descendant support removes that cost.
- **Evidence.** Short-vote descendant certificates are 19.6 to 25.2 KB per
  finalization at 40 seats, against 48.8 to 51.8 KB for the round's full
  vote collection: about half. Full-vote certificates save little at
  this committee size, because a 40-seat certificate reveals most of the
  committee. The 500-seat compression in `vote-cert.md` is not claimed
  here.

Labels: Measured, in this simulator, on one network model and seed 0
(honest seeds 0 to 2). Not evidence of security. The certificate's
soundness is still the union-bound argument labelled Gap in SPEC §12. In
the runs above the ancestry check used the verifier's own block store;
the next section replaces it with shipped headers (issue #88).

## Justifications: verifying without the block store (issue #88)

Measured 2026-12-09 at main 165ef39 plus this change, same scenarios,
`seats=40`. A descendant certificate now travels with a *justification*
(`src/justification.rs`): the distinct headers on the path from each
ballot's voted block back to the certified block, the certified block
excluded, as GRANDPA's `votes_ancestries`. `netsim findesc=1` verifies
every certificate against an ancestry oracle built from those headers
alone (the verifier hashes each header itself and follows `prev` links),
never against its own store, and reports the headers and bytes shipped.

Decisions do not change. In all 20 runs (full and short votes over the
nine scenarios, plus two runs with anchored KES headers) the finalized
heights, finalizations, latency and safety verdicts are line-for-line
identical to the store-based runs above, and 0 of 32,350 proofs failed.

| Scenario | Headers per finalization, mean (max) | Justification B, mean | Short-vote cert + justification B | All supporting votes + justification B |
|---|---|---|---|---|
| honest, seed 0 | 0.10 (1) | 189 | 25,305 | 53,309 |
| honest, seed 1 | 0.07 (1) | 135 | 25,368 | 53,255 |
| honest, seed 2 | 0.09 (1) | 181 | 25,314 | 53,301 |
| private chain 20% | 0.13 (2) | 261 | 25,123 | 52,669 |
| coordinate 20% | 1.29 (14) | 2,489 | 26,717 | 52,381 |
| coordinate 30% | 0.05 (1) | 93 | 19,665 | 37,482 |
| coordinate 33% | 0.02 (1) | 50 | 19,492 | 37,234 |
| coordinate 41% | 0.02 (1) | 48 | 19,640 | 37,419 |
| coordinate 45% | 0.02 (1) | 37 | 20,251 | 38,751 |
| honest, seed 0, anchored KES | 0.10 (1) | 123 | 25,251 | 53,243 |
| coordinate 30%, anchored KES | 0.05 (1) | 61 | 19,596 | 37,450 |

Headers are the simulator's (mean 1,928 B with plain hash KES, 1,246 B
anchored). Full-vote certificates plus justification are 37.0 to
48.6 KB. The last column counts every supporting vote as a full vote
with its block, as in the evidence column above.

- **Justifications are almost free.** Votes are cast `vdepth` = 2 blocks
  behind the tip and the node certifies the highest block a supermajority
  supports, so nearly every ballot is for the certified block itself.
  About 1% or less of the short-vote certificate's bytes ship as headers, except
  at 20% coordinating, where the larger half's votes spread over up to 14
  blocks past the target and headers are 9% of the total.
- **Bound.** The headers are at most the distance from the target to the
  highest voted block, once each, so a justification costs
  `headers × header size`. At the production anchored header (1,598 B,
  `header-sizes.md`), 14 headers would be about 22 KB: Estimate.

Labels: Measured, in this simulator, on one network model. The oracle
checks hash linkage only; header signatures are not re-checked, because
ancestry is all a certificate needs (a forged link needs a hash
collision). Not evidence of security.
