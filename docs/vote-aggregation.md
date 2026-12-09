# Post-quantum vote certificates

Status: design note, 2026-12-08. This note picks the route Tesseract takes for
the open problem in `docs/signature-choice.md`: unaggregated post-quantum vote
certificates are far too large. Figures marked *estimate* are worked out here
from published numbers. They are not measurements.

## The problem

Peras (Cardano's fast-settlement layer) and GRANDPA (Midnight's finality
gadget) both finalise blocks with committee votes. A certificate is the set of
votes that proves a quorum signed. Today that is cheap because BLS signatures
aggregate into one 96-byte value. The preliminary Peras design puts
certificates at 7 to 10 kB, with a 500 to 1,000 seat committee and a 75%
quorum ([Peras design][peras]). No standardised post-quantum signature
aggregates like BLS. Every candidate route has a cost.

Baseline (*estimate*): a Tesseract vote signed with the hash-based KES is a
1,516-byte KES signature plus about 100 bytes of vote data, so roughly 1.6 kB.
A 500-seat committee at 75% quorum needs 375 votes, which comes to **about
600 kB per certificate**. The ML-DSA figure in `signature-choice.md` (887 KiB
for 500 voters) is the same problem with a larger signature.

## Candidate routes

| Route | Certificate size | New assumptions | Maturity |
|---|---|---|---|
| A. All votes (baseline) | ~600 kB (*est.*) | none | ready |
| B. ALBA certificate over hash-KES votes | ~110–230 kB (*est.*) | random oracle only | paper + reference code |
| C. Hash signatures + STARK aggregation | 128–377 KiB measured | hash-based proof system, SNARK-friendly hash | Ethereum devnets |
| D. Lattice synchronized multisignature (Chipmunk, Squirrel) | ~20 kB at 1,024 signers | SIS / lattice | research code |
| E. Lattice synchronous signatures (Boneh–Chen–Datta 2026) | independent of lifetime | lattice **+ trusted setup** | paper |

**B. ALBA (Approximate Lower Bound Arguments).** ALBA lets an aggregator prove
"at least n_p valid votes exist" by revealing only a small, hash-selected
subset of them, under the random-oracle model alone ([ePrint 2023/1655][alba]).
The weighted Telescope construction at 128-bit security reveals 139 votes for
a 66/33 honest-to-adversary ratio, or 70 votes for 80/20 (paper, Figure 1).
That works out to 139 × 1.6 kB ≈ 225 kB, or 70 × 1.6 kB ≈ 112 kB. The votes
are ordinary Tesseract hash-KES signatures, so nothing new has to be trusted.
ALBA comes from the same research group as Peras and Mithril, and the ALBA
paper notes that its analysis applies to Mithril.

**C. STARK aggregation.** This is the route Ethereum is taking. Validators sign
with an XMSS variant ([ePrint 2025/055][dkkw]), and an aggregator proves in a
hash-based proof system that all signatures verified. Reported devnet numbers
are 128–377 KiB proofs, about 7 s to aggregate 10,000 signatures on an Apple
M4 Max, and ~2.5 kB per signature ([survey][lean]). These figures are
self-reported from a development branch. The catch for Tesseract is the hash.
Proving Blake2b inside a STARK is expensive, so signatures would need a
proof-friendly hash, and the survey records that Ethereum moved away from
Poseidon in August 2026. For a 500-seat committee the proof is no smaller than
route B, and the aggregator does far more work.

**D. Lattice synchronized multisignatures.** Chipmunk ([ePrint 2023/1820][chip])
and Squirrel aggregate signatures that share a time step, which is exactly
Tesseract's slot-indexed KES model. A survey of post-quantum signatures for
blockchains lists about 20 kB at 1,024 signers for Chipmunk and about 36 kB for
Squirrel ([Lie & Marsh 2026][sei]). The Chipmunk paper itself reports 136 kB
for 8,192 signers at **112-bit** security. That is 5 to 30 times smaller than B,
but it relies on young, unaudited research code and parameters below the
128-bit bar. Note also that the two sources' figures don't scale consistently
with each other, so they need checking against the paper before anyone relies
on them.

**E. Boneh–Chen–Datta** ([ePrint 2026/2121][bcd]) removes Chipmunk's Merkle path
and supports threshold signing, but it needs a one-time trusted setup. A
setup ceremony is a single point of failure that Cardano's design has avoided
so far. **Rejected for Tesseract** unless the setup can be removed.

## Decision

1. **Ship route B.** Votes are hash-KES signatures over
   `domain || scheme_id || round || block point`, and certificates are weighted
   ALBA proofs. This needs only hash functions, and it reuses the KES that
   Tesseract already has and the scheme tag going into the hybrid header. It
   cuts the certificate 3 to 5 times against the baseline at no new security
   cost. Choose the committee size and quorum margin together with the ALBA
   ratio: a larger honest margin shrinks the proof sharply (70 against 139
   votes).
2. **Research track D.** Lattice synchronized multisignatures are the only route
   that could bring certificates near the size of today's classical ones. Revisit
   once there is an audited implementation at 128-bit or higher. Because these
   schemes are slot-indexed like the KES, they would slot in as a new
   `scheme_id`, not as a redesign.
3. **Keep C as an optional compression layer, not the base.** A STARK over the
   route B certificate could later compress it for light clients and bridges.
   That is the honest role for GPUs here: they make *proving* faster, while
   security still comes from the hash function.
4. **Do not adopt E** while it needs a trusted setup.

## Measured: lottery certificate prototype (2026-12-09)

`src/vote.rs` implements the vote type (hash-KES signature over
`domain || scheme id || round || block`, one KES slot per round, so the
one-time-key guard refuses a second vote in a round) and the *simple lottery
with retries* member of the ALBA family. It is **not** the Telescope
construction, so these are upper bounds on route B. Raw output:
`bench/results/vote-cert.md` (`cargo run --release --example certs`, one
shared Xeon core). Parameters come from exact binomial tails at 128-bit
soundness and 2^-40 honest failure; the tests re-check both bounds on the
integer threshold. Votes are 1,408 B (1,024 rounds per KES period).

| Honest votes `n_p` | Valid votes below which no cert exists `n_f` | Votes revealed | Cert | Full quorum |
|---|---|---|---|---|
| 450 | 350 | 342 | 482 kB | 634 kB |
| 450 | 300 | 267 | 376 kB | 634 kB |
| 450 | 250 | 199 | 280 kB | 634 kB |
| 375 | 125 | 95 | 134 kB | 528 kB |

Real 500-seat run (`n_p`=450, `n_f`=300): cert 375,940 B, verify 29 ms, prove
~1 s (1,207 lottery attempts); the 375-vote full cert is 528,000 B, 40 ms.

**What this corrects.** The estimate above (3 to 5 times smaller) holds only for
a wide gap between `n_p` and `n_f`. A certificate proves that *more than `n_f`*
valid votes existed, not that `n_p` did. To assure `h` honest votes against `a`
adversarial seats you must set `n_f = h + a - 1`, which narrows the gap and
sends the lottery toward revealing nearly everything: 1.3 to 1.7 times smaller
at realistic settings, 3.9 times only when assuring just 25% of the committee.
The wide-gap cases use `n_f` so low that the assurance is weak.
Also open: the lottery hashes each vote, so a prover with a large honest set
does ~2^10 attempts of work; Telescope and ALBA's other constructions trade
that work for fewer revealed votes. Implementing Telescope is the next step
for route B. Until it shows a better measured size, route D (lattice
synchronized multisignatures) stays the only route that could reach tens of kB.
Label: Measured (sizes, times); Gap (no formal soundness proof here).

## Next steps

- Prototype the vote type and an ALBA Telescope certificate in Rust, and measure
  real sizes and verification time on a phone-class core.
- Set the committee size, quorum margin and ALBA parameters together, and check
  them against the threat model's adversary-stake assumption.
- Re-read the Chipmunk paper's parameter tables to settle the size discrepancy
  noted above.

Credit: the scheme-tag binding follows UMBRA's crypto-agility rule
(Kshot3000/UMBRA, `docs/ARCHITECTURE_CRITIQUE.md` §6).

[peras]: https://tweag.github.io/cardano-peras/peras-design.pdf
[alba]: https://eprint.iacr.org/2023/1655
[dkkw]: https://eprint.iacr.org/2025/055
[lean]: https://hackmd.io/@goatresearch/H1G2tOCwGx
[chip]: https://eprint.iacr.org/2023/1820
[sei]: https://arxiv.org/pdf/2609.24689
[bcd]: https://eprint.iacr.org/2026/2121
