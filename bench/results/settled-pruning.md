# Settled-state pruning in the simulator (issue #200)

Task: measure `ChainStore::prune_settled` (src/chain.rs) in the network
simulator. SPEC §8a stated pruning is an explicit operator call, the
simulator does not call it, and no simulator number measures its effect.
This file carries the first simulator numbers for it, from a matched
control/pruning experiment on the scenarios the simulator already uses.

Scope, stated up front: this measures the pruning control's effect on a
simulated network — retained-state counts, chain/finality outcomes and
refusals — at `Params::small()` scale (2,400 slots/epoch, k = 20,
activity 1/20 slots). It is not a storage proof, not a mainnet-scale
projection, and not a security claim. The tip-state invariant (the
tip's own state is never pruned, `chain.rs` `tip_state`) remains argued
in the `chain.rs` docs, not machine-checked; the end-of-run
`state_at(tip).is_some()` check below observes it in these runs only and
changes no label. All state figures aggregate the ten per-node stores:
a block held by every node counts once per node, genesis is excluded,
and "stored" is stored *blocks* at run end (each stored with a state, so
dropped + retained = stored even though blocks kept arriving after the
last call — those sit in retained).

Tree: written against origin/main 34fcadb, branch
`hermes/settled-pruning-200`.

## Step 1 — contract frozen before any code (issue comment, 2026-12-10)

The contract as implemented (`src/chain.rs` `prune_settled`):
`prune_settled` drops the ledger state of every *ancestor of the tip*
more than `k` blocks behind it; exactly-`k`-behind states stay live;
side-branch states are all kept; the genesis state is kept; the
header/parent skeleton survives. Unit tests (`tests/chain.rs:314-393`)
pin only part of that — the drop boundary on a linear chain, genesis,
`chain()`/`height_of`, idempotence at a fixed tip, `PrunedParent`, and a
fork from exactly `k` behind switching; side-branch retention and
`density_after` after pruning are read from the code, not pinned.
Refusal paths: a block whose parent state was pruned is rejected with
`Error::PrunedParent` (src/chain.rs:422); `finalize` returns
`FinalizeError::PrunedTarget` (src/chain.rs:291) only when the *switch
destination* (the longest stored chain through the target) is stateless
— a pruned ancestor of the tip finalizes fine, and see Gaps on whether
the error is reachable at all; `adopt_genesis` and `adopt_heaviest`
refuse a stateless candidate with a silent `false`.

Predictions frozen before coding: P1 outcome identity (prune-on vs
prune-off identical chain/finality outcomes); P2 retention ≈ k-window +
side branches; P3 PrunedParent rare-but-possible under gossip delay;
P4 PrunedTarget predicted zero (finalize targets ≈ 3 blocks behind, far
inside k = 20); P5 default report byte-identical without the flag.

## Step 2 — the control (commit bd247d4)

`prune=<slots>` (default 0 = off): when set, every node calls
`prune_settled()` at the end of each slot that is a positive multiple of
the period. Counters printed only under `prune=`: states dropped
(`pruned_states` summed), retained states (`stored_states()`), a
tip-state-intact check (`state_at(tip).is_some()` for every node),
PrunedParent block rejections (the delivery arm plus the coordinating
equivocator's own-store add, the only other `add_block` site whose parent
can be stateless — self-forged blocks are built on a state just read),
PrunedTarget finality refusals (counted at all three finalize sites; the
plain-path site's stale "netsim never prunes" comment updated). The
silent `adopt_genesis`/`adopt_heaviest` refusals are *not* counted and
not exercised here (netsim never calls `adopt_genesis`; `adopt_heaviest`
is Peras-only and no run below sets `peras=1`), so "zero refusals" always
means the two counted paths. The period is parsed strictly: a typo'd,
negative, fractional or overflowing `prune=` exits 2 rather than silently
becoming the off control. Pruning consumes no randomness. No chain-switch
rule changed (#197 lane untouched); no default output changed.

P5 proof — pre-change vs post-change binary, no flag, both scenarios:

```
$ diff baseline_default.txt after_default.txt   # pre vs post change
$ diff baseline_withhold.txt after_withhold.txt
(default_identical, withhold_identical — both diffs empty; re-verified
in review against a binary built from 34fcadb, both scenarios)
```

## Step 3 — observed runs (verbatim outputs)

Commands (from the worktree root, release binary):

```
target/release/netsim pools=10 epochs=3                          # honest control
target/release/netsim pools=10 epochs=3 mode=withhold adv=0.3    # fork/rollback control
target/release/netsim pools=10 epochs=3 prune=300                # honest, KES-period cadence
target/release/netsim pools=10 epochs=3 prune=1200               # honest, stability-window cadence
target/release/netsim pools=10 epochs=3 mode=withhold adv=0.3 prune=300
target/release/netsim pools=10 epochs=3 mode=withhold adv=0.3 prune=1200
target/release/netsim pools=10 epochs=3 prune=100000   # no-call control counts
target/release/netsim pools=10 epochs=3 mode=withhold adv=0.3 prune=100000
target/release/netsim pools=10 epochs=3 fin=1           # finality control
target/release/netsim pools=10 epochs=3 fin=1 prune=300
target/release/netsim pools=10 epochs=3 fin=1 mode=withhold adv=0.3
target/release/netsim pools=10 epochs=3 fin=1 mode=withhold adv=0.3 prune=300
target/release/netsim pools=10 epochs=3 k=5 delay=200   # stress control
target/release/netsim pools=10 epochs=3 k=5 delay=200 prune=60
```

Slots run `0..7200`, so no call ever lands on slot 7200, and a period
above the run length (`prune=100000`) makes no call at all while still
printing the counters — that is how the control rows' stored/retained
counts were *observed* (0 dropped; 3601/3601 honest, 2657/2657 withhold;
tip states intact), not inferred from the pruning runs.

### Honest scenario (no adversary)

Control (prune never called):

```
Tesseract network simulation
  10 pools, 3 epochs (7200 slots), f = 1/20, delay = 2 slots, k = 20, seed = 0
  no adversary
  KES: HashWots; mean header 1928 bytes over 361 blocks
blocks forged: 361; slots with more than one leader: 12
registrations re-submitted after rollbacks: 0
re-submissions recovered by the submitting pool's own node: 0
honest chain length: 323 blocks (0.045 per slot)
honest rollbacks: 75 total, deepest 1 blocks (during the run)
common prefix at depth 20: held (slots with honest chains disagreeing: 0)
settlement latency at depth 20: 303 of 323 final-chain blocks settled for every honest node; mean 450.2 slots, median 455, max 602; 20 not settled by run end
```

prune=300 (23 calls, slots 300..6900):

```
Tesseract network simulation
  10 pools, 3 epochs (7200 slots), f = 1/20, delay = 2 slots, k = 20, seed = 0
  no adversary
  KES: HashWots; mean header 1928 bytes over 361 blocks
blocks forged: 361; slots with more than one leader: 12
registrations re-submitted after rollbacks: 0
re-submissions recovered by the submitting pool's own node: 0
honest chain length: 323 blocks (0.045 per slot)
honest rollbacks: 75 total, deepest 1 blocks (during the run)
common prefix at depth 20: held (slots with honest chains disagreeing: 0)
settlement latency at depth 20: 303 of 323 final-chain blocks settled for every honest node; mean 450.2 slots, median 455, max 602; 20 not settled by run end
settled-state pruning (issue #200): prune=300 slots; 2830 states dropped; 771 of 3601 stored blocks retain state across 10 nodes; tip states intact: true
pruning refusals: 0 blocks rejected on a pruned parent; 0 finality refusals on a pruned target
```

prune=1200 (5 calls, slots 1200..6000):

```
Tesseract network simulation
  10 pools, 3 epochs (7200 slots), f = 1/20, delay = 2 slots, k = 20, seed = 0
  no adversary
  KES: HashWots; mean header 1928 bytes over 361 blocks
blocks forged: 361; slots with more than one leader: 12
registrations re-submitted after rollbacks: 0
re-submissions recovered by the submitting pool's own node: 0
honest chain length: 323 blocks (0.045 per slot)
honest rollbacks: 75 total, deepest 1 blocks (during the run)
common prefix at depth 20: held (slots with honest chains disagreeing: 0)
settlement latency at depth 20: 303 of 323 final-chain blocks settled for every honest node; mean 450.2 slots, median 455, max 602; 20 not settled by run end
settled-state pruning (issue #200): prune=1200 slots; 2440 states dropped; 1161 of 3601 stored blocks retain state across 10 nodes; tip states intact: true
pruning refusals: 0 blocks rejected on a pruned parent; 0 finality refusals on a pruned target
```

### Fork/rollback scenario (mode=withhold adv=0.3)

Control:

```
Tesseract network simulation
  10 pools, 3 epochs (7200 slots), f = 1/20, delay = 2 slots, k = 20, seed = 0
  adversary: pool 0 with 30% of stake, private-chain attack
  KES: HashWots; mean header 1928 bytes over 380 blocks
blocks forged: 380; slots with more than one leader: 8
registrations re-submitted after rollbacks: 0
re-submissions recovered by the submitting pool's own node: 0
honest chain length: 233 blocks (0.032 per slot)
honest rollbacks: 39 total, deepest 1 blocks (during the run)
common prefix at depth 20: held (slots with honest chains disagreeing: 0)
settlement latency at depth 20: 213 of 233 final-chain blocks settled for every honest node; mean 618.4 slots, median 623, max 855; 20 not settled by run end
adversary releases: 0 (target reorg 20 blocks), abandoned: 25; adversary blocks in the honest chain: 0 of 233 (0.0%, stake 30%)
```

prune=300:

```
Tesseract network simulation
  10 pools, 3 epochs (7200 slots), f = 1/20, delay = 2 slots, k = 20, seed = 0
  adversary: pool 0 with 30% of stake, private-chain attack
  KES: HashWots; mean header 1928 bytes over 380 blocks
blocks forged: 380; slots with more than one leader: 8
registrations re-submitted after rollbacks: 0
re-submissions recovered by the submitting pool's own node: 0
honest chain length: 233 blocks (0.032 per slot)
honest rollbacks: 39 total, deepest 1 blocks (during the run)
common prefix at depth 20: held (slots with honest chains disagreeing: 0)
settlement latency at depth 20: 213 of 233 final-chain blocks settled for every honest node; mean 618.4 slots, median 623, max 855; 20 not settled by run end
adversary releases: 0 (target reorg 20 blocks), abandoned: 25; adversary blocks in the honest chain: 0 of 233 (0.0%, stake 30%)
settled-state pruning (issue #200): prune=300 slots; 2011 states dropped; 646 of 2657 stored blocks retain state across 10 nodes; tip states intact: true
pruning refusals: 0 blocks rejected on a pruned parent; 0 finality refusals on a pruned target
```

prune=1200:

```
Tesseract network simulation
  10 pools, 3 epochs (7200 slots), f = 1/20, delay = 2 slots, k = 20, seed = 0
  adversary: pool 0 with 30% of stake, private-chain attack
  KES: HashWots; mean header 1928 bytes over 380 blocks
blocks forged: 380; slots with more than one leader: 8
registrations re-submitted after rollbacks: 0
re-submissions recovered by the submitting pool's own node: 0
honest chain length: 233 blocks (0.032 per slot)
honest rollbacks: 39 total, deepest 1 blocks (during the run)
common prefix at depth 20: held (slots with honest chains disagreeing: 0)
settlement latency at depth 20: 213 of 233 final-chain blocks settled for every honest node; mean 618.4 slots, median 623, max 855; 20 not settled by run end
adversary releases: 0 (target reorg 20 blocks), abandoned: 25; adversary blocks in the honest chain: 0 of 233 (0.0%, stake 30%)
settled-state pruning (issue #200): prune=1200 slots; 1681 states dropped; 976 of 2657 stored blocks retain state across 10 nodes; tip states intact: true
pruning refusals: 0 blocks rejected on a pruned parent; 0 finality refusals on a pruned target
```

### Observed table (Measured)

| scenario | cadence | states dropped | retained / stored | tip states intact | PrunedParent | PrunedTarget | outcomes vs control |
|---|---|---|---|---|---|---|---|
| honest | off (control, counts via prune=100000) | 0 | 3601 / 3601 | true | 0 | 0 | — |
| honest | prune=300 | 2830 | 771 / 3601 | true | 0 | 0 | identical |
| honest | prune=1200 | 2440 | 1161 / 3601 | true | 0 | 0 | identical |
| withhold 30% | off (control, counts via prune=100000) | 0 | 2657 / 2657 | true | 0 | 0 | — |
| withhold 30% | prune=300 | 2011 | 646 / 2657 | true | 0 | 0 | identical |
| withhold 30% | prune=1200 | 1681 | 976 / 2657 | true | 0 | 0 | identical |

"Outcomes identical" was checked programmatically, not by eye: stripping
the two prune-gated lines from each prune-on run leaves text byte-equal
to the control output (all four runs). Every outcome line — blocks
forged (361 honest / 380 withhold), battles, chain length (323 / 233),
rollbacks (75 total deepest 1 / 39 total deepest 1), common-prefix
status, settlement latency, adversary releases — matches the control.

Scope of the fork/rollback cell, plainly: rollbacks did occur (39,
deepest 1; honest 75, deepest 1), but the adversary released **0**
private chains (25 abandoned), so this is not a deep-reorg or
pruning-boundary test — the stress probe below (deepest 5 = k) is the
only cell whose rollbacks reach the pruning depth. And the table's runs
have no finality gadget (`fin` defaults off), so their PrunedTarget
zeros are vacuous; the `fin=1` cells below are the finality evidence.

P1 and P5 confirmed in every cell. P2 consistent but not decomposed:
retained is one aggregate (k-window + side branches + everything stored
since the last call), and no counter separates the parts. P4 confirmed
only in the `fin=1` cells. P3 not confirmed: zero PrunedParent refusals
in every run, including the stress probe — the mechanism needs a block
delivered after its parent's state was pruned. That late-delivered
parents are mostly side-branch states (which pruning never drops) is a
plausible reading, not a measured one; no counter classifies them.

Why prune=1200 drops fewer states than prune=300 (2440 < 2830 honest;
1681 < 2011 withhold): the drop set is computed per call against the
current tip, and the run ends between calls — with period 1200 the last
call is at slot 6000, leaving the final 1,200 slots' settlements unpruned
(≈ 60 blocks/node at 1/20 activity), versus slot 6900 with period 300.
Counts are Measured; the schedule reading follows from the code.

### Finality cells (fin=1, prune=300) — added in review

The table above runs without a finality gadget, so it says nothing about
finality. Matched `fin=1` pairs (plain vote-collection path; the two
certificate finalize sites are not exercised): stripping the two
prune-gated lines from each prune-on run leaves text byte-equal to its
`fin=1` control. Honest: 2,270 finalizations, finalized height 319/319,
safety held, 0 counted refusals, same 2,830 dropped / 771 of 3,601.
Withhold 30%: 1,638 finalizations, height 231/231, safety held, 0
counted refusals, same 2,011 / 646 of 2,657. No finalization forced a
rollback in either cell, so finality-driven switches onto pruned
territory remain unmeasured.

```
Tesseract network simulation
  10 pools, 3 epochs (7200 slots), f = 1/20, delay = 2 slots, k = 20, seed = 0
  no adversary
  KES: HashWots; mean header 1928 bytes over 361 blocks
blocks forged: 361; slots with more than one leader: 12
registrations re-submitted after rollbacks: 0
re-submissions recovered by the submitting pool's own node: 0
honest chain length: 323 blocks (0.045 per slot)
honest rollbacks: 75 total, deepest 1 blocks (during the run)
common prefix at depth 20: held (slots with honest chains disagreeing: 0)
finality: round 20 slots, vote depth 2, committee seats 10; votes cast 3550, invalid votes rejected 0, equivocating votes seen 0
finality safety: held (slots with conflicting finalized blocks across honest nodes: 0; finalizations refused as conflicting: 0)
finalized height over honest nodes: min 319 max 319 (longest honest chain 324); finalizations 2270, of which forced a rollback 0
finality evidence: full vote collection; mean evidence per finalization 12960 bytes
settlement latency at depth 20: 303 of 323 final-chain blocks settled for every honest node; mean 450.2 slots, median 455, max 602; 20 not settled by run end
finality latency (finalized for every honest node): 319 of 323 final-chain blocks; mean 60.3 slots, median 52, max 167; finalized before depth-20 settlement: 319
settled-state pruning (issue #200): prune=300 slots; 2830 states dropped; 771 of 3601 stored blocks retain state across 10 nodes; tip states intact: true
pruning refusals: 0 blocks rejected on a pruned parent; 0 finality refusals on a pruned target
```

```
Tesseract network simulation
  10 pools, 3 epochs (7200 slots), f = 1/20, delay = 2 slots, k = 20, seed = 0
  adversary: pool 0 with 30% of stake, private-chain attack
  KES: HashWots; mean header 1928 bytes over 380 blocks
blocks forged: 380; slots with more than one leader: 8
registrations re-submitted after rollbacks: 0
re-submissions recovered by the submitting pool's own node: 0
honest chain length: 233 blocks (0.032 per slot)
honest rollbacks: 39 total, deepest 1 blocks (during the run)
common prefix at depth 20: held (slots with honest chains disagreeing: 0)
finality: round 20 slots, vote depth 2, committee seats 10; votes cast 3510, invalid votes rejected 0, equivocating votes seen 0
finality safety: held (slots with conflicting finalized blocks across honest nodes: 0; finalizations refused as conflicting: 0)
finalized height over honest nodes: min 231 max 231 (longest honest chain 233); finalizations 1638, of which forced a rollback 0
finality evidence: full vote collection; mean evidence per finalization 12960 bytes
settlement latency at depth 20: 213 of 233 final-chain blocks settled for every honest node; mean 618.4 slots, median 623, max 855; 20 not settled by run end
finality latency (finalized for every honest node): 231 of 233 final-chain blocks; mean 77.1 slots, median 65, max 253; finalized before depth-20 settlement: 231
adversary releases: 0 (target reorg 20 blocks), abandoned: 25; adversary blocks in the honest chain: 0 of 233 (0.0%, stake 30%)
settled-state pruning (issue #200): prune=300 slots; 2011 states dropped; 646 of 2657 stored blocks retain state across 10 nodes; tip states intact: true
pruning refusals: 0 blocks rejected on a pruned parent; 0 finality refusals on a pruned target
```

### Stress probe (k=5, delay=200, prune=60) — refusals still zero

To pressure the refusal paths: a short-chain, side-branch-heavy
parameterisation (delivery 200 slots late, k = 5, pruning every 60
slots). Control and prune runs again agree on every outcome line;
pruning dropped 468 of 3559 stored blocks' states (96 rollbacks,
deepest 5 = k, chain 47 against ~356 stored blocks per node, common
prefix violated at depth 5 in the control too — an artifact of the
stress parameters, not of pruning) and the counted PrunedParent path
refused nothing (finality is off here, so PrunedTarget is vacuous):

```
Tesseract network simulation
  10 pools, 3 epochs (7200 slots), f = 1/20, delay = 200 slots, k = 5, seed = 0
  no adversary
  KES: HashWots; mean header 1928 bytes over 364 blocks
blocks forged: 364; slots with more than one leader: 10
registrations re-submitted after rollbacks: 49
re-submissions recovered by the submitting pool's own node: 10
honest chain length: 47 blocks (0.007 per slot)
honest rollbacks: 96 total, deepest 5 blocks (during the run)
common prefix at depth 5: VIOLATED (slots with honest chains disagreeing: 6527)
settlement latency at depth 5: 1 of 47 final-chain blocks settled for every honest node; mean 788.0 slots, median 788, max 788; 46 not settled by run end
```

```
Tesseract network simulation
  10 pools, 3 epochs (7200 slots), f = 1/20, delay = 200 slots, k = 5, seed = 0
  no adversary
  KES: HashWots; mean header 1928 bytes over 364 blocks
blocks forged: 364; slots with more than one leader: 10
registrations re-submitted after rollbacks: 49
re-submissions recovered by the submitting pool's own node: 10
honest chain length: 47 blocks (0.007 per slot)
honest rollbacks: 96 total, deepest 5 blocks (during the run)
common prefix at depth 5: VIOLATED (slots with honest chains disagreeing: 6527)
settlement latency at depth 5: 1 of 47 final-chain blocks settled for every honest node; mean 788.0 slots, median 788, max 788; 46 not settled by run end
settled-state pruning (issue #200): prune=60 slots; 468 states dropped; 3091 of 3559 stored blocks retain state across 10 nodes; tip states intact: true
pruning refusals: 0 blocks rejected on a pruned parent; 0 finality refusals on a pruned target
```

## Gaps (stay Gaps)

- `FinalizeError::PrunedTarget` had no test pinning it anywhere in
  the repo (issue #204), and review reading suggested it may be
  unreachable as written: it fires only if the longest stored chain
  through the target is stateless, but a state is dropped only for an
  ancestor more than k behind the then-tip, and that tip is a higher
  stored descendant of the same target — so the longest chain through
  the target is never the pruned block. Addressed (issue #204): the
  argument is now pinned and stress-checked (not proved) —
  `tests/chain_pruned_target.rs` pins the naive case directly
  (prune, then finalize the pruned block returns `Ok(0)`, ancestor
  of the tip) and sweeps randomized finalize/prune/boost/adopt
  sequences over forked stores asserting the refusal never fires
  (observed sweep: 132 blocks built, 70 states pruned, 753 finalize
  calls of which 369 targeted a block whose state was pruned, zero
  `PrunedTarget`). The sweep also classifies every pruned-target
  outcome as observed data: 11 resolved in place (`Ok(0)`), 358
  were refused `Conflict`, none switched in the sampled region.
  The switch branch itself is reachable with a pruned target — a
  directed pin in the same file constructs one (boost-driven tip
  shrink, then a second capped switch drops the pruned block from
  the tip's ancestry) and it finalizes `Ok(1)` onto its live-state
  descendant, never `PrunedTarget`: the destination argument above
  is the one that carries the guard. The variant stays as a
  fail-closed guard. The silent `adopt_genesis` / `adopt_heaviest`
  stateless refusals are likewise unpinned.
- Neither counted refusal path fired in any run reported here
  (Measured: zero PrunedParent in all cells; zero PrunedTarget in the
  two `fin=1` pruning cells, vacuous elsewhere). `PrunedParent` is
  pinned by a unit test (tests/chain.rs:350-365); `PrunedTarget` is
  covered by the invariant sweep above (it never fired there either).
- Unmeasured in the simulator runs reported in this file: a
  private-chain release or finality-forced switch landing on pruned
  territory, Peras `adopt_heaviest` under pruning, certificate
  finalize sites, retained-state decomposition, and any seed but 0.
  (The #204 unit-test sweep above does exercise plain
  `adopt_heaviest` and finalize switches under pruning, in the test
  suite rather than the simulator.)
- The tip-state invariant remains argued, not machine-checked.

## Labels

All counts above: Measured (netsim release binary, this tree, seeds 0,
commands verbatim above). Predictions P1-P5: frozen before coding in the
issue comment. Schedule reading of the period difference: follows from
the code. Gaps section: observed absences.
