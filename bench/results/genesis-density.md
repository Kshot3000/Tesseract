# Genesis density rule: measured bootstrap scenarios (issue #174)

Task: measure the already-implemented Genesis density rule
(`ChainStore::adopt_genesis`, src/chain.rs, merged via PR #42) in a bounded
bootstrap scenario. SPEC §8a records that no simulator number measures the
rule's effect (docs/SPEC.md, "no simulator number in this section measures
the density rule's effect"): the network simulator's nodes sync by the online
longest-chain rule, and the only pins on the rule are three unit tests
(tests/chain.rs:182-291). This file carries a deterministic, measured
comparison of the online rule's choice vs `adopt_genesis`'s choice at
ChainStore scale, on real forged headers and real ledger states.

Scope, stated up front (per the issue): this measures *selection among chains
a node already holds*. It is not candidate-chain discovery, not the
bootstrapping protocol (how a fresh node obtains candidate chains), and not a
security proof. No protocol adoption decision is made here.

Tree: written against origin/main 58683bc, rebased onto 2eef46b; line
citations re-checked on 2eef46b in review (`src/chain.rs`/`tests/chain.rs`
unchanged between the two).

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
header validated and stored through `ChainStore::add`). Two seeds (ledger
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

Harness: `tests/genesis_density.rs` (new integration test; no `src/` change).
Deterministic reproduction:

    cargo test --release --test genesis_density -- --nocapture --test-threads=1

The test prints the table below and asserts every frozen prediction plus
cross-seed consistency of the qualitative decisions (online tip, preference,
adoption, final tip, verdict). Two consecutive runs produced byte-identical
output (diffed); the table below is the verbatim test output, not transcribed.

Column notes: `dens tip` / `dens cand` are the blocks of the online tip's
chain and of the candidate's chain inside the window `s` (fork = genesis);
`rollback` is the number of blocks a switch to the candidate would abandon
from the current chain (the private `rollback_depth`, recomputed from the
stored chains); A = pool 0's chain, B = pool 1's chain (constructions in
Step 1).

| seed | scenario | k | s | online tip | h | dens tip | dens cand | prefers | adopted | rollback | final tip | h | verdict |
|------|----------|---|---|-----------|---|----------|-----------|---------|---------|----------|-----------|---|---------|
| 42 | denser-vs-sparse-k10 | 10 | 195 | B4 | 4 | 0 | 3 | true | true | 4 | A3 | 3 | denser-shorter adopted |
| 42 | denser-vs-sparse-k1 | 1 | 195 | B4 | 4 | 0 | 3 | true | false | 4 | B4 | 4 | denser preferred, k refuses |
| 42 | honest-agreement | 10 | 195 | A3 | 3 | 3 | 0 | false | false | 3 | A3 | 3 | online and density agree |
| 42 | tie-length-k0 | 0 | 118 | A2 | 2 | 2 | 2 | true | false | 2 | A2 | 2 | tie -> length prefers longer; k refuses |
| 42 | tie-length-k10 | 10 | 118 | B3 | 3 | 2 | 2 | false | false | 3 | B3 | 3 | tie -> length keeps longer |
| 42 | full-tie-a-first | 10 | 118 | A2 | 2 | 2 | 2 | false | false | 2 | A2 | 2 | full tie keeps current |
| 42 | full-tie-b-first | 10 | 118 | B2 | 2 | 2 | 2 | false | false | 2 | B2 | 2 | full tie keeps current |
| 42 | boundary-rollback-eq-k | 2 | 113 | B2 | 2 | 0 | 1 | true | true | 2 | A1 | 1 | rollback == k adopted (shorter tip) |
| 42 | refusal-rollback-gt-k | 1 | 113 | B2 | 2 | 0 | 1 | true | false | 2 | B2 | 2 | rollback > k refused |
| 7 | denser-vs-sparse-k10 | 10 | 77 | B4 | 4 | 0 | 3 | true | true | 4 | A3 | 3 | denser-shorter adopted |
| 7 | denser-vs-sparse-k1 | 1 | 77 | B4 | 4 | 0 | 3 | true | false | 4 | B4 | 4 | denser preferred, k refuses |
| 7 | honest-agreement | 10 | 77 | A3 | 3 | 3 | 0 | false | false | 3 | A3 | 3 | online and density agree |
| 7 | tie-length-k0 | 0 | 43 | A2 | 2 | 2 | 2 | true | false | 2 | A2 | 2 | tie -> length prefers longer; k refuses |
| 7 | tie-length-k10 | 10 | 43 | B3 | 3 | 2 | 2 | false | false | 3 | B3 | 3 | tie -> length keeps longer |
| 7 | full-tie-a-first | 10 | 43 | A2 | 2 | 2 | 2 | false | false | 2 | A2 | 2 | full tie keeps current |
| 7 | full-tie-b-first | 10 | 43 | B2 | 2 | 2 | 2 | false | false | 2 | B2 | 2 | full tie keeps current |
| 7 | boundary-rollback-eq-k | 2 | 1 | B2 | 2 | 0 | 1 | true | true | 2 | A1 | 1 | rollback == k adopted (shorter tip) |
| 7 | refusal-rollback-gt-k | 1 | 1 | B2 | 2 | 0 | 1 | true | false | 2 | B2 | 2 | rollback > k refused |

### Observed vs predicted

Review corrections to the frozen table, kept visible rather than edited
into Step 1: its "density ours vs theirs" column lists the dense candidate
first in scenarios 1-2 and 6-7 (observed tip-vs-candidate is 0 vs 3 and
0 vs 1), and scenario 8 was internally inconsistent — it predicted 3 vs 0
but made the candidate the tip itself, whose density is 3 and whose
comparison short-circuits. The harness now runs scenario 8 against the
sparse B2 candidate (the candidate == tip no-op is asserted separately),
so agreement is measured, not tautological. With those corrections the
nine qualitative predictions hold under both seeds (18 rows):

1. The online rule follows the longer sparse chain (B4, height 4) in
   scenarios 1-2; the density rule prefers the shorter dense chain (3 vs 0
   in the window) and adopts it at k = 10 (rollback 4 <= k), refusing at
   k = 1 (rollback 4 > k). The rule's correction of the online rule is
   therefore bounded by `k` exactly as SPEC §8a describes.
2. Density tie falls back to length: at k = 0 the comparison prefers the
   longer B3 but adoption refuses the 2-block rollback; at k = 10 the
   longer chain is already the online tip and the reverse comparison does
   not prefer the shorter A2.
3. Full tie (equal length, equal window density) keeps the current chain in
   both arrival orders.
4. Rollback boundary: at k = 2 the 2-block rollback equals `k` and adoption
   succeeds — and the node ends on a *shorter* tip (height 1 vs the online
   tip's 2); at k = 1 the same switch is one deeper than `k` and is
   refused. A bootstrap can legitimately end on a shorter chain; that is
   the Genesis rule's point against a long sparse chain.
5. Honest agreement: when the dense chain is also the longest, the online
   rule ends on it and the density comparison against the sparse candidate
   (3 vs 0) keeps it; `genesis_prefers` on the tip itself is also a no-op.

Seed dependence: only the slot values differ across seeds, as intended by
the two-seed design (window `s` = 195 vs 77 for the denser case, 118 vs 43
for the tie case, 113 vs 1 for the boundary case — under seed 7 pool 0's
first leader slot is slot 1, so the boundary window is a single slot and
the scenario still holds). No qualitative decision diverges; the test
asserts this per scenario.

Defaults unchanged: this task adds `tests/genesis_density.rs` and
`bench/results/genesis-density.md` and a paragraph to SPEC §8a; no `src/`
file is touched, the online longest-chain rule and `ChainStore` defaults are
untouched by construction, and the existing Genesis unit tests in
`tests/chain.rs` pass unchanged in the full suite (quoted at the PR head).

### Scope (Measured, and what it is not)

Measured: `adopt_genesis`'s selection among chains a syncing node already
holds, on real forged headers (validated through `ChainStore::add`, not
full blocks) and real ledger states, deterministic under two leader
schedules. The scenarios are hand-built branch shapes, not protocol
parameters: every fork is genesis, two pools, `s` is chosen from the
forged slots (1-195, inclusive endpoint: `density_after` counts
`slot <= fork_slot + s`, genesis anchoring at slot 0) rather than
`Params::small()`'s stability window of 1,200, and `k` is 0-10 rather
than 20 — so this pins the rule's branches and boundaries, not its effect
at stability-window scale or against an adversary optimising density.
Unmeasured branches (Gap): a non-genesis fork, pruned-tip and unknown
candidates, and Peras boosts (online weight vs density's plain length).
Finality composition was unpinned when this was written — `adopt_genesis`
checked preference, pruned state and `k` only, with no finalized-block
check of the kind the online rule makes. Issue #197, addressed:
`adopt_genesis` now refuses a candidate that does not descend from the
finalized block, matching `add`'s `ConflictsWithFinal` and
`adopt_heaviest`'s filter, pinned by unit tests in `tests/chain.rs`
(a denser non-descendant refused after finalizing, a descendant and
the bootstrap case still adopted) — a ChainStore-scale pin, still not
a simulator measurement of the composition.
Not measured: how a fresh node obtains candidate
chains (the bootstrapping protocol, out of scope for the prototype per
SPEC §8a), any security claim, and any network-level effect — the network
simulator's nodes still sync by the online rule, so this is a ChainStore-scale
measurement, not a simulator number. No protocol adoption decision is made
here; the Gap labels in SPEC §12 are untouched.
