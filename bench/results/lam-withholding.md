# LAM-style lookahead-aware withholding vs the private-chain baseline

Issue #65 (from research issue #61; Cai, ePrint 2025/1428 — threat
model A7). Simulator results in this prototype's model only — no
profitability claim beyond the scenarios run.

The adversary (`netsim mode=lam`) knows its own leader slots for the
epoch once the epoch nonce is fixed — nobody else's — and plans
withholding segments by weighted interval scheduling over that slot
set: a candidate segment runs from one own slot to a later one, is
weighted by the honest blocks its release would be expected to
displace (window slots × the expected honest block rate, derived from
the adversary's own observed epoch rate and the public stake split),
and is feasible only when its own blocks in the window strictly
exceed that expectation. Outside a planned segment it publishes
immediately, like an honest pool; inside one it withholds, releases
the whole segment at its planned end slot (arriving in one slot, the
same network advantage the private-chain release gets), or abandons
it under the withholder's give-up rules. The plan is expectation-based
and is recomputed at each epoch boundary, after each segment, and if
the branch prefix it was built on drifts. This is a documented
adaptation of Cai's mapping, not his exact optimal strategy: his
weights are exact in a Poisson-arrival model, this plan prices honest
production at its mean rate.

Scenario (the SPEC §8a default): 10 pools, 3 epochs of 2,400 slots,
f = 1/20, delay 2 slots, k = 20, settlement depth 20. Raw commands:

    cargo run --release --bin netsim -- pools=10 epochs=3 delay=2 adv=<stake> mode=lam      seed=<0|1|2>
    cargo run --release --bin netsim -- pools=10 epochs=3 delay=2 adv=<stake> mode=withhold seed=<0|1|2>

## Results

Adversary share of the final honest chain (stake in parentheses);
common prefix at depth 20 held in **all 18 runs**.

| Stake | Mode | Seed 0 | Seed 1 | Seed 2 |
|---|---|---|---|---|
| 5% | LAM | 6.5% (21/325) | 4.3% (15/348) | 4.7% (16/343) |
| 5% | private-chain | 0.0% | 0.0% | 0.0% |
| 20% | LAM | 22.0% (66/300) | 19.3% (65/336) | 25.2% (85/337) |
| 20% | private-chain | 0.0% | 0.0% | 0.0% |
| 30% | LAM | 31.0% (89/287) | 34.0% (104/306) | 31.5% (95/302) |
| 30% | private-chain | 0.0% | 0.0% | 18.5% (44/238) |

LAM segments executed / released on plan / abandoned early:

| Stake | Seed 0 | Seed 1 | Seed 2 |
|---|---|---|---|
| 5% | 3 / 3 / 0 | 1 / 1 / 0 | 3 / 3 / 0 |
| 20% | 19 / 18 / 1 | 15 / 14 / 1 | 21 / 21 / 0 |
| 30% | 29 / 25 / 4 | 30 / 30 / 0 | 32 / 30 / 2 |

Honest rollbacks under LAM (deepest single rollback): 79–86 at 5%,
121–187 at 20%, 123–159 at 30% (deepest 10, 30% seed 1) — against 75
in the all-honest default run. The private-chain runs show 39–109
rollbacks but a much shorter honest chain: its unreleased blocks are
simply absent.

## Reading

- At 30% the LAM adversary finishes above its stake in all three
  seeds (+1.0 to +4.0 points); at 20% in two of three (+2.0, +5.2,
  −0.7); at 5% it is within noise of its stake (one seed above, two
  below). Cai's headline — 5% outperforming honest mining — is **not**
  reproduced at 5% in this model.
- Common prefix at depth 20 held in every run: at these parameters
  the measured LAM edge is a chain-quality / profitability effect,
  not a settlement-safety break. The cost lands on honest nodes as
  rollbacks (roughly 2–4× the all-honest count at 20–30%).
- The comparison is not floor-symmetric: the private-chain baseline
  is all-or-nothing (it releases only on a ≥20-block reorg, reached
  in 1 of 9 runs), so its usual score is 0%, while LAM's floor is
  honest publication. LAM's margin *over its own stake* is the
  like-for-like number; the baseline column shows what the shipped
  fixed-heuristic attacker achieves at the same settings, which was
  the packet's comparison.
