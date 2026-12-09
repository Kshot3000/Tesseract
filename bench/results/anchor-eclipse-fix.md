# Self-anchoring headers close the period-anchor lockout (issue #87)

Measured 2026-12-09 in a Linux cloud container (release build). The
simulation is deterministic in its seed. The scenarios, flags and seeds are
exactly those of `bench/results/anchor-eclipse.md` (the Hermes seat's
measurement of the lockout, PR #92), so the two files can be read side by
side.

## The lockout

Under the anchored KES schemes (0x06, 0x07; SPEC §7b) a header carries only
the slot half of its KES signature, and the period half (the *anchor*) must
already be registered on the parent's branch. A header is validated against
the state before its own block's registrations apply. If the only blocks
that carried a pool's anchor are rolled back, and nothing else holds that
anchor (the eclipse cuts its gossip), then every header the pool forges is
invalid: its block body could carry the anchor, but its header cannot use
it. The pool cannot publish again in that period, or in any later period
whose anchor it cannot get onto the branch the same way. Measured before
the fix: pool 1 at [2, 0, 0] honest-chain blocks per epoch instead of
[9, 18, 10], and the equivocating adversary's share up from 33.3% to 38.9%.

## The fix

A header under 0x06 or 0x07 whose period anchor is *not* on its parent's
branch may carry the full hash-KES signature (tag 1). The ledger verifies it
with `hashkes::verify`, takes the anchor that the signature proves
(`kes::verify_self_anchored`), and registers that anchor as the header is
applied. Every later header in the period is the short form again.

If the anchor *is* on the branch, the full form is refused
(`AnchorAlreadyOnChain`). Each header therefore has exactly one valid
encoding on a given parent. Two encodings would let anyone re-wrap a pool's
header under a second header hash. The forger picks the form from its own
branch (`Ledger::has_period_anchor`). Cost: 682 B on one header per branch
and period at mainnet parameters (2,280 B against 1,598 B), and only when
the anchor did not arrive another way.

Tests: `tests/anchors.rs` (the full form registers the anchor and the next
header is short; a forged anchor in the full form is refused; the full form
is refused once the anchor is on the branch; registration stays
branch-local; a rotated key self-anchors its first period) and
`tests/netsim.rs::anchor_eclipse_no_longer_starves_the_pool_it_cuts`.

## Results

Each scenario runs three ways, as before: the global model
(`watch=1`), the relay control (`anchors=relay watch=1`) and the eclipse
(`aeclipse=1`). The netsim report now counts self-anchoring headers.

### Honest baseline

`netsim pools=10 epochs=3 kes=anchored`

| figure | global | relay control | eclipse, before (PR #92) | eclipse, now |
| --- | --- | --- | --- | --- |
| pool 1 blocks on the honest chain, by epoch | [9, 18, 10] | [9, 18, 10] | [2, 0, 0] | [9, 18, 10] |
| pool 1 blocks invalid, never published | 0 | 0 | 36 | 0 |
| self-anchoring headers | 0 of 361 | 0 of 361 | — | 3 of 361 |
| mean header (simulator parameters) | 1,246 B | 1,246 B | 1,246 B | 1,251 B |
| blocks forged | 361 | 361 | 320 | 361 |
| honest chain / rollbacks | 323 / 75 (deepest 1) | 323 / 75 | 290 / 83 (deepest 2) | 323 / 75 (deepest 1) |
| settlement at depth 20 | 303/323, mean 450.2 | identical | 270/290, mean 499.5 | 303/323, mean 450.2 |
| common prefix at depth 20 | held | held | held | held |

### Equivocate recovery scenario

`netsim pools=10 epochs=3 kes=anchored adv=0.3 mode=equivocate delay=6 seed=1`

| figure | global | relay control | eclipse, before (PR #92) | eclipse, now |
| --- | --- | --- | --- | --- |
| pool 1 blocks on the honest chain, by epoch | [6, 9, 6] | [6, 9, 6] | [1, 0, 0] | [6, 9, 6] |
| pool 1 blocks invalid, never published | 0 | 0 | 30 | 0 |
| self-anchoring headers | 0 of 485 | 0 of 485 | — | 11 of 485 |
| mean header | 1,246 B | 1,246 B | — | 1,261 B |
| honest chain / rollbacks | 294 / 556 (deepest 2) | 294 / 556 | 283 / 602 | 294 / 556 (deepest 2) |
| adversary blocks in the honest chain | 98 of 294 (33.3%) | 98 of 294 | 110 of 283 (38.9%) | 98 of 294 (33.3%) |
| equivocations | 110 | 110 | 123 | 110 |
| settlement at depth 20 | 274/294, mean 499.1 | identical | — | 274/294, mean 499.1 |
| common prefix at depth 20 | held | held | held | held |

The eclipse no longer raises the adversary's share: with the eclipsed pool
back on the honest chain, the adversary's 30% stake again yields 33.3% of
the chain, as in both controls.

### Late scenario

`netsim pools=3 epochs=3 kes=anchored late=1:2 adv=0.3 seed=0`

| figure | global | relay control, before (PR #92) | relay control, now | eclipse, now |
| --- | --- | --- | --- | --- |
| pool 1 blocks on the honest chain, by epoch | [42, 48, 0] | [42, 48, 0] | [42, 48, 0] | [42, 48, 0] |
| blocks forged | 334 | 325 | 334 | 334 |
| blocks invalid, never published | 50 | 59 | 50 | 50 |
| self-anchoring headers | 0 of 334 | — | 4 of 334 | 4 of 334 |
| late commitment's carrier rolled back at slot | 1398 | 1369 | 1398 | 1398 |
| honest chain / rollbacks | 204 / 6 | 204 / 6 | 204 / 6 | 204 / 6 |
| settlement at depth 20 | 184/204, mean 663.7 | identical | identical | identical |

The epoch-2 zero is the late-commitment starvation that this scenario pins
(rule 7.1), not an anchor effect, and it stays. One further change: the
relay control itself used to lose 9 blocks to missing anchors (59 invalid
against the global model's 50, and 325 forged against 334), because
per-node delivery left some forgers without the anchor at a period
boundary. Those headers now self-anchor, and the relay control's chain
figures match the global model's. Re-submission counters still differ
(global 1, relay 7, eclipse 8), as PR #92 predicted for per-node delivery.

### With bounded fanout (PR #94)

After merging main, anchor gossip under `anchors=relay` takes the same
path as other registrations, so `fanout=<f>` bounds it too. The nine runs
above are byte-identical before and after that merge, because none of them
sets `fanout`. On the honest baseline with `fanout=2`:

| figure | relay control, fanout 2 | eclipse, fanout 2 |
| --- | --- | --- |
| pool 1 blocks on the honest chain, by epoch | [9, 18, 10] | [9, 18, 10] |
| self-anchoring headers | 2 of 361 | 6 of 361 |
| honest chain length | 323 | 323 |
| common prefix at depth 20 | held | held |

With a bounded fanout most peers never receive a pool's anchor by gossip,
even when nothing is cut. A pool whose anchor has not reached the branch it
extends self-anchors instead of stalling.

## What this does and does not show

- It removes a liveness failure that is structural, not a matter of
  tuning. Without the rule, any pool whose anchor carriers strand on a
  rollback, through an eclipse or just bad luck with gossip, is locked out
  of every period whose anchor it cannot otherwise land.
- The price is small and paid only on demand: 3 to 11 full-form headers
  out of 334 to 485 blocks here, and none in the global model or in the
  honest and equivocate relay controls.
- An adversary cannot use the full form to grow headers. The full form is
  valid only when the anchor is missing from the branch, and the adversary
  can only make its own headers bigger, which costs it diffusion time.
- Still idealised, as in PR #92: one pool eclipsed at a time,
  uniform-delay gossip, and no model of peer selection.
