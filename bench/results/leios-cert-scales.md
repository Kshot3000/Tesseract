# PQ Leios certificate cost at Leios committee scales (issue #515, board #514)

Research record for issue #515 (workstream 2 of board #514). Every Measured number below
was produced by one run of `examples/leios_certs` on alien in this session; the raw output
of each run is embedded verbatim. Upstream figures are Cited with sources; anything not
run here is labelled Gap. Research/test only: no fees, no real funds, no mainnet.

## Recorded commit and environment

- Repo commit: `5e64359` (branch `hermes/leios-cert-scales-515`, off origin/main `b2f0405`,
  the merge of PR #513) — the exact tree the alien clone checked out and ran.
- Date of runs: 2026-12-18 (CST), Hermes seat.
- Alien: Windows 11 host with Ubuntu 24.04 in WSL2 (distro `octanode`), clone `/root/tesseract-57`
  at the commit above; restored to `hermes/wots-verify-57@6581` and cleaned after the runs.
- CPU: 11th Gen Intel Core i9-11900KF @ 3.50GHz; WSL reports 6 visible CPUs.
- RAM: 31 GiB total, 30 GiB free at run time (WSL limit).
- Kernel: `6.18.58.1-microsoft-standard-WSL2`. Toolchain: `rustc 1.100.1 (20ddd0171 2026-11-25)`,
  `cargo 1.100.1 (3acc79c0c 2026-11-05)`.
- GPUs: 2x NVIDIA GeForce RTX 3090 (sm_86), driver 621.47; free VRAM at run time GPU0 2546 MiB,
  GPU1 3014 MiB (of 24576 MiB each) — the resident Hermes model stayed fully GPU-resident across
  the whole run and was never touched. **The bench is CPU-only**: the crate carries no GPU- or
  batch-assisted vote-verification code path (the merged GPU probes, `bench/gpu-merkle` and
  `bench/gpu-wots/`, cover Merkle parents and WOTS+ fixtures, not certificates), so no GPU leg
  was run — Gap, see Limits.
- All timings are single-shot `Instant` measurements, single-threaded, one run per scale; no
  repeat-variance analysis was run.

## Where the committee scales come from (Cited)

The packet forbids assuming 500 seats is Leios's scale. The scales measured are the ones the
upstream design reports, each with its source:

- **900 seats, tau = 0.75** — CIP-164 Table 7 (Feasible Protocol Parameters): committee size
  `leiosCommitteeSize` N_c = 900 seats, "covers ~99% of mainnet active stake (890 pools reach
  99% at epoch 649), with a 113 B certificate bitfield"; quorum stake threshold tau = 0.75.
  <https://cips.cardano.org/cip/CIP-0164> (CIP-0164, Proposed, updated 2026-12-08). The Leios
  technical design document records the same feasible value (~900 seats, protocol parameter 43):
  <https://leios.cardano-scaling.org/leios-design.pdf>.
- **500 seats** — ouroboros-leios technical report 1 (Feb 2024 snapshot): committees smaller
  than the decentralization parameter k = 500 were not considered; its certificate budget
  analysis uses n = 500, n_f = 0.6 n. Kept as the secondary scale because it is the earlier
  Leios design point and bridges to the existing 500-seat record in `vote-cert.md`.
  <https://github.com/input-output-hk/ouroboros-leios/blob/main/docs/technical-report-1.md>
- **448 and 208 seats** — simulation-observed committee sizes on CIP-164's mainnet-like
  topologies: the 1500-node midi-mainnet yields 448, the 750-node mini-mainnet yields 208
  (stake-based truncation, 'top-stake-fraction'); CIP-164 Design Decisions, citing the 2026w18
  analysis <https://github.com/input-output-hk/ouroboros-leios/tree/main/analysis/sims/2026w18>.
- **1500 seats** — the 'everyone votes' upper bracket CIP-164 cites ("at 750 and 1500 voters
  per EB"), measured here to bracket the 900-seat recommendation from above.

Committee semantics (CIP-164, Committee Structure / Cited): the epoch's committee is the top
N_c pools by active stake (stake-based truncation at the epoch boundary); every member is
eligible to vote on every EB and every vote carries its pool's stake weight. The live query is
`cardano-cli dijkstra query leios-committee`, returning `currentLeiosCommittee` /
`futureLeiosCommittee` as seat lists (`seatVKey` + `seatWeight`); a seat's position is the
`voter_id` its votes carry
 (<https://leios.cardano-scaling.org/docs/testnet/register-stake-pool/>).

## What is measured, and the quorum mapping

One invocation of `examples/leios_certs <N_c>` per scale. Per scale the full committee (N_c
seats, deterministic bench keys) casts one vote each on the target block in round 0; the
certificate schemes are then proven and verified from those votes:

- **full cert** — the unaggregated baseline: the quorum-many votes themselves (`verify_full`).
- **lottery** — ALBA lottery (`choose_params` / `prove` / `verify_alba`).
- **telescope** — ALBA Telescope over full votes (`choose_telescope` / `prove_telescope` /
  `verify_telescope`).
- **telescope, short votes** — the same chain over `ShortVote`s, each seat's period-0 anchor
  registered once (`verify_telescope_short`).
- **descendant support** — the GRANDPA-style rule carried into the certificate: the full
  committee votes on a descendant of the target (round 1; a one-time key signs once per round
  regardless of block, so round 0 is already spent on the target) and
  `verify_telescope_support` accepts it through the verifier's `descends` answer.

Quorum mapping: a certificate proves *more than n_f* valid votes exist (docs/vote-aggregation.md,
"What a certificate proves"), so `n_f = quorum - 1` is the exact-quorum configuration, with
`n_p = N_c` (every seat votes). Quorum = 3/4 of seats is the **head-count proxy** for Leios's
stake-weighted tau = 0.75: exact only under uniform seat weights; real stake is Pareto-shaped
(CIP-164: 890 pools cover 99% of stake), so seat counts and stake shares diverge — see Limits.

Security targets and KES parameters match `bench/results/vote-cert.md` for comparability:
128-bit soundness, honest failure <= 2^-40, attempts/starts cap 2^16; hash KES with 1024
rounds/period x 64 periods (a vote key lasts 65,536 rounds). Re-measured on alien at every
scale: vote 1,408 B, short vote 726 B, period anchor 694 B — identical to the vote-cert.md
values (same deterministic key derivation).

## Results (Measured, alien, this session)

Wall time per scale (whole invocation): 208: 23.785 s; 448: 54.303 s; 500: 57.267 s;
900: 1 m 46.327 s; 1500: 2 m 54.517 s.

### Setup costs

| N_c | quorum | keygen N_c seats | cast N_c votes, round 0 (incl. first bottom-tree build each) | register N_c anchors | cast N_c votes, round 1 (trees already built) |
|---|---|---|---|---|---|
| 208 | 156 | 1.393300457 s | 20.580062727 s | 9.91 ms | 11.03 ms |
| 448 | 336 | 3.151467068 s | 46.775040708 s | 22.95 ms | 23.71 ms |
| 500 | 375 | 3.285267194 s | 51.434165432 s | 24.09 ms | 25.57 ms |
| 900 | 675 | 6.024459615 s | 92.706934652 s | 44.50 ms | 46.54 ms |
| 1500 | 1125 | 10.089739289 s | 151.284886691 s | 72.12 ms | 81.69 ms |

Anchor registry cost per period: 208: 144,352 B; 448: 310,912 B; 500: 347,000 B; 900: 624,600 B; 1500: 1,041,000 B.

### Certificate size, prove and verify at quorum

| N_c | scheme | params | cert size B | prove | verify |
|---|---|---|---|---|---|
| 208 | full cert (156 votes) | — | 219,648 | — | 14.85 ms |
| 208 | lottery | INFEASIBLE at 2^-128 / 2^-40 / cap 2^16 | — | — | — |
| 208 | telescope | u=314, starts=18,516, distinct 161 | 227,320 | 14.24 ms | 15.18 ms |
| 208 | telescope, short votes | distinct 161 | 117,518 | 14.62 ms | 7.89 ms |
| 208 | descendant support | u=314, distinct 166 | 239,672 | 16.27 ms | 16.46 ms |
| 448 | full cert (336 votes) | — | 473,088 | — | 34.46 ms |
| 448 | lottery | u=321, attempt 344 | 451,972 | 21.61 ms | 31.77 ms |
| 448 | telescope | u=317, starts=52,120, distinct 228 | 321,662 | 16.01 ms | 23.49 ms |
| 448 | telescope, short votes | distinct 228 | 166,166 | 16.10 ms | 11.69 ms |
| 448 | descendant support | u=317, distinct 221 | 318,878 | 68.14 ms | 22.74 ms |
| 500 | full cert (375 votes) | — | 528,000 | — | 37.04 ms |
| 500 | lottery | u=350, attempt 1849 | 492,804 | 127.89 ms | 34.09 ms |
| 500 | telescope | u=318, starts=18,583, distinct 236 | 332,928 | 28.73 ms | 22.94 ms |
| 500 | telescope, short votes | distinct 236 | 171,976 | 28.83 ms | 11.63 ms |
| 500 | descendant support | u=318, distinct 238 | 343,360 | 111.76 ms | 24.08 ms |
| 900 | full cert (675 votes) | — | 950,400 | — | 63.94 ms |
| 900 | lottery | u=539, attempt 2000 | 758,916 | 251.99 ms | 56.15 ms |
| 900 | telescope | u=319, starts=28,279, distinct 270 | 380,802 | 102.32 ms | 28.21 ms |
| 900 | telescope, short votes | distinct 270 | 196,662 | 102.97 ms | 14.18 ms |
| 900 | descendant support | u=319, distinct 269 | 388,002 | 26.14 ms | 25.59 ms |
| 1500 | full cert (1125 votes) | — | 1,584,000 | — | 109.08 ms |
| 1500 | lottery | u=732, attempt 1929 | 1,030,660 | 403.29 ms | 71.17 ms |
| 1500 | telescope | u=320, starts=18,617, distinct 288 | 406,148 | 18.99 ms | 28.88 ms |
| 1500 | telescope, short votes | distinct 288 | 209,732 | 18.00 ms | 14.72 ms |
| 1500 | descendant support | u=320, distinct 284 | 409,604 | 3.99 ms | 31.09 ms |

Short-vote savings per certificate and anchor break-even (Measured): 208: 109,802 B saved, break-even 1.3 certificates/period; 448: 155,496 B saved, break-even 2.0 certificates/period; 500: 160,952 B saved, break-even 2.2 certificates/period; 900: 184,140 B saved, break-even 3.4 certificates/period; 1500: 196,416 B saved, break-even 5.3 certificates/period.

### Verbatim run output

#### N_c = 208

```
leios_certs: committee N_c = 208, quorum = 156 (tau = 0.75 head-count proxy), n_p = 208, n_f = 155
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
vote size (hash KES, 1024 rounds/period x 64 periods): 1408 B
short vote (slot half only): 726 B; period anchor, once per seat per period: 694 B

keygen 208 seats: 1.393300457s
cast 208 votes on target (incl. first bottom-tree build each): 20.580062727s
full cert (156 votes): size=219648 B verify=14.854776ms
lottery: INFEASIBLE at soundness 2^-128, failure 2^-40, cap 65536
telescope: u=314 starts=18516 distinct votes=161 size=227320 B prove=14.235469ms (start 146) verify=15.180554ms
register 208 anchors: 9.908034ms (694 B each, 144352 B for the committee per period)
telescope, short votes: distinct votes=161 size=117518 B prove=14.622844ms verify=7.894008ms
saved per certificate: 109802 B; anchors pay for themselves after 1.3 certificates per period seen by the same verifier
cast 208 votes on descendant, round 1 (incl. first bottom-tree build each): 11.034746ms
descendant support: u=314 distinct votes=166 size=239672 B prove=16.26854ms verify=16.458721ms

done: N_c = 208, quorum = 156 — every number above measured on this machine, single-threaded
```

#### N_c = 448

```
leios_certs: committee N_c = 448, quorum = 336 (tau = 0.75 head-count proxy), n_p = 448, n_f = 335
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
vote size (hash KES, 1024 rounds/period x 64 periods): 1408 B
short vote (slot half only): 726 B; period anchor, once per seat per period: 694 B

keygen 448 seats: 3.151467068s
cast 448 votes on target (incl. first bottom-tree build each): 46.775040708s
full cert (336 votes): size=473088 B verify=34.459511ms
lottery: u=321 size=451972 B prove=21.605061ms (attempt 344) verify=31.767039ms
telescope: u=317 starts=52120 distinct votes=228 size=321662 B prove=16.009709ms (start 290) verify=23.492983ms
register 448 anchors: 22.953259ms (694 B each, 310912 B for the committee per period)
telescope, short votes: distinct votes=228 size=166166 B prove=16.102752ms verify=11.687521ms
saved per certificate: 155496 B; anchors pay for themselves after 2.0 certificates per period seen by the same verifier
cast 448 votes on descendant, round 1 (incl. first bottom-tree build each): 23.713381ms
descendant support: u=317 distinct votes=221 size=318878 B prove=68.143052ms verify=22.737928ms

done: N_c = 448, quorum = 336 — every number above measured on this machine, single-threaded
```

#### N_c = 500

```
leios_certs: committee N_c = 500, quorum = 375 (tau = 0.75 head-count proxy), n_p = 500, n_f = 374
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
vote size (hash KES, 1024 rounds/period x 64 periods): 1408 B
short vote (slot half only): 726 B; period anchor, once per seat per period: 694 B

keygen 500 seats: 3.285267194s
cast 500 votes on target (incl. first bottom-tree build each): 51.434165432s
full cert (375 votes): size=528000 B verify=37.040846ms
lottery: u=350 size=492804 B prove=127.887281ms (attempt 1849) verify=34.094607ms
telescope: u=318 starts=18583 distinct votes=236 size=332928 B prove=28.727285ms (start 957) verify=22.942119ms
register 500 anchors: 24.089325ms (694 B each, 347000 B for the committee per period)
telescope, short votes: distinct votes=236 size=171976 B prove=28.831005ms verify=11.62634ms
saved per certificate: 160952 B; anchors pay for themselves after 2.2 certificates per period seen by the same verifier
cast 500 votes on descendant, round 1 (incl. first bottom-tree build each): 25.570203ms
descendant support: u=318 distinct votes=238 size=343360 B prove=111.762105ms verify=24.081345ms

done: N_c = 500, quorum = 375 — every number above measured on this machine, single-threaded
```

#### N_c = 900

```
leios_certs: committee N_c = 900, quorum = 675 (tau = 0.75 head-count proxy), n_p = 900, n_f = 674
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
vote size (hash KES, 1024 rounds/period x 64 periods): 1408 B
short vote (slot half only): 726 B; period anchor, once per seat per period: 694 B

keygen 900 seats: 6.024459615s
cast 900 votes on target (incl. first bottom-tree build each): 92.706934652s
full cert (675 votes): size=950400 B verify=63.938732ms
lottery: u=539 size=758916 B prove=251.985614ms (attempt 2000) verify=56.152761ms
telescope: u=319 starts=28279 distinct votes=270 size=380802 B prove=102.32016ms (start 3022) verify=28.212201ms
register 900 anchors: 44.496145ms (694 B each, 624600 B for the committee per period)
telescope, short votes: distinct votes=270 size=196662 B prove=102.966998ms verify=14.177699ms
saved per certificate: 184140 B; anchors pay for themselves after 3.4 certificates per period seen by the same verifier
cast 900 votes on descendant, round 1 (incl. first bottom-tree build each): 46.539888ms
descendant support: u=319 distinct votes=269 size=388002 B prove=26.140571ms verify=25.590268ms

done: N_c = 900, quorum = 675 — every number above measured on this machine, single-threaded
```

#### N_c = 1500

```
leios_certs: committee N_c = 1500, quorum = 1125 (tau = 0.75 head-count proxy), n_p = 1500, n_f = 1124
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
vote size (hash KES, 1024 rounds/period x 64 periods): 1408 B
short vote (slot half only): 726 B; period anchor, once per seat per period: 694 B

keygen 1500 seats: 10.089739289s
cast 1500 votes on target (incl. first bottom-tree build each): 151.284886691s
full cert (1125 votes): size=1584000 B verify=109.075185ms
lottery: u=732 size=1030660 B prove=403.294588ms (attempt 1929) verify=71.167061ms
telescope: u=320 starts=18617 distinct votes=288 size=406148 B prove=18.988303ms (start 276) verify=28.879958ms
register 1500 anchors: 72.11568ms (694 B each, 1041000 B for the committee per period)
telescope, short votes: distinct votes=288 size=209732 B prove=18.00057ms verify=14.715187ms
saved per certificate: 196416 B; anchors pay for themselves after 5.3 certificates per period seen by the same verifier
cast 1500 votes on descendant, round 1 (incl. first bottom-tree build each): 81.691696ms
descendant support: u=320 distinct votes=284 size=409604 B prove=3.98652ms verify=31.093896ms

done: N_c = 1500, quorum = 1125 — every number above measured on this machine, single-threaded
```

## The BLS comparison point (Cited — not measured; the crate carries no BLS code)

CIP-164 specifies the Leios certificate as a bitfield over the known committee plus one
aggregated BLS signature, using BLS12-381 MinSig: verification key = compressed G2 = 96 bytes,
signature = compressed G1 = 48 bytes, proof-of-possession = 48 bytes, DST
`BLS_SIG_BLS12381G1_XMD:SHA-256_SSWU_RO_POP_`. A vote is `announcing_rb_hash` (32 B) +
`voter_id` (2 B) + `vote_signature` (48 B) = 82 B plus CBOR overhead. The certificate size is
dominated by the bitfield, ceil(N_c/8) bytes, plus the fixed 48-byte signature (CIP-164,
Certificate structure / Appendix B). At the measured scales that gives:

| N_c | Leios BLS cert (bitfield + agg. sig) B | Tesseract smallest hash cert (telescope, short) B | ratio |
|---|---|---|---|
| 208 | 74 | 117,518 | 1,588x |
| 448 | 104 | 166,166 | 1,598x |
| 500 | 111 | 171,976 | 1,549x |
| 900 | 161 | 196,662 | 1,222x |
| 1500 | 236 | 209,732 | 889x |

Against the full-vote Telescope at 900 seats (380,802 B) the ratio is 2,365x; the lottery (758,916 B) is 4,714x; the unaggregated full cert (950,400 B) is 5,903x.

Per-vote: the hash-KES vote is 1,408 B (Measured) against the CIP-164 vote's 82 B payload
(Cited) — 17x. BLS prove/verify times on alien were NOT run: this crate carries no BLS code,
and upstream benchmark figures were not re-verified here — Gap.

## Where the hash-based certificate does NOT fit (stated plainly)

- **Bandwidth/size: it does not fit, at any measured scale.** Technical report 1's binding
  requirement is that the certificate fit in a ranking block, "whose size is currently limited
  to 90,112 bytes" (Cited). The smallest hash-based certificate measured here — Telescope over
  short votes — is 117,518 B at 208 seats, 1.3x that budget; at the CIP-164 scale of 900 seats
  it is 196,662 B, 2.2x; full-vote Telescope is 380,802 B (4.2x), the lottery 758,916 B (8.4x)
  and the unaggregated baseline 950,400 B (10.5x) — before the ranking block carries any of its
  own transactions. The BLS bitfield+aggregate certificate (161 B at 900 seats, Cited) fits the
  same budget with ~560x to spare. Conjectured (arithmetic on the measured 726 B short-vote
  size, not measured): fitting a short-vote Telescope cert under 90,112 B needs the chain's
  distinct votes below ~123, i.e. a committee well under the 208 seats measured here.
- **Latency: it fits, comfortably.** At 900 seats, single-threaded verify is 28.2 ms (Telescope
  full votes), 14.2 ms (short votes), 63.9 ms (unaggregated baseline), and prove is 102.3 ms /
  103.0 ms / 252.0 ms respectively — against CIP-164's example timing budget of L_vote = 4 s
  and a 14-slot (14 s) certificate inclusion delay (Cited). Even at 1500 seats verify stays
  under 110 ms. On this hardware the binding constraint at Leios scales is certificate size on
  the wire, not verification latency.
- **Per-period anchor cost.** Short votes need each seat's period anchor registered once per
  period: 624,600 B for the 900-seat committee (Measured), paying for itself after 3.4
  certificates per period seen by the same verifier (Measured). In a low-EB-count period the
  full-vote forms cost less overall.
- **The PQ point stands.** The BLS certificate this replaces is elliptic-curve (pairing)
  cryptography — Shor breaks it outright (board #514). The honest tradeoff this file measures:
  a PQ certificate at Leios scales exists today, proves at Leios latency budgets, and costs
  3-4 orders of magnitude more wire bytes than the BLS certificate it would replace.

## Limits and Gaps

- **Head-count proxy vs stake-weighted quorum (Gap).** Leios certification is
  sum(stake(votes)) >= tau x total-active-stake; this bench proves > n_f valid *seats*. Under
  uniform weights the proxy is exact; real stake is Pareto-shaped, so a seat-count quorum and a
  stake quorum diverge. The certificate-mechanics mapping (n_f = h + a - 1 to assure h honest
  votes against a adversarial seats) is documented in docs/vote-aggregation.md (issue #145);
  this file does not re-derive it and measures no stake-weighted variant.
- **Completeness scope (Gap).** The modeled <= 2^-40 honest failure assumes the prover holds
  the n_p votes cast here (full participation). The interaction with adversarial seat
  composition (sigma_a = 50% in the threat model) is #145's open question, not measured here.
- **No GPU/batch verification (Gap).** No GPU- or batch-assisted vote-verification code path
  exists in the crate; all numbers are single-threaded CPU. The resident model was untouched.
- **Lottery feasibility (Measured).** At 208/155 the lottery chooser returns None inside the
  2^16 cap; Telescope stays feasible. At 448 and above the lottery's r_max sits exactly at the
  cap (65,536) while observed successful attempts were 344-2,000 — the cap bounds the worst
  case, not the observed one.
- **One measurement per cell.** Single-shot timings on a shared host; no repeat-variance, no
  confidence intervals.
- **Descendant support scope (Gap).** Measured with one fixed descendant voted by the full
  committee; the vote-splitting-across-descendants case (unit-tested in src/vote.rs) is not
  costed at Leios scales.
- **BLS side is Cited only.** No BLS implementation in this crate; no upstream benchmark
  numbers were re-run or verified here.
- **KES round semantics vs Leios slots (Gap).** The 1024-rounds/period x 64-period key
  lifetime is inherited from `vote-cert.md`; mapping Leios's round/slot timing onto KES rounds
  is not part of this measurement.

## Reproduce

```
git checkout 5e64359   # hermes/leios-cert-scales-515
cargo build --release --example leios_certs
./target/release/examples/leios_certs 208   # and 448, 500, 900, 1500
```

On alien (`/root/tesseract-57`, WSL2 `octanode`), one invocation per scale, output teed to a
file; the alien clone was restored to `hermes/wots-verify-57@6581` and its run files deleted
afterwards.
