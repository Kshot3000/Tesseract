# Prove instead of carry — survey for the Leios PQ certificate (issue #598, Track B3)

Survey note for [#598](https://github.com/Kshot3000/Tesseract/issues/598).
The Telescope short-vote PQ certificate is **196,662 B** at 900 seats /
quorum 675 (Measured, `bench/results/leios-cert-scales.md`, PR #522)
against a modelled Leios payload envelope of **85,791 B**
(`docs/leios-envelope.md`). Track B1 (w=256 votes, PR #600) shrinks the
carried certificate to 123,222 B at 900 seats — still over. Track B2
(sampled committees, PR #601) fits the bytes but not the composition
security near the BFT bound. This note costs the third route: verify
every quorum signature off-chain and carry a proof, a folded
accumulator, or only a commitment instead.

Every figure below is Measured in this repo, Cited to a published
source, or Derived from those by arithmetic shown here
(`scripts/cert_proving.py` reproduces it). No proof for this workload
has been produced by this project — where that leaves a route
uncostable, the verdict says unknown and why.

## The workload a prover would have to prove (Derived)

Batch-verifying a Leios quorum means re-running WOTS+ verification for
every vote in the certificate:

| votes | w=16 verify hashes (264/vote) | w=256 verify hashes (2,365/vote) |
|---:|---:|---:|
| 675 (quorum, 900 seats) | 178,200 | 1,596,375 |
| 1,125 (quorum, 1,500 seats) | 297,000 | 2,660,625 |
| 1,500 (every seat, upper bracket) | 396,000 | 3,547,500 |

Hash counts per vote are Measured (`bench/results/wots-w256.md`,
identical in all four runs); vote counts follow tau = 0.75
(`bench/results/leios-cert-scales.md`). So the statement is
**~0.18M–3.55M hash evaluations**, depending on the Winternitz
parameter — plus, per vote, the Telescope anchor/path checks the
verifier also performs. Any proof system priced below must be priced
at *this* trace scale, not at a toy circuit.

## Route 1 — STARK-class batch proof, carried on-chain

**Verdict: does not fit.**

Published STARK proof sizes at comparable hash-signature workloads:

- **Cited** — RISC Zero's recursive pipeline outputs a *succinct
  receipt* that is itself a STARK proof of **~200 kB**
  (<https://dev.risc0.com/api/1.0/recursion>) — 2.33× the envelope
  before any certificate framing.
- **Cited** — The closest published analogue to this exact workload,
  a RISC Zero prototype batch-verifying SLH-DSA-SHA2-128s signatures
  (hash-based signatures, SHA-256 accelerator), produced proofs of
  **218 KiB at N=1 growing to 454 KiB at N=512**
  (<https://remix7531.com/post/slh-dsa-stark-bench/>) — 2.60×–5.42×
  the envelope. Proof size grows only slowly with N, which is the
  genuine STARK virtue here; it grows from a base that is already
  2.6× too large at a *single* signature. Proving time in that bench
  was 20 min (N=512, NVIDIA B200) to 26.5 min (RTX 5090) — see the
  timing Gap below.
- **Cited** — A Winterfell STARK in a peer-reviewed benchmark
  produced **63,706 B** for 8,191 state updates
  (<https://bioengineer.org/benchmarking-succinct-non-interactive-proofs-for-verifiable-blockchain-state/>),
  which fits the envelope numerically. It does **not** transfer: the
  statement there is a state-transition relation, not millions of
  hash evaluations inside signature verifications, and proof size in
  FRI-based systems is set by trace width/height and the security
  parameters, not by the update count. Quoting it for this workload
  would be exactly the substitution `docs/leios-envelope.md` forbids.
  It is recorded so the number cannot be cherry-picked later.

The usual escape hatch — wrap the STARK in a Groth16 SNARK to get a
~200 B proof — is closed by this project's own core rule: Groth16 is
pairing/elliptic-curve cryptography, and the PQ path admits no
elliptic-curve assumptions (SPEC primitive rules; a quantum adversary
forges the wrapper, which silently reintroduces exactly the break
the certificate exists to remove).

**Timing Gap** — Leios's minimum inclusion delay is not a guaranteed
post-quorum proving budget (`docs/leios-envelope.md`), and no
published bench proves 675–1,500 WOTS+ verifications end-to-end, so
whether *any* STARK prover could produce the proof inside Leios's
vote-to-certificate window is **Gap**, independent of the size
verdict. The SLH-DSA bench's tens-of-minutes proving times at
N ≤ 512 are Cited evidence that the window is a real risk, not a
formality.

## Route 2 — Hash-based folding / recursive aggregation

**Verdict: unknown — research-stage for the post-quantum variants;
the production folding schemes are not post-quantum.**

- **Cited** — The deployed folding family (Nova, HyperNova and
  relatives) folds instances under elliptic-curve Pedersen-style
  commitments. The Neo paper states the split plainly: group-based
  schemes "lack post-quantum security"
  (<https://eprint.iacr.org/2025/294>). Under this project's core
  rule they are excluded from the PQ path for the same reason as
  the Groth16 wrapper in Route 1, regardless of their (genuinely
  small) compressed proof sizes.
- **Cited** — Post-quantum folding exists on paper only, and only
  just: LatticeFold / LatticeFold+ (lattice/Ajtai commitments,
  plausibly post-quantum) and Neo / SuperNeo (Microsoft Research,
  2025–2026; "the first folding scheme" combining plausible PQ
  security with pay-per-bit commitments over small fields,
  <https://www.microsoft.com/en-us/research/wp-content/uploads/2026/10/Neo-and-SuperNeo.pdf>);
  the same survey names a hash-based scheme (Arc) whose verifier
  circuits are large. None of these has a production implementation,
  a published end-to-end proof size, or a prover benchmark for
  signature batch verification at the 0.18M–3.55M-hash scale above.
- Folding also does not end the size question by itself: a folded
  accumulator must eventually be *decided* by a succinct proof, and
  the PQ deciders available today are STARK-class — Route 1's size
  class. A folding front-end could still win on prover time and
  memory (incremental proving as votes arrive), which is the honest
  reason to keep watching this route; it is not a fit claim.

What would change this verdict: a public implementation of a PQ
folding scheme (or hash-based recursive STARK aggregation) with a
measured proof size and prover time at ≥675 real WOTS+
verifications. Until then the route is **unknown**, not promising
and not dead.

## Route 3 — Mithril-style distribution: off-chain certificate, on-chain commitment

**Verdict: fits the on-chain bytes — by changing the model, not by
shrinking the certificate.**

The pattern: aggregators collect the votes, serve the full
certificate off-chain, and the chain carries only a hash commitment
to it. On-chain cost is one digest — 32 B against the 85,791 B
envelope (Derived margin: 85,759 B). This is the only route costed
here that fits, and it fits trivially, because the bytes left the
chain rather than shrinking.

What the pattern costs instead (the part a fit table hides):

- **Availability leaves consensus.** In CIP-164's design the
  certificate travels with the ranking block, so chain data
  availability covers it. An off-chain certificate is available only
  if some aggregator serves it; a commitment on-chain proves a
  certificate *existed*, not that anyone can still fetch it. Late
  joiners and light clients inherit an aggregator-availability
  assumption that the carried design does not have. Label:
  Conjectured (model analysis, not measured).
- **The primitive does not transfer, only the pattern.** Mithril's
  own STM aggregation is BLS12-381 based — elliptic-curve, broken by
  Shor, inadmissible in the PQ path. And even on its own terms the
  *carried* form is not small: Mithril's production concatenation
  proof system generates aggregate signatures "up to ~150KB"
  (<https://mithril.network/doc/mithril/advanced/mithril-protocol/aggregation/concatenation/>),
  and its published STM benchmarks at 3,000 parties are 99,384 B
  (Blake2b-256) to 118,760 B (Blake2b-512)
  (<https://docs.rs/mithril-stm/0.3.31/mithril_stm/>) — both over
  this envelope. Mithril works in production precisely because its
  certificates are *not* carried in Cardano blocks; that is the
  design decision Leios would have to adopt, not a trick Leios can
  borrow for free.
- **It is a protocol change, not a parameter change.** Track A's CIP
  draft (issue #597) raises `maxBlockHeaderSize` inside the
  MBHS-01 guardrail. Moving the Leios certificate off-chain rewrites
  CIP-164's inclusion rules (certificate announced/carried by the
  ranking block) — a different CIP, with the availability model
  above argued in the open. Mithril's own SNARK/ALBA experiments
  (Cited: ~4 kB certificates, 7 ms verification, 1.5 min generation
  in the September 2025 Cardano Scaling report,
  <https://cardano-scaling.org/monthly/>) show the ecosystem is
  exploring proof-compressed certificates for the *off-chain*
  setting; those figures are for BLS STM statements and do not
  cost a PQ WOTS+ certificate.

## Summary

| Route | On-chain bytes | Verdict |
|---|---:|---|
| STARK batch proof (Route 1) | ~200–454 KiB published at this workload class | **doesn't fit** (2.3×–5.4× envelope); prover timing Gap |
| PQ folding / recursion (Route 2) | no published figure at this workload | **unknown** — paper-stage (2025–26); EC folding excluded (not PQ) |
| Off-chain cert + on-chain hash (Route 3) | 32 B | **fits**, as a protocol/model change: availability + aggregator trust replace the size problem |

Standing conclusion of Track B, unchanged by this survey: with
current constructions, size — not latency — is the constraint, and
every route that beats the envelope does so by moving the
certificate's bytes or its trust somewhere else, not by compressing
signature entropy. The two live candidates remain B1's w=256 carried
certificate at the smaller committee scales (208 seats fits) and
Route 3's distribution pattern if Leios's designers accept the
availability trade. All four iVRF Gaps (SPEC §6 / issue #593) remain
Gap and are untouched by anything here.

— @kshot9000 (https://x.com/kshot9000) · Cardano/Midnight: addr1q8hnl6vl5a6k3rw3n5g3jtte696zcl76kfatzv7gpswa9r0dj7fma6klq55y4ffm7tf0em09udnyhuk4ah92pl5x9jpqjae44v
