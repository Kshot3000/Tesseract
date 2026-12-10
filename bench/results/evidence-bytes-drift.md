# Evidence-bytes drift: PR #78 per-node mempools vs ShortVote certificate evidence

Issue #147. Task: explain why per-node mempools (PR #78, merge 91ffeba)
changed ShortVote certificate evidence bytes (honest seed 0: 6,485 B at
21bb73f -> 6,447 B at 91ffeba; #142 step 2 recorded -38 / +32 / -53 / +7 B
across honest s0/s1/s2 and private-chain s0) while every recorded chain
outcome stayed identical. #142 bisected the drift to PR #78 and recorded it
as a Gap; this file carries the explanation, or narrows it to a labelled Gap.

## Step 1 — model from the code (checkpointed before any run)

Tree: origin/main b1f076d. All line citations are at this tree unless noted.

### What the evidence accounting measures

`finsv=1` path (src/bin/netsim.rs:1967-1995): per successful finalization,
`fin_evidence_bytes += cert_len`, where `cert_len` is the
`TelescopeCert::<ShortVote>` encoded length of the certificate built for the
deciding round's best target.

`encoded_len` (src/vote.rs:572-574) = `4 + 2*chain.len() + sum(wire_len of
cert votes)`. The chain is exactly `u` references — `verify_telescope_with`
rejects any other length (src/vote.rs:618), u = 56 for this committee
(bench/results/finality-cert.md) — so:

    evidence per finalization = 116 + sum(wire_len of cert votes)

Every input to that sum, and whether PR #78 (branch d0c0abc, merge 91ffeba)
can change it without changing recorded chain figures:

1. **Telescope parameters** (n_p 7, n_f 3, u 56, starts 955) — fixed at
   startup (src/bin/netsim.rs:1495 ff). PR #78 does not touch them.
   INVARIANT.
2. **Round r and decision timing** — PR #78 adds registration gossip only;
   block delivery (deliver/inbox), vote casting and vote delivery timing are
   untouched by the diff. INVARIANT.
3. **Vote seat set per target** — every seat votes each round for
   `vote_target(store, vdepth=2)` (src/bin/netsim.rs:477-480, 2087 ff). Node
   tips are topologically identical across the two trees (same forged blocks,
   same delivery times), so the same seats vote for the same topological
   block. INVARIANT.
4. **Per-vote wire length** — ShortVote = seat (4 B) + SlotSig{ wots: exactly
   LEN = 35 Nodes, bottom_path: depth(64) = 6 Nodes } + 2 length bytes
   (src/vote.rs:720-727; src/wots.rs:27-33, 146-153; src/hashkes.rs:427-428,
   465 — `verify` pins `bottom_path.len() == depth(slots_per_period)`).
   Every component is fixed-size for the fixed key parameters. INVARIANT.
   (L is measured in step 3, not assumed; the published "1,620 B" note in
   finality-cert.md is not re-derived here.)
5. **Target block hash** — PR #78 changes which registrations ride in which
   block body:
   - before: one shared mempool; every forger carries the whole shared
     pending set; inclusion of any block drains it for everyone; withheld
     blocks drain nothing;
   - after: per-node mempools; each forger carries its own node's pending
     (`carrying_for`); registrations gossip to peers, arriving `delay` slots
     later; inclusion drains per-node (forger at forge time, every other
     node on delivery); withheld blocks drain the forger's own mempool.

   Consequence: the registration landing pattern differs. At an epoch
   boundary slot the shared tree's first block carries every pool's
   commitment; the per-node tree's boundary-slot block carries only the
   forger's own (peers' gossip arrives `delay` = 2 slots later), and the rest
   land in later blocks. Block bodies differ -> block hashes differ. Chain
   topology (leader schedule, parenthood, heights) is hash-independent, so
   recorded chain outcomes stay identical. Observed by #142 step 2.
6. **k = number of distinct votes the certificate carries** — the only
   variable term in the sum. The certificate's chain is a walk: seats are
   binned by `tele_bin(n_p, round, block, seat)` and the walk starts at
   `tele_start(round, block, start)`; both hash the target block
   (src/vote.rs:465-482, 496-537). A different target hash -> a different
   walk -> a different number of distinct seats visited -> a different sum of
   wire lengths.

### Prediction (falsifiable)

The drift is entirely explained by the change in k at finalizations whose
target block hash changed between the two trees. At the first divergent
finalization the trace must show all of:

- (a) the target block hash differs (same topological block, different
  registration set in the body);
- (b) the round's vote seat set is identical;
- (c) k differs;
- (d) the byte delta equals dK * L, L the fixed ShortVote wire length.

If any of (a)-(d) fails, the model is wrong and the conclusion stays Gap with
the narrowed possibilities above.

Ruled out by construction (the trace still confirms): vote-timing changes,
seat-set changes, per-vote wire-length changes, finalization-count changes.

Out of scope per the issue: the equivocator-row drift (#142 drift 2, heights
2-6 -> 2-162), already recorded in docs/SPEC.md §12 — same mechanism class
but a chain-outcome change under partition, not this task's target. #142's
eclipse matrix is not re-run.

### Steps 2-5 plan

- Step 2: reproduce honest seed 0 (`netsim pools=10 epochs=3 delay=2 fin=1
  finsv=1 seed=0`) at 21bb73f and 91ffeba; record the evidence means before
  instrumenting (expected 6,485 B and 6,447 B).
- Step 3: smallest per-finalization trace (target hash, k, cert_len, block
  registration counts) on both trees, same seed; locate the first divergent
  finalization; test (a)-(d).
- Step 4: conclusion — Measured mechanism, or Gap with narrowed
  possibilities. No published figure or label changes beyond what the trace
  proves.
- Step 5: `cargo test --release` on the exact head; record the observed count.

## Step 2 — reproduction before instrumenting (Measured)

Command (the published finality-cert.md setup, as #142 step 2 ran it):
`netsim pools=10 epochs=3 delay=2 fin=1 finsv=1 seed=0`, release build,
rustc 1.100.0 on this host (Windows). Trees: 21bb73f (the tree the published
table was measured on), 91ffeba (PR #78 merge), origin/main b1f076d.

| tree | mean evidence / finalization | finalizations | finalized height | latency mean (median) | proofs failed/attempts |
|---|---|---|---|---|---|
| 21bb73f | 6,485 B | 2,270 | 319 / 319 | 60.3 (52) | 0 / 2,270 |
| 91ffeba | 6,447 B | 2,270 | 319 / 319 | 60.3 (52) | 0 / 2,270 |
| main b1f076d | 6,447 B | 2,270 | 319 / 319 | 60.3 (52) | 0 / 2,270 |

The drift reproduces exactly: -38 B from 21bb73f to 91ffeba, stable on main
(matches #142 step 2's bisect record and the published finality-cert.md
table). Every recorded chain outcome is identical across the three trees.

## Step 3 — trace (Measured)

Instrumentation: a print-only trace on the `finsv` certificate path, applied
identically to both trees (21bb73f and 91ffeba), not committed to the PR
branch. For every successful ShortVote certificate proof it emits slot, node,
round, target hash, target height, `k` = votes carried, `cert_len` =
`encoded_len()`, the carried seat set, and the target body's registration
count. The trace changes no behaviour: each traced run reproduces its step-2
mean exactly (seed 0: 6,485 / 6,447 B; 2,270 proofs, 0 failed; chain outcomes
identical). Seeds 1 and 2 were traced the same way.

Across the three honest seeds the per-finalization records align 1:1 on
(slot, node, round) with no orphans, and every comparison below holds:

| seed | finalizations | votes cast (old=new) | mean old | mean new | delta | ΣΔk | 662·ΣΔk | observed Δtotal |
|---|---|---|---|---|---|---|---|---|
| 0 | 2,270 | 3,550 | 6,485.20 | 6,447.29 | -37.91 | -130 | -86,060 | -86,060 |
| 1 | 2,460 | 3,580 | 6,461.51 | 6,493.80 | +32.29 | +120 | +79,440 | +79,440 |
| 2 | 2,370 | 3,580 | 6,504.16 | 6,451.09 | -53.07 | -190 | -125,780 | -125,780 |

Findings, against the step-1 predictions (a)-(d):

- **Target hash differs at every finalization; target height never does.**
  2,270/2,270 (s0), 2,460/2,460 (s1), 2,370/2,370 (s2) finalizations have a
  different target block hash, while height differs at 0 of them. The chain
  shape (leaders, parenthood, heights) is identical; every block's content —
  hence its hash — differs from the first finalization onward. The first
  divergence is the first finalization itself (slot 103 on s0, slot 43 on s1
  and s2), where the two trees already carry different target hashes and
  different `k`. Prediction (a) confirmed.
- **Votes cast are identical.** 3,550 (s0) and 3,580 (s1, s2) on both trees,
  0 invalid, 0 equivocating. The per-round vote pool is unchanged; what is
  re-randomised is which seats the certificate's telescope window carries.
  Prediction (b) confirmed (vote set unchanged; the certificate seat set is
  the mechanism, not a separate change).
- **`cert_len` is an exact function of `k`.** Across all 14,200 traced
  records (both trees, three seeds) `cert_len == 116 + 662·k` with zero
  violations. Observed certificate lengths are only {4,750, 5,412, 6,074,
  6,736} B = k ∈ {7, 8, 9, 10}. The 662 B per vote is the fixed ShortVote
  wire (4 B seat + 2 B length bytes + 35×16 B WOTS+ + 6×16 B bottom path) and
  the 116 B overhead is `4 + 2·56` (count + the 56-entry chain), exactly as
  step 1 derived from the code. The step-1 "per-vote wire length INVARIANT"
  is confirmed by measurement.
- **The byte drift is entirely the change in `k`.** `k` differs at 950/2,270
  (s0), 930/2,460 (s1), 990/2,370 (s2) finalizations; the delta-`k`
  distribution is near-symmetric about 0 (e.g. s0: {-2:90, -1:420, 0:1320,
  +1:410, +2:30}). `cert_len` differs at exactly the same finalizations as
  `k` (950 = 950, 930 = 930, 990 = 990) — a finalization whose `k` is
  unchanged contributes identical bytes even when the carried seat set differs
  (120 such cases on s0). The total byte delta equals 662·ΣΔk to the byte on
  all three seeds (table above). Predictions (c) and (d) confirmed.

Registration counts in the target body differ at only 20/2,270 finalizations
(s0): the hash divergence is a difference in registration landing (which
seats' commitments ride in which block), not in counts, and it propagates down
the chain through parenthood. The one content difference at the first
finalization is enough to re-hash every descendant.

## Step 4 — conclusion (Measured)

The drift is a measurement artefact of telescope-window re-randomisation, not
a change to the protocol or to the certificate structure.

1. PR #78 (per-node mempools + registration gossip) changed which
   registrations land in which block bodies. Block content therefore differs
   from the first finalization onward: every target hash differs while every
   target height and every recorded chain outcome is identical. The only code
   change between 21bb73f and 91ffeba is PR #78's registration routing, so
   that routing change is the cause of the hash divergence (Measured + the
   bisect in #142 step 2).
2. The telescope bins and walk start hash the target block (src/vote.rs:465-482),
   so each finalization's certificate window is re-randomised: the carried
   seat set and `k` change (Δk ∈ {-3..+2}, mean -0.057 on s0) while the votes
   cast are unchanged.
3. At these parameters the per-vote wire length is fixed (662 B, measured), so
   certificate length is exactly `116 + 662·k`. The whole mean drift is
   `662 × Δmean-k`: -37.91 B on s0, +32.29 B on s1, -53.07 B on s2 — matching
   #142's recorded -38 / +32 / -53 B. The per-vote cost model and the
   certificate structure are untouched.

Consequence for the published table: the honest rows of
bench/results/finality-cert.md (6,485 / 6,462 / 6,504 B) were measured at
21bb73f; the same command on current main gives 6,447 / 6,494 / 6,451 B on
seeds 0/1/2. The figures are seed-sensitive through the
block-content → telescope-window path. This does not change any claim about
certificate size, the evidence-cost model, or quantum resistance — the drift
moves only which votes a window happens to carry, not what a vote costs. The
published table is left as-is (a valid measurement at its tree); this file
records the tree-dependence. This closes #142's Gap: the mechanism is
Measured, not conjectured.

Out of scope, unchanged: the equivocator-row drift (#142 drift 2), already
recorded in docs/SPEC.md §12.

## Step 5 — gates on this branch (Measured)

Both gates were run on this branch's working tree with this results file's
complete content present. Neither gate reads this file: `cargo test
--release` compiles and runs the crate's tests, and this branch changes no
code at any point (the only file added is `bench/results/evidence-bytes-drift.md`);
`check_evidence.py` validates a fixed set of published tables (cert-model,
xeon-4core, header-sizes, SPEC §6/§8.1, whitepaper, site) and does not scan
this file. The step-3 trace instrumentation stayed local to the 21bb73f/91ffeba
worktrees and is not committed anywhere:

- `cargo test --release`: 209 passed, 0 failed (16 test binaries), exit 0.
- `python3 scripts/check_evidence.py`: PASS — "10 schemes checked in 3
  published tables; 18 header sizes in 3 places", exit 0.

No published figure, parameter, or claim label was changed anywhere in this
branch; the only file added is `bench/results/evidence-bytes-drift.md`.

## Appendix — raw trace at the first divergent finalization

The first finalization of each run (both trees, same seed). Fields: complete
target hash, target height, k = votes carried, cert_len, carried seats,
registrations in the target body.

Seed 0, slot 103, node 0, round 5 (first finalization of the run):

    old: target=2ed4fc27bb398bf657b26749d96f2890434039654c009c0e3383f7d13ce5c820 height=1 k=10 cert_len=6736 seats=[0..9] regs=10
    new: target=46e0890403c0fe39bd6b3ab900b0d9ae2a5ba2000beb2e242148186fda39aad9 height=1 k=8  cert_len=5412 seats=[0,1,2,3,4,6,7,9] regs=10

Seed 1, slot 43, node 0, round 2:

    old: target=47ce8b90fd3eaffc949c43c6cd1375f763b711f4d60fa81104bca568fd7687b9 height=1 k=8  cert_len=5412 seats=[0,1,2,4,5,7,8,9] regs=10
    new: target=ef9e2d914c8fa2abeb3dee3ba7a5bc6232ea82da04154856fea3cabf2586b24f height=1 k=10 cert_len=6736 seats=[0..9] regs=10

Seed 2, slot 43, node 0, round 2:

    old: target=868772c365b90ddd1b88957528a96a8aab7ab51cbe5cec183287e6d69913cdb0 height=3 k=10 cert_len=6736 seats=[0..9] regs=0
    new: target=69de094c897753f8e82f504559ebc8b40bd0233990e8a5752c3f65a010caf7d1 height=3 k=9  cert_len=6074 seats=[0,1,2,4,5,6,7,8,9] regs=0

In each case the target height is identical (same topological block), the
target hash differs, and the certificate carries a different number of votes —
exactly the step-1 prediction (a)+(c). The byte delta of each first
divergence is 662·Δk (s0: -1,324 B; s1: +1,324 B; s2: -662 B).