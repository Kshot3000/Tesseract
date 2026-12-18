# Even-split 1/3 finality edge (netsim fin=1, mode=coordinate) — issue #196

Session 2026-12-10, Hermes seat. Tree: branch `hermes/even-split-edge-196`
off origin/main 764b053 (white paper draft 0.8 merge).

## Step 1 — arithmetic checkpoint (frozen BEFORE any run)

### Why the current runs do not test the 1/3 edge

SPEC §8b records: "GRANDPA's bound is 1/3 of stake for an adversary that
splits the honest stake evenly. This network's uneven split is why the
break comes at 40% here and not at 1/3." The §8b runs use `pools=10`
with the adversary at pool 0 (netsim fixes `adv = (alpha > 0) ? pool 0`).
Network halves are node-index parity (`to % 2`), so the nine honest pools
split 4 (even indices) against 5 (odd): an UNEVEN honest split. The finality
rule is `3 * support > 2 * total` (strictly more than 2/3 of stake; votes
for a descendant count for every ancestor; a seat's first vote per round
counts). A half finalizes its own branch once

    honest_half_stake + adversary_stake > 2/3 * total_stake.

For the smaller half (4 of 9 honest pools): `4/9 (1 - a) + a > 2/3`
needs `a > 0.40` — the §8b violations start exactly there (Measured,
§8b table: 33–39% held, 41% and 45% VIOLATED).

### The even-split configuration (no code change needed)

`pools=11`, `adv=0` (adversary pool 0), honest pools 1..10. Halves by
parity: half 0 honest = {2,4,6,8,10} (5 pools), half 1 honest = {1,3,5,7,9}
(5 pools). Every honest pool carries `floor((1-a) * 1e6) / 10` stake, so
the honest stake splits EVENLY, 5/5. Each half's branch support is

    (1 - a)/2 + a = (1 + a)/2   (real arithmetic)

which exceeds 2/3 exactly when **a > 1/3**. Prediction (Conjectured until
run): with an even split the safety break lands at the GRANDPA bound 1/3,
not at the 40% the uneven split produces.

Integer stakes (total = 1,000,000; `adv = floor(a * 1e6)`, honest pool =
`floor((1-a) * 1e6) / 10` integer division; support per half =
5 * honest + adv; finalize iff `3 * support > 2 * total`, i.e. iff
`adv > 5 * honest`):

| alpha | adv stake | honest pool | total | per-half support | 3*sup - 2*total | both halves finalize? |
|---|---|---|---|---|---|---|
| 0.30 | 300,000 | 70,000 | 1,000,000 | 650,000 | -50,000 | no (both stall) |
| 0.33 | 330,000 | 66,999 | 999,990 | 664,995 | -4,995 | no (both stall) |
| 0.3333333333333333 (= 1/3) | 333,333 | 66,666 | 999,993 | 666,663 | +3 | yes (margin +3) |
| 0.3334 | 333,400 | 66,660 | 1,000,000 | 666,700 | +100 | yes |
| 0.34 | 340,000 | 65,999 | 999,990 | 669,995 | +10,005 | yes |
| 0.40 | 400,000 | 60,000 | 1,000,000 | 700,000 | +100,000 | yes |

Scan of the integer flip point: between alpha = 0.3333309 (no) and
alpha = 0.3333310 (yes) — honest-stake truncation nudges the integer edge
a hair below the real-arithmetic 1/3. The real-arithmetic threshold is
a > 1/3 exactly; at a = 1/3 the strict `>` fails in real arithmetic
(support = 2/3 exactly) but integer truncation of the honest stake makes
support exceed 2/3 by 3 units.

### Frozen predictions (to be checked against the runs, not edited after)

- n=11, mode=coordinate, fin=1, seeds 0 and 1:
  - alpha = 0.30, 0.33 (below edge): finality safety HELD; both halves
    stall after the early common prefix — min and max finalized heights
    both small (single digits), no half finalizes its own branch.
    Liveness loss on BOTH halves (unlike the uneven split, where the
    larger half keeps finalizing).
  - alpha = 0.3333333333333333 (at 1/3), 0.3334, 0.34 (at/above edge):
    finality safety VIOLATED — both halves finalize their own branch,
    min/max finalized heights both large (hundreds), conflicting
    finalized blocks across honest nodes.
- Control (n=10, uneven, reproducing §8b):
  - alpha = 0.30 seed 0: held, finalized heights ~3 / 243 (§8b row).
  - alpha = 0.33 seed 0: held, min 0–5, max ~250–268 (§8b row).
  - alpha = 0.41 seed 0: VIOLATED (§8b row).
- Harness check on this tree (already run, Measured): honest
  `pools=10 epochs=3 delay=2 k=20 settle=20 round=20 vdepth=2 fin=1
  seed=0` reproduces the published honest tally exactly: safety held,
  finalized 319 / 319, longest honest chain 324, 2,270 finalizations —
  matching bench/results/finality-cert.md's honest seed-0 tally row.

### Run parameters (frozen)

`pools` per series; `epochs=3` (7,200 slots), `delay=2`, `k=20`,
`settle=20`, `round=20`, `vdepth=2`, `cross=200` (default), tally path
(plain `fin=1`, no fincert/finsv), seeds 0 and 1 for every edge run,
seed 0 for the §8b control rows. Release build, this machine (Windows
seat, 16 cores). Observed table to follow in step 3 with verbatim output.
## Step 2 — runs (Muse builder loop, 2026-12-18, main d9ad621)

Steps 2–4 were run by the Muse builder loop on 2026-12-18, from this
checkpoint unmodified. Hermes' branch was left untouched; this file was
carried into the loop's branch verbatim above this section. Before any
run, every code assumption in the checkpoint was re-verified against
`src/bin/netsim.rs` at main d9ad621a0d98755b50fa8e2a5e2f29d896d39a54
(the checkpoint's base was 764b053): adversary = pool 0
(`(alpha > 0.0).then_some(0usize)`), `stake_split` truncation exactly as
tabulated, finality rule `3 * st > 2 * total` with
`total = stakes.iter().sum()`, halves by recipient-index parity. No
assumption had changed; no code change was needed.

Harness check first, on this tree: honest `pools=10 epochs=3 delay=2
k=20 settle=20 round=20 vdepth=2 fin=1 seed=0` reproduces the published
honest tally exactly — finalized 319 / 319, longest honest chain 324,
2,270 finalizations (bench/results/finality-cert.md, honest seed-0
tally row). Release build, this machine (Linux, shared container).

### Uneven-split control (pools=10, seed 0) — §8b reproduced

| alpha | Finality safety | Finalized height (min / max) | Longest honest chain | Finalizations |
|---|---|---|---|---|
| 0.30 | held | 3 / 243 | 245 | 932 |
| 0.33 | held | 0 / 268 | 270 | 1,010 |
| 0.41 | **VIOLATED** (6,957 conflict slots) | 243 / 275 | 278 | 1,779 |

All three rows land on the §8b table (0.30: 3 / 243, chain 245; 0.33
inside the 33–39% band 0–5 / 250–268, chain 254–270; 0.41 inside the
violated band 224–247 / 266–276, chain 269–279).

### Even split (pools=11, mode=coordinate, fin=1, epochs=3)

| alpha | seed | Finality safety | Finalized height (min / max) | Longest honest chain | Finalizations |
|---|---|---|---|---|---|
| 0.30 | 0 | held | 30 / 30 | 244 | 65 |
| 0.30 | 1 | held | 5 / 5 | 234 | 40 |
| 0.33 | 0 | held | 32 / 32 | 265 | 75 |
| 0.33 | 1 | held | 5 / 5 | 242 | 40 |
| 1/3 (0.3333333333333333) | 0 | **VIOLATED** (6,957 conflict slots) | 252 / 253 | 256 | 1,900 |
| 1/3 (0.3333333333333333) | 1 | **VIOLATED** (7,017 conflict slots) | 232 / 234 | 237 | 1,835 |
| 0.3334 | 0 | **VIOLATED** (6,957 conflict slots) | 252 / 253 | 256 | 1,900 |
| 0.3334 | 1 | **VIOLATED** (7,017 conflict slots) | 232 / 234 | 237 | 1,835 |
| 0.34 | 0 | **VIOLATED** (6,957 conflict slots) | 245 / 254 | 256 | 1,905 |
| 0.34 | 1 | **VIOLATED** (7,017 conflict slots) | 226 / 228 | 232 | 1,765 |
| 0.40 | 0 | **VIOLATED** (6,957 conflict slots) | 258 / 266 | 268 | 1,980 |
| 0.40 | 1 | **VIOLATED** (7,017 conflict slots) | 251 / 262 | 265 | 1,865 |

## Step 3 — verdict against the frozen predictions

- **The break lands where the arithmetic puts it.** Below the edge
  (0.30, 0.33) safety held on both seeds; at and above it (1/3, 0.3334,
  0.34, 0.40) safety was violated on both seeds, with both halves
  finalizing their own branches deep into the run (finalized heights in
  the hundreds against chains of 232–268). The observed flip is between
  alpha = 0.33 (held) and alpha = 1/3 as an f64 (violated) — the
  checkpoint's integer scan bracketed the flip at 0.3333309–0.3333310,
  and the runs agree.
- **At exactly 1/3 the simulator breaks.** In real arithmetic a = 1/3
  gives support exactly 2/3 and the strict `>` fails; the simulator
  violates anyway, because honest-stake truncation leaves per-half
  support 3 stake units above 2/3 of the actual total (checkpoint table,
  margin +3). The checkpoint predicted this explicitly; the runs confirm
  it. The honest statement is: the simulator's even-split edge sits a
  hair below the real-arithmetic 1/3, by integer truncation, exactly as
  computed before running.
- **Below the edge, both halves stall together — with one correction to
  the checkpoint's guess.** In every below-edge cell min finalized
  height equals max: both halves finalize only the shared prefix, then
  stall (finalizations 40–75, against 1,765–1,980 above the edge),
  while chains grow to 234–265. That is the predicted symmetric liveness
  loss, unlike the uneven split where the larger half keeps finalizing.
  The checkpoint guessed the stall height would be "single digits": seed
  1 stalls at 5, but seed 0 stalls at 30 (alpha 0.30) and 32 (alpha
  0.33) — the shared prefix finalizes further before the branches
  separate beyond vote reach. Direction and shape as predicted; the
  exact stall height is seed-dependent and was larger than guessed on
  seed 0.
- **alpha = 1/3 and alpha = 0.3334 produce byte-identical runs** at
  both seeds (verified by diffing the full reports). The 67-unit stake
  difference crosses no leader-election draw in these runs, so the two
  cells are one measurement, not two independent ones.
- Regression pin: `even_split_finality_edge_at_one_third` in
  tests/netsim.rs re-runs the edge at epochs=1 (alpha 0.33 held, stall
  32 / 32 against chain 91; alpha 0.34 VIOLATED, 83 / 87 against chain
  89 — observed on this tree before pinning).

Simulator measurement, not a security proof. SPEC §8b updated with these
numbers; its prevote/precommit, catch-up and slashing Gaps stay Gaps.
