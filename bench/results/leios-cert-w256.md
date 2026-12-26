# Leios certificate sizes with w=256 WOTS+ votes — recomputed (issue #598, Track B1)

Desk computation from measured data already on main; no new bench was run.
Reproduce with `python3 scripts/cert_w256.py` — the script asserts that its
accounting reproduces every measured w=16 certificate size below exactly
before applying the w=256 vote size. Research/test only: no fees, no real
funds, no mainnet. Nothing here changes a production parameter: production
`W` in `src/hashkes.rs` stays 16, and the w=256 bench
(`bench/results/wots-w256.md`) is a bench-only prototype.

## Inputs (all Measured, on main)

- Short vote **726 B**, full vote **1,408 B**, period anchor **694 B**;
  Telescope distinct-vote counts, certificate sizes and verify times per
  scale: `bench/results/leios-cert-scales.md` (issue #515, PR #522,
  measured on alien).
- WOTS+ bare signature **560 B** at w=16 (LEN 35) vs **288 B** at w=256
  (LEN 18), n = 16 B in both; verify hash counts 264 vs 2,365 per
  signature; sign hash counts 260 vs 2,224: `bench/results/wots-w256.md`
  (issue #59, measured on an AMD EPYC VM).
- Modelled Leios payload capacity **85,791 B**: `docs/leios-envelope.md`.

## Decomposition (Derived from the encoding in src/hashkes.rs / src/vote.rs)

A short vote is 4 B of seat id plus a `SlotSig`: the WOTS+ part
(1 B count + LEN × 16 B) and the bottom Merkle path (1 B count +
10 × 16 B = 161 B), which does not depend on w. At w=16 the WOTS+ part
is 561 B and 4 + 561 + 161 = 726 B, matching the measured short vote.
At w=256 the WOTS+ part is 289 B, so:

| encoding | w=16 (Measured) | w=256 (Derived) | saving |
|---|---|---|---|
| short vote | 726 B | **454 B** | 272 B |
| full vote (two WOTS+ parts) | 1,408 B | **864 B** | 544 B |
| period anchor (top WOTS+ part) | 694 B | **422 B** | 272 B |

A Telescope certificate is distinct votes × vote size + framing
overhead. The overhead (632–644 B across the measured scales) is
identical for the full-vote and short-vote certificates at the same
scale in the measured data, so it contains no WOTS+ bytes and is
carried over unchanged.

**Assumption (Estimate):** the Telescope distinct-vote counts and the
framing overhead are unchanged at w=256. The counts come from the ALBA
Telescope parameters and security targets, not from the signature
size, but no w=256 certificate was constructed or measured — the sizes
below are Derived from the measured inputs under this assumption, not
Measured.

## Fit table — Telescope over short votes, w=256 (Derived)

| seats | distinct | cert at w=16 (Measured) | cert at w=256 | headroom vs 85,791 B envelope | verdict |
|---|---|---|---|---|---|
| 208 | 161 | 117,518 B | **73,726 B** | +12,065 B (14.1% spare) | fits |
| 500 | 236 | 171,976 B | **107,784 B** | −21,993 B (1.26× over) | does not fit |
| 900 | 270 | 196,662 B | **123,222 B** | −37,431 B (1.44× over) | does not fit |
| 1,500 | 288 | 209,732 B | **131,396 B** | −45,605 B (1.53× over) | does not fit |

The other forms at w=256 fit nowhere: full-vote Telescope is
139,736 / 204,544 / 233,922 / 249,476 B at 208 / 500 / 900 / 1,500
seats, and the unaggregated full certificate (quorum × 864 B) is
134,784 / 324,000 / 583,200 / 972,000 B.

**The honest headline:** w=256 alone closes the gap only at the
smallest measured scale (208 seats, a simulation-observed mini-mainnet
committee in CIP-164). At the CIP-164 recommended 900 seats the
certificate is still 1.44× the modelled envelope. Shrinking votes is
necessary but not sufficient; the remaining gap is what Track B2
(sampled committees — at 454 B/vote the envelope holds at most
(85,791 − 642) / 454 ≈ 187 distinct short votes) and B3
(prove-instead-of-carry) have to close.

## Verify-cost side (Measured counts, Derived scaling, one Estimate)

- Per-signature verify hash count rises 264 → 2,365, a **9.0× ratio**
  (Measured counts, `wots-w256.md`); measured verify *time* ratios on
  the bench VM were 7.2×–9.1×. Sign hash count rises 260 → 2,224
  (8.6×, Measured counts) — every voter pays this once per vote.
- A short vote's verification also hashes its 10-node bottom path,
  unchanged by w, so per-vote verify work rises 274 → 2,375 hashes, a
  Derived ratio of **8.67×**.
- Scaling the measured 900-seat short-certificate verify (14.18 ms,
  alien, single-threaded) by that ratio gives **≈123 ms (Estimate** —
  hash-count scaling, not a measurement). Against CIP-164's example
  L_vote = 4 s budget (Cited in `leios-cert-scales.md`) that is still
  ~32× of headroom: at w=256, as at w=16, **size — not latency — is
  the binding constraint**.
- Anchor verification also carries one top WOTS+ verification per seat
  per period at the same 9.0× hash-count ratio (Derived); it is paid
  once per period, not per certificate.

## Anchor economics at w=256 (Derived)

Anchors shrink too (694 → 422 B), and the per-certificate saving of
short votes over the full-vote Telescope shrinks in near-proportion,
so break-even is essentially unchanged:

| seats | anchors per period | saving per cert vs full-vote Telescope | break-even (certs/period) | at w=16 (Measured) |
|---|---|---|---|---|
| 208 | 87,776 B | 66,010 B | 1.33 | 1.3 |
| 500 | 211,000 B | 96,760 B | 2.18 | 2.2 |
| 900 | 379,800 B | 110,700 B | 3.43 | 3.4 |
| 1,500 | 633,000 B | 118,080 B | 5.36 | 5.3 |

(Break-even is anchors per period ÷ saving per certificate, against
the full-vote Telescope at the same w — the comparison basis of the
measured w=16 column in `leios-cert-scales.md`.)

## Limits

- No w=256 certificate was built or timed; distinct-vote counts,
  overhead and the verify-time scaling are stated above with their
  labels. A confirming bench would need production `W` changed or a
  w-parameterised certificate example — that is a code change beyond
  this desk recompute and is not assumed.
- The head-count quorum proxy and every other limit in
  `leios-cert-scales.md` (stake weighting, completeness scope, KES
  round semantics) applies unchanged.
- w=256 chain lengths raise the per-signature hash work ~9× for
  signers and verifiers alike; whether that trade is worth 272 B per
  vote at scales where the certificate still does not fit is a
  protocol decision, not made here.
