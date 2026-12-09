# Two-pool gossip eclipse (issue #100)

Measured 2026-12-09 on this VM (AMD EPYC 9D25, release build) with the
netsim binary of PR (branch builder/two-pool-eclipse-100). Labelled
Measure / simulator-only throughout.

Model: `eclipse=<p1>,<p2>` cuts registration gossip for BOTH named
pools in both directions at the send side, exactly as the single-pool
cut of PR #85 — an eclipsed pool's registrations are never gossiped
out and no peer gossips registrations to an eclipsed pool. Block
delivery is untouched. `aeclipse=<p1>,<p2>` does the same for anchor
gossip only (PR #92 path). With one pool named, the report is
byte-identical to the single-pool model: every single-pool run below
reproduces the published PR #85 figures exactly (pool 1 honest
[9, 18, 10] with 1 own-node re-queue; equivocate [6, 9, 6] with 2
own-node re-queues; late commitment never lands, 50 invalid,
[42, 48, 0]).

## Registration eclipse — honest baseline

`netsim pools=10 epochs=3` (delay 2):

| figure | eclipse=1 | eclipse=1,2 |
| --- | --- | --- |
| chain length / CP depth 20 | 323 / held | 323 / held |
| pool 1 deliveries / own-node re-queues / per-epoch | 0 / 1 / [9, 18, 10] | 0 / 1 / [9, 18, 10] |
| pool 2 deliveries / own-node re-queues / per-epoch | — | 0 / 0 / [7, 7, 8] |

## Registration eclipse — equivocate recovery

`netsim epochs=3 adv=0.3 mode=equivocate delay=6 seed=1` (10 pools):

| figure | eclipse=1 | eclipse=1,2 |
| --- | --- | --- |
| chain length / CP depth 20 | 294 / held | 294 / held |
| total re-submissions (all pools) | 18 | 10 |
| pool 1 deliveries / own / peers / per-epoch | 0 / 2 / 0 / [6, 9, 6] | 0 / 2 / 0 / [6, 9, 6] |
| pool 2 deliveries / own / peers / per-epoch | — | 0 / 1 / 0 / [4, 4, 6] |

Both eclipsed pools recover through their own nodes only; neither is
starved. The total re-submission count falls (18 → 10): with two
pools cut off, fewer registrations are in flight on peers' chains to
be stranded by rollbacks. That is a traffic figure, not an outcome —
every chain-level figure is unchanged.

## Registration eclipse — late commitment

`netsim pools=3 epochs=3 adv=0.3 late=1:2`:

| figure | eclipse=1 | eclipse=1,2 |
| --- | --- | --- |
| chain length / CP depth 20 | 204 / held | 204 / held |
| pool 1 commitment lands | never | never |
| pool 1 invalid / per-epoch | 50 / [42, 48, 0] | 50 / [42, 48, 0] |
| pool 2 per-epoch | — | [39, 38, 37] |

Eclipsing pool 2 as well changes nothing: pool 1's starvation in this
scenario is already total under the single-pool cut (its timely
carrier had to be somebody else's block), and pool 2 — which is not
the late pool — forges normally in every epoch.

## Anchor eclipse

`netsim pools=10 epochs=3 kes=anchored aeclipse=...` (delay 2) and
the equivocate configuration above with `kes=anchored`:

| scenario | figure | aeclipse=1 | aeclipse=1,2 |
| --- | --- | --- | --- |
| honest | chain / CP | 323 / held | 323 / held |
| honest | pool 1 anchor deliveries / own re-queues / per-epoch | 0 / 3 / [9, 18, 10] | 0 / 3 / [9, 18, 10] |
| honest | pool 2 anchor deliveries / own re-queues / per-epoch | — | 0 / 3 / [7, 7, 8] |
| honest | total re-submissions | 3 | 6 |
| equivocate | chain / CP | 294 / held | 294 / held |
| equivocate | pool 1 anchor deliveries / own re-queues / per-epoch | 0 / 11 / [6, 9, 6] | 0 / 11 / [6, 9, 6] |
| equivocate | pool 2 anchor deliveries / own re-queues / per-epoch | — | 0 / 6 / [4, 4, 6] |
| equivocate | total re-submissions | 40 | 44 |

No header was rejected for a missing anchor on delivery in any run
(0, including on the eclipsed pools' own nodes): with self-anchoring
headers the two-pool anchor cut starves nobody, same as the
single-pool cut after PR #98.

## Verdict

The single-pool eclipse results survive a simultaneous second
eclipse in every scenario measured: chain outcomes and CP depth-20
are unchanged, each eclipsed pool's own figures are identical to its
single-pool figures, and the only pool starved anywhere (late pool 1,
0 honest-chain blocks in epoch 2) was already starved by the
single-pool cut. What changes is recovery traffic, not outcomes.
