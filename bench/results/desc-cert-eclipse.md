# Descendant-support finality certificates under registration eclipse (issue #139)

Measured 2026-12-09 on the Hermes seat's Windows host (rustc 1.100.0,
release build) at origin/main `bb4692a`, worktree `tesseract-139`, branch
`hermes/desc-cert-eclipse-139`. 36 netsim runs, every run rc=0. netsim is
seed-deterministic: every published control figure below reproduced exactly
on this host, so the hardware difference from the EPYC VM that measured the
published tables does not move any figure here.

Question (issue #139): does a registration-gossip eclipse (`eclipse=1`,
pool 1) change what the descendant-support finality certificate path
(`findesc=1`, `seats=40`) finalizes, against the no-eclipse control?

## Model (stated before running — issue #139 comment)

`eclipse=<pool>` cuts one channel only: the named pool's node never gossips
its mempool submissions or rollback re-queues to peers, and drops all
inbound registration gossip (`submit_reg` returns early for an eclipsed
sender; `gossip_recipients` filters eclipsed recipients). Not cut: block
propagation (registrations ride block bodies), rollback re-queues (every
node re-queues independently; an eclipsed pool's own blocks are a complete
registration channel), vote casting/transport, the certificate path (built
from the node's own store, verified against shipped justification headers),
and KES anchors (not gossiped at all under the default `anchors=global`).
Prediction: chain outcomes identical control vs eclipse; only the eclipse
counters move by construction.

## Setup

Base: `netsim pools=10 epochs=3 delay=2 k=20 settle=20 round=20 vdepth=2
fin=1 seats=40 findesc=1`, plus one variant flag (`finsv=1` short votes /
`fincert=1` full votes), one cut flag (`watch=1` control / `eclipse=1`),
one scenario (none / `adv=0.2` / `adv=0.3 mode=coordinate`) and one seed
(0/1/2): 2 variants x 3 scenarios x 3 seeds x 2 cuts = 36 runs. Decision
figures are identical between the full- and short-vote variants in every
cell; the tables below quote the decision once and both variants' evidence.

## Step 2 — the control reproduces the published figures exactly

Every figure in `finality-desc.md`'s 40-seat table that this grid re-runs
matches at `bb4692a` with no drift:

| published (finality-desc.md) | re-measured here (control) |
|---|---|
| honest s0: 319/319, 2,270, 60.3, full 47,828 B / short 25,116 B, 0 failed | identical |
| honest s1: 353/353, 2,460, 55.6, 48,051 / 25,232 | identical |
| honest s2: 331/331, 2,370, 58.5, 47,860 / 25,133 | identical |
| honest s0 justification: 0.10 headers (max 1), 189 B, cert+just 25,305, all-votes 53,309 | identical |
| 20% private chain s0: 257/257, 1,746, 70.6, 47,343 / 24,862; just 25,123 | identical |
| 30% coordinating s0: 3/243, 932, 112.3, 37,220 / 19,572; just 19,665; prefix VIOLATED | identical |

Also unchanged from the published model: Telescope parameters (n_p 27,
n_f 13, chain length 125, starts 96,325, model soundness -128.0 bits),
honest chain 323 blocks / 75 rollbacks at seed 0 (cf. `gossip-eclipse.md`),
pool-1 blocks per epoch [9, 18, 10] at seed 0.

## Step 3 — eclipse runs side by side with the control

### Honest (no adversary)

| seed | cut | finalized height | finalizations | fin latency mean (med, max) | proofs failed | evidence B full / short | cert+just B short | prefix | safety | pool-1 blocks/epoch | gossip deliveries | re-queues own/peer | invalid |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0 | control (watch=1) | 319 / 319 | 2,270 | 60.3 (52, 167) | 0 / 2,270 | 47,828 / 25,116 | 25,305 | held | held | [9, 18, 10] | 27 | 0/0 | 0 |
| 0 | eclipse=1 | 319 / 319 | 2,270 | 60.3 (52, 167) | 0 / 2,270 | 47,617 / 25,006 | 25,195 | held | held | [9, 18, 10] | 0 | 1/0 | 0 |
| 1 | control (watch=1) | 353 / 353 | 2,460 | 55.6 (50, 157) | 0 / 2,460 | 48,051 / 25,232 | 25,368 | held | held | [6, 14, 18] | 27 | 0/0 | 0 |
| 1 | eclipse=1 | 353 / 353 | 2,460 | 55.6 (50, 157) | 0 / 2,460 | 47,878 / 25,142 | 25,277 | held | held | [6, 14, 18] | 0 | 0/0 | 0 |
| 2 | control (watch=1) | 331 / 331 | 2,370 | 58.5 (51, 177) | 0 / 2,370 | 47,860 / 25,133 | 25,314 | held | held | [12, 18, 9] | 27 | 0/0 | 0 |
| 2 | eclipse=1 | 331 / 331 | 2,370 | 58.5 (51, 177) | 0 / 2,370 | 48,084 / 25,250 | 25,431 | held | held | [12, 18, 9] | 0 | 1/0 | 0 |

### 20% private chain (adv=0.2, withhold)

| seed | cut | finalized height | finalizations | fin latency mean (med, max) | proofs failed | evidence B full / short | cert+just B short | prefix | safety | pool-1 blocks/epoch | gossip deliveries | re-queues own/peer | invalid |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0 | control (watch=1) | 257 / 257 | 1,746 | 70.6 (61, 181) | 0 / 1,746 | 47,343 / 24,862 | 25,123 | held | held | [9, 16, 22] | 27 | 0/0 | 0 |
| 0 | eclipse=1 | 257 / 257 | 1,746 | 70.6 (61, 181) | 0 / 1,746 | 47,733 / 25,066 | 25,327 | held | held | [9, 16, 22] | 0 | 0/0 | 0 |
| 1 | control (watch=1) | 259 / 259 | 1,809 | 70.4 (63, 194) | 0 / 1,809 | 47,289 / 24,834 | 25,086 | held | held | [6, 13, 10] | 36 | 0/1 | 0 |
| 1 | eclipse=1 | 259 / 259 | 1,809 | 70.4 (63, 194) | 0 / 1,809 | 46,952 / 24,658 | 24,910 | held | held | [6, 13, 10] | 0 | 0/0 | 0 |
| 2 | control (watch=1) | 279 / 279 | 1,863 | 66.7 (57, 244) | 0 / 1,863 | 47,209 / 24,792 | 25,148 | held | held | [9, 17, 8] | 27 | 0/0 | 0 |
| 2 | eclipse=1 | 279 / 279 | 1,863 | 66.7 (57, 244) | 0 / 1,863 | 47,343 / 24,863 | 25,219 | held | held | [9, 17, 8] | 0 | 0/0 | 0 |

### 30% coordinating equivocator (adv=0.3, mode=coordinate)

| seed | cut | finalized height | finalizations | fin latency mean (med, max) | proofs failed | evidence B full / short | cert+just B short | prefix | safety | pool-1 blocks/epoch | gossip deliveries | re-queues own/peer | invalid |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0 | control (watch=1) | 3 / 243 | 932 | 112.3 (94, 168) | 0 / 932 | 37,220 / 19,572 | 19,665 | VIOLATED | held | [9, 15, 7] | 27 | 0/0 | 0 |
| 0 | eclipse=1 | 3 / 243 | 932 | 112.3 (94, 168) | 0 / 932 | 37,156 / 19,539 | 19,632 | VIOLATED | held | [9, 15, 7] | 0 | 0/0 | 0 |
| 1 | control (watch=1) | 14 / 244 | 926 | 295.1 (342, 431) | 0 / 926 | 37,363 / 19,647 | 19,891 | VIOLATED | held | [6, 12, 10] | 27 | 0/0 | 0 |
| 1 | eclipse=1 | 14 / 234 | 901 | 295.1 (342, 431) | 0 / 901 | 37,252 / 19,589 | 19,829 | VIOLATED | held | [6, 12, 0] | 0 | 0/0 | 11 |
| 2 | control (watch=1) | 3 / 267 | 1,013 | 90.0 (41, 207) | 0 / 1,013 | 37,123 / 19,522 | 19,659 | VIOLATED | held | [10, 15, 7] | 27 | 0/0 | 0 |
| 2 | eclipse=1 | 3 / 267 | 1,013 | 90.0 (41, 207) | 0 / 1,013 | 37,110 / 19,515 | 19,652 | VIOLATED | held | [10, 15, 7] | 0 | 0/0 | 0 |


## The one divergence: 30% coordinating, seed 1

Control: pool 1's epoch-2 registration lands (27 gossip deliveries); pool 1
forges 10 epoch-2 blocks on the honest chain; chain 246; 926 finalizations;
max finalized height 244. Eclipse: 0 gossip deliveries; pool 1's epoch-2
commitment never lands on any surviving branch — 11 blocks forged on a
branch missing the registration (invalid, never published) — so pool 1
contributes 0 epoch-2 blocks ([6, 12, 0] vs [6, 12, 10]); chain 236; 901
finalizations; max finalized height 234.

What did NOT change at this seed: finality safety held in both runs; 0 of
901 / 0 of 926 proofs failed; the finality latency of the blocks that do
finalize is identical (mean 295.1, median 342, max 431 slots in both);
fin-settled count identical (14 of the final chain); common prefix VIOLATED
in both, as in every coordinating run (the certificate changes the
finality evidence, not the Praos split underneath — `finality-desc.md`);
votes cast and equivocating votes seen identical (18,528 / 4,248);
Telescope parameters identical.

Attribution: the divergence is in the registration landing channel, not in
the certificate rule. Under the coordinating adversary's rollback pressure
(42-43 rollbacks, deepest 8 blocks) the gossip path was pool 1's only
timely carrier for its epoch-2 commitment; cut, the commitment misses rule
7.1's window and pool 1 forgoes epoch 2 — the `gossip-eclipse.md` late
scenario's mechanism, reached from a finality scenario. The certificate
path then finalizes exactly what the shorter chain supports, with the same
safety verdict and zero proof failures.

## Evidence bytes

- Justification figures are identical control vs eclipse in every cell
  compared (e.g. honest s0 short: 0.10 headers per finalization (max 1),
  189 B, all-supporting-votes+justification 53,309 B in both runs).
- Mean evidence per finalization drifted by at most 0.82%, in both
  directions (largest: 20% private chain s0 full 47,343 to 47,733; honest
  s0 full 47,828 to 47,617). Proof attempts are identical in every cell,
  so the drift sits in the certificate's bundled contents, which track the
  exact block identities in the deciding node's store — those differ when
  the registration landing path differs (Conjectured; the runs do not
  attribute it further).

## Findings

- **In 17 of the 18 scenario x seed cells, the eclipse changes nothing
  about what finalizes**: identical finalized heights (min/max),
  identical finalization counts, identical fin latency (mean/median/max),
  identical safety verdicts, identical common-prefix verdicts, and 0 of
  61,506 certificate proofs failed across all 36 runs. Only the counters moved,
  by construction: gossip deliveries of pool 1's registrations 27 (36 at
  priv20 s1) to 0, and rollback re-queues 0 to 1 by pool 1's own node at
  honest seeds 0 and 2 — matching `gossip-eclipse.md`'s honest baseline.
- **In the 30% coordinating seed-1 cell the eclipse costs pool 1 its whole
  epoch 2** (11 invalid blocks, [6, 12, 0] vs [6, 12, 10]), which moves the
  chain (236 vs 246), the finalization count (901 vs 926) and the max
  finalized height (234 vs 244) — but not what the certificate rule
  decides: safety held, zero proof failures, latency of the finalized
  blocks unchanged. A registration eclipse is a liveness cost to one pool
  under adversarial rollbacks, not a finality-safety effect, in this model.
- The descendant-support certificate path adds no eclipse sensitivity
  beyond the chain underneath it: it finalizes what the tally's chain
  supports, with or without gossip.

Labels: Measured, in this simulator, on one network model (full mesh,
uniform peer selection), one pool eclipsed at a time, seeds 0-2. Not
evidence of security. The certificate's soundness remains the union-bound
argument labelled Gap in SPEC §12; the eclipse model cuts only the
gossip-layer registration channel (`gossip-eclipse.md`, issue #79).

## Commands

```
netsim pools=10 epochs=3 delay=2 k=20 settle=20 round=20 vdepth=2 fin=1 seats=40 findesc=1 {finsv=1|fincert=1} {watch=1|eclipse=1} seed=0..2 [adv=0.2 | adv=0.3 mode=coordinate]
```

Example control: `netsim pools=10 epochs=3 delay=2 k=20 settle=20 round=20 vdepth=2 fin=1 seats=40 findesc=1 finsv=1 watch=1 seed=0`
Example eclipse: `netsim pools=10 epochs=3 delay=2 k=20 settle=20 round=20 vdepth=2 fin=1 seats=40 findesc=1 finsv=1 eclipse=1 seed=1 adv=0.3 mode=coordinate`
