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