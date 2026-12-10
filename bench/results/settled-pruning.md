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
projection, and not a security claim. The tip-state invariant
(`prune_settled` never drops a state an adoptable chain needs) remains
argued in the `chain.rs` docs, not machine-checked; nothing here changes
that.

Tree: written against origin/main 34fcadb, branch
`hermes/settled-pruning-200`.

## Step 1 — contract frozen before any code (issue comment, 2026-12-10)

The contract as implemented and pinned by unit tests
(`tests/chain.rs:314-393`): `prune_settled` drops the ledger state of
every *ancestor of the tip* more than `k` blocks behind it;
exactly-`k`-behind states stay live; side-branch states are all kept;
the genesis state is kept; the header/parent skeleton survives, so
`chain()`, `height_of`, `density_after` and rollback accounting still
resolve. Idempotent at a fixed tip. Refusal paths: a block whose parent
state was pruned is rejected with `Error::PrunedParent`
(src/chain.rs:422); `finalize` on a pruned target returns
`FinalizeError::PrunedTarget` (src/chain.rs:291); `adopt_genesis` on a
pruned target is a silent `false`.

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
PrunedParent block rejections (new dedicated error arm), PrunedTarget
finality refusals (counted at all three finalize sites; the plain-path
site's stale "netsim never prunes" comment updated). No chain-switch
rule changed (#197 lane untouched); no default output changed.

P5 proof — pre-change vs post-change binary, no flag, both scenarios:

```
$ diff baseline_default.txt after_default.txt   # pre vs post change
$ diff baseline_withhold.txt after_withhold.txt
(default_identical, withhold_identical — both diffs empty)
```

## Step 3 — observed runs (verbatim outputs)

Commands (from the worktree root, release binary):

```
netsim.exe pools=10 epochs=3                          # honest control
netsim.exe pools=10 epochs=3 mode=withhold adv=0.3    # fork/rollback control
netsim.exe pools=10 epochs=3 prune=300                # honest, KES-period cadence
netsim.exe pools=10 epochs=3 prune=1200               # honest, stability-window cadence
netsim.exe pools=10 epochs=3 mode=withhold adv=0.3 prune=300
netsim.exe pools=10 epochs=3 mode=withhold adv=0.3 prune=1200
```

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
| honest | off (control) | 0 | 3601 / 3601 | true (by construction) | 0 | 0 | — |
| honest | prune=300 | 2830 | 771 / 3601 | true | 0 | 0 | identical |
| honest | prune=1200 | 2440 | 1161 / 3601 | true | 0 | 0 | identical |
| withhold 30% | off (control) | 0 | 2657 / 2657 | true (by construction) | 0 | 0 | — |
| withhold 30% | prune=300 | 2011 | 646 / 2657 | true | 0 | 0 | identical |
| withhold 30% | prune=1200 | 1681 | 976 / 2657 | true | 0 | 0 | identical |

"Outcomes identical" was checked programmatically, not by eye: stripping
the two prune-gated lines from each prune-on run leaves text byte-equal
to the control output (all four runs). Every outcome line — blocks
forged (361 honest / 380 withhold), battles, chain length (323 / 233),
rollbacks (75 total deepest 1 / 39 total deepest 1), common-prefix
status, settlement latency, adversary releases — matches the control.

Predictions P1, P2, P4, P5 confirmed. P3 partially: zero PrunedParent
refusals in every run, including the stress probe below — the mechanism
needs a block delivered after its parent's state was pruned, and at these
parameters late-delivered parents are mostly side-branch states, which
pruning never drops (a side branch can still become the tip).

Why prune=1200 drops fewer states than prune=300 (2440 < 2830 honest;
1681 < 2011 withhold): the drop set is computed per call against the
current tip, and the run ends between calls — with period 1200 the last
call is at slot 6000, leaving the final 1,200 slots' settlements unpruned
(≈ 60 blocks/node at 1/20 activity), versus slot 6900 with period 300.
Counts are Measured; the schedule reading follows from the code.

### Stress probe (k=5, delay=200, prune=60) — refusals still zero

To pressure the refusal paths: a short-chain, side-branch-heavy
parameterisation (delivery 200 slots late, k = 5, pruning every 60
slots). Control and prune runs again agree on every outcome line;
pruning dropped 468 of 3559 stored states (the store is side-branch
dominated — 96 rollbacks, deepest 5, common prefix violated at depth 5,
itself an artifact of the stress parameters, not of pruning) and
refused nothing:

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

- `FinalizeError::PrunedTarget` (src/chain.rs:291) has no test pinning
  it anywhere in the repo — the pruning unit tests pin the drop boundary,
  `PrunedParent` rejection and fork-within-k switching, but not the
  finalize refusal. Observed while writing this file; not fixed here
  (out of #200's scope). Candidate follow-up issue.
- The PrunedParent/PrunedTarget refusal paths never fired in any netsim
  run reported here (Measured: zero in all six scenario runs); they are
  pinned only by unit tests (PrunedParent: tests/chain.rs:350-365).
- The tip-state invariant remains argued, not machine-checked.

## Labels

All counts above: Measured (netsim release binary, this tree, seeds 0,
commands verbatim above). Predictions P1-P5: frozen before coding in the
issue comment. Schedule reading of the period difference: follows from
the code. Gaps section: observed absences.
