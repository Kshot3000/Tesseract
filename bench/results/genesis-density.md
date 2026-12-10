# Genesis density rule: measured bootstrap scenarios (issue #174)

Task: measure the already-implemented Genesis density rule
(`ChainStore::adopt_genesis`, src/chain.rs, merged via PR #42) in a bounded
bootstrap scenario. SPEC §8a records that no simulator number measures the
rule's effect (docs/SPEC.md, "no simulator number in this section measures
the density rule's effect"): the network simulator's nodes sync by the online
longest-chain rule, and the only pins on the rule are three unit tests
(tests/chain.rs:182-291). This file carries a deterministic, measured
comparison of the online rule's choice vs `adopt_genesis`'s choice at
ChainStore scale, on real forged blocks and real ledger states.

Scope, stated up front (per the issue): this measures *selection among chains
a node already holds*. It is not candidate-chain discovery, not the
bootstrapping protocol (how a fresh node obtains candidate chains), and not a
security proof. No protocol adoption decision is made here.

Tree: origin/main 58683bc. All line citations are at this tree.

## Step 1 — model from the code (checkpointed before any run)

### The online rule (`ChainStore::add`, src/chain.rs:393-487)

A stored block becomes the new tip only if its chain weight (length plus
recorded Peras boosts; with no boosts, exactly length) is strictly greater
than the current tip's (src/chain.rs:450-454), or equal-weight with the same
slot, same parent, and a strictly smaller leader output (the slot tie-break,
src/chain.rs:455-473). A switch that would abandon more than `k` blocks is
refused with `Added::TooDeep` (src/chain.rs:477-480) — the block is stored,
never followed. Shorter or equal chains stay `SideBranch`.

### The density rule (bootstrap only)

`density_after(tip, fork, window)` (src/chain.rs:515-523) counts the blocks
on the chain ending at `tip` that descend from `fork` and land within
`window` slots after the fork block's slot. `genesis_prefers(candidate, s)`
(src/chain.rs:530-541) compares the two chains from their fork point over `s`
slots (Praos's stability window, 3k/f): denser wins; a density tie goes to
the longer chain; a full tie keeps the current chain. `adopt_genesis`
(src/chain.rs:549-567) applies that comparison as an explicit bootstrap
decision and still refuses (a) a candidate whose tip state was pruned and
(b) a switch rolling back more than `k` blocks.

### What is already pinned (tests/chain.rs:182-291)

Three unit tests: a shorter-but-denser chain is adopted over a longer sparse
one (`genesis_density_prefers_the_denser_early_chain`, k = 10); a density
tie falls back to length (`genesis_density_tie_falls_back_to_length`, k = 0
and k = 10); adoption respects `k` (`genesis_adoption_respects_k`, k = 1,
refusal). These pin the rule's branches but produce no recorded numbers and
no scenario comparison against the online rule.

### Harness design

New integration test `tests/genesis_density.rs`: deterministic scenarios
built with the same real-forgery harness as tests/chain.rs (`Params::small()`,
registered/committed `Forger`s, blocks forged at real leader slots, every
block validated and stored through `ChainStore::add`). Two seeds (ledger
nonces [42; 32] and [7; 32]) per scenario, so each qualitative outcome is
observed under two independent leader schedules. `k` and the window `s` are
scenario parameters; the online longest-chain rule and all defaults are
untouched (no src/ changes in this task).

Each scenario records: the online rule's tip after a fixed arrival order
(identity + height), both chains' density in the window, what
`genesis_prefers` decides, what `adopt_genesis` does (adopted / refused, and
by which branch), the rollback depth of any switch, and the final tip.

### Scenario constructions (fork = genesis unless noted)

Notation: A = pool 0's chain, B = pool 1's chain; "from slot X" = forged at
the pool's first leader slot >= X (the repo's `forge_on` harness).

1. denser-3 vs sparse-4, k = 10: A = a1..a3 consecutive early slots;
   B = b1..b4 all from a3.slot + 1 (longer, empty in the window).
   Arrival: B then A. Window s = a3.slot.
2. denser-3 vs sparse-4, k = 1: same blocks, k = 1.
3. density tie falls back to length, k = 0: A = a1, a2 early; B = b1, b2
   early + b3 from small + 1 where small = max(a2.slot, b2.slot).
   Arrival: A then B. Window s = small.
4. density tie, longer already the online tip, k = 10: same blocks,
   arrival B then A. Window s = small.
5. full tie keeps current, k = 10: A = a1, a2; B = b1, b2 (same shape,
   same length, same window density). Window s = max(a2.slot, b2.slot).
   Both arrival orders run.
6. boundary rollback == k, k = 2: A = a1 (dense, window s = a1.slot);
   B = b1, b2 from a1.slot + 1 (density 0 in the window). Arrival: A, B, B.
7. refusal rollback == k + 1, k = 1: same blocks as 6, k = 1.
8. honest agreement, k = 10: A = a1..a3 dense and longest; B = b1, b2 from
   a3.slot + 1. Arrival: B then A. Window s = a3.slot.

### Frozen predictions (before any run)

Expected qualitative outcome per scenario, identical under both seeds
(exact slot values differ per seed; that is the point of two seeds):

| # | scenario | k | online tip | density ours vs theirs | prefers | adopt | final tip |
|---|----------|---|-----------|------------------------|---------|-------|-----------|
| 1 | denser-3 vs sparse-4 | 10 | B4 h4 | 3 vs 0 | yes | yes, rollback 4 | A3 h3 |
| 2 | denser-3 vs sparse-4 | 1 | B4 h4 | 3 vs 0 | yes | NO: rollback 4 > k | B4 h4 |
| 3 | tie -> length | 0 | A2 h2 | 2 vs 2 | yes (B longer) | NO: rollback 2 > k | A2 h2 |
| 4 | tie, longer is tip | 10 | B3 h3 | 2 vs 2 | NO (A shorter) | NO | B3 h3 |
| 5 | full tie | 10 | A2 h2 (then B2 h2 reversed) | 2 vs 2 | NO (height 2 vs 2) | NO | unchanged |
| 6 | rollback == k | 2 | B2 h2 | 1 vs 0 | yes | yes, rollback 2 == k | A1 h1 |
| 7 | rollback == k+1 | 1 | B2 h2 | 1 vs 0 | yes | NO: rollback 2 > k | B2 h2 |
| 8 | honest agreement | 10 | A3 h3 | 3 vs 0 | NO (candidate == tip) | NO (no-op) | A3 h3 |

Predicted reading: the density rule corrects the online rule exactly where
the online rule is attackable (scenarios 1 vs 2: the longer sparse chain
wins online; the density rule adopts the shorter dense chain when `k` allows
it and refuses when it does not), never flips an honest chain (scenario 8),
and its two fallbacks (length, then keep-current) behave as SPEC §8a
describes (scenarios 3-5). If any row diverges across seeds or from these
predictions, the observed values are reported as-is and the divergence is
labelled, not smoothed.

## Step 2 — harness, run, observed table

(to be filled from the deterministic test output, no hand transcription)