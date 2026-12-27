# QUASI quorum attestation sizing at Leios committee scales (issue #561)

Desk evaluation only. No code, no bench, no implementation. Sources read in
full from the PDF, not from abstracts: ePrint 2026/2810, Ioffe and Malkhi,
"QUASI: Post-Quantum Quorum Attestation of Pre-Validated Statements"
(arXiv:2611.10403v3, 24 Nov 2026), and ePrint 2026/3199, Ioffe, Malkhi,
Marsh and Ranchal-Pedrosa, "Aggregate Hash-Based Signatures via Deterministic
QUASI" (arXiv:2612.06526). Provenance note: direct download from
eprint.iacr.org was blocked by a Cloudflare challenge on 2026-12-20, so the
arXiv PDFs of the same papers were read and their abstracts cross-checked
against the ePrint landing pages. Statements about the papers below are
labelled Cited. Arithmetic derived from those statements is labelled
Derived. Anything that needs a value the papers do not pin is labelled
Conjectured or Gap. This file does not change the settled ALBA Telescope
decision in `docs/vote-aggregation.md`; the 2026-12-09 QUASI spike there
was abstracts-only and computed no sizes.

## The model the papers actually define

- Party set of `n = 3f + 1` parties, at most `f` corrupt, quorums of
  `2f + 1` parties. Parties are counted, not stake-weighted: the papers
  state no weighting anywhere. Cited (2026/3199, Sections 1-2).
- The guarantee is weak-f-unforgeability, not threshold-signature security:
  the signing oracle may only be queried on the one pre-validated statement
  `M`, and honest parties contribute only on `M`. The authors state
  plainly that QUASI is not a signature aggregation scheme and does not
  provide threshold-signature guarantees. Cited.
- A `qShare` is a one-time hash-based (QOTS) signature over `d` assigned
  codeword symbols of a Reed-Solomon encoding of the statement. A `qAttest`
  is a set of `2f + 1` valid, mutually non-conflicting qShares, written as
  pairs `(i, qShare)`; verification keys are registered as
  `vk_i = (i, vk_QOTS)`. Cited.
- Each party generates its one-time key independently; no interactive
  setup, preprocessing, SNARK, or trusted setup. Each QOTS key pair may be
  used for at most one `qShareSign`. Cited.
- The papers' primary measure is `d`, the number of symbols authenticated
  per party, and the reduction factor `m/d`. They state explicitly that
  this measure excludes serialization overhead, authentication checksums,
  and metadata, which are outside the scope of the papers. Cited
  (2026/3199, Section 1; 2026/2810, Section 2.2). **Therefore every
  "size" below is first an authenticated-byte count, not a wire size.**
  Wire sizes require a hash-output length the papers do not pin (see
  "Wire size: what the papers do not give").

Statement size: the papers work with `m = 32` bytes (a 256-bit digest).
Cited. A Leios block point is 32 bytes, so the statement size fits; what
that fit means for a vote is a model-fit question, not a size question.

## Deterministic sizing (2026/3199, cohort construction, Section 4.2)

For `n >= 94` the cohort construction gives `d = 1` authenticated byte per
party: the 32-byte statement is encoded to a Reed-Solomon codeword of
length `m^ <= 187` bytes, parties are partitioned into cohorts of at most
`m^` members, each party authenticates one distinct codeword byte in its
cohort, and any `f + 1` honest parties leave at most `Dmin - 1` codeword
coordinates unauthenticated. The construction's stated condition is
`f + 1 > (m - 1) K = 31 K`, where `K` is the number of cohorts. Cited.

Leios scales are not of the form `3f + 1`, so `f` is taken as
`floor((n - 1) / 3)` and the quorum as `2f + 1`; the 1-2 leftover parties
are not in `3f + 1`. This rounding is Derived, not a paper parameter.
Cohort count is taken as `K = floor(n / 94)` with cohort size
`ceil(n / K)`, which keeps every cohort in the papers' 94-187 member range
and satisfies the stated condition at all four scales; the per-party
`d = 1` and every total below are independent of this `K` choice.

| seats n | f | quorum 2f+1 | K (floor(n/94)) | cohort size ceil(n/K) | f+1 > 31K ? | d (bytes/party) | authenticated bytes per qAttest |
|---:|---:|---:|---:|---:|:---|---:|---:|
| 208 | 69 | 139 | 2 | 104 | 70 > 62, yes | 1 | 139 |
| 500 | 166 | 333 | 5 | 100 | 167 > 155, yes | 1 | 333 |
| 900 | 299 | 599 | 9 | 100 | 300 > 279, yes | 1 | 599 |
| 1,500 | 499 | 999 | 15 | 100 | 500 > 465, yes | 1 | 999 |

Arithmetic: authenticated bytes per qAttest = quorum x d = (2f + 1) x 1.
Per-party reduction vs authenticating the full 32-byte statement: 32x.
Cited formula (`m/d`), Derived values. All four scales are at or above
94 parties, so the 1-byte regime applies at every Leios scale; no scale
falls into the `n < 94` striped construction (where `d = ceil(32 / (f+1))`
and the codeword length is `n` itself). The striped regime is therefore
not needed here.

Randomized construction (2026/2810, Section 6) as a cross-check, at the
papers' default assignment-failure target of 2^-128 with codeword length
`m^ = 3m`: sufficient thresholds are fully-adaptive `d = 2` at `f >= 287`
and `d = 3` at `f >= 103`, semi-adaptive `d = 1` at `f >= 1272` and
`d = 2` at `f >= 161`. Cited. At Leios scales this means 208 (f = 69)
meets none of the four sufficient thresholds; 500 (f = 166) meets
fully-adaptive `d = 3` and semi-adaptive `d = 2`; 900 (f = 299) and
1,500 (f = 499) meet fully-adaptive `d = 2` and `d = 3` and
semi-adaptive `d = 2`. These are sufficient conditions, not necessary
ones, and the deterministic construction above dominates them at every
Leios scale. Derived.

## Wire size: what the papers do not give

For `d = 1`, the QOTS signature in 2026/3199 Section 3 is a pair of hash
values, `(H^v(sk1), H^(255-v)(sk2))`, each of length `l` bits, with
`H : {0,1}^l -> {0,1}^l`. The papers state a security target of
`1 - 2^-128` but do not pin `l` in the text read. A qAttest also carries
one party identifier per share (the `(i, qShare)` pairs), whose encoding
is likewise unspecified, plus whatever serialization the deployment adds.
Cited (structure); Gap (the value of `l` and the identifier encoding).

Conditional illustration only, labelled Conjectured: IF `l = 256` (a
256-bit hash, assumed here, not stated in the papers), one qShare is
2 x 32 = 64 bytes before any identifier, so the qAttest payload alone
would be 139 x 64 = 8,896 B (208), 333 x 64 = 21,312 B (500),
599 x 64 = 38,336 B (900), and 999 x 64 = 63,936 B (1,500). These four
numbers are not paper figures and must not be quoted as Measured or
Cited. With `l = 128` they halve; with identifiers or checksums added
they grow by an amount the papers leave open.

## Comparison points

- Telescope certificate at 900 seats: 196,662 B, Measured (PR #515,
  `bench/results/leios-cert-scales.md`). The 599 authenticated bytes of a
  QUASI qAttest at 900 are 328x smaller than that figure, but that ratio
  compares an authenticated-byte count against a wire size and proves
  nothing about wire size. The conditional `l = 256` illustration
  (38,336 B) would be 5.13x smaller than 196,662 B; Conjectured,
  conditional on `l`.
- Leios ranking-block certificate budget: 85,791 B (#518,
  `docs/leios-envelope.md`). The conditional `l = 256` illustration at
  900 (38,336 B) and at 1,500 (63,936 B) would sit under that budget;
  the authenticated-byte totals trivially do. Both statements are
  Conjectured for the same reason: the papers do not pin `l`, and the
  budget comparison only matters if a qAttest is a certificate at all,
  which the model-fit section rejects.

## Model fit: Leios endorsement vs QUASI's task

| Leios endorsement need | QUASI, per its papers | Label |
|---|---|---|
| Attest to one 32-byte target (block point) | Statement is a 256-bit digest, `m = 32` bytes; one statement per context. | Cited |
| Quorum means stake past a threshold, not a headcount | Parties are counted (`2f + 1` parties); no stake weighting anywhere in either paper. A weighted layer would be this repo's, not QUASI's, and its counting argument would not be QUASI's. | Cited (absence); Gap (weighted design) |
| Evidence the attesters actually validated the block | Pre-validation is an input assumption: the oracle only serves the pre-validated `M`, and unforgeability is stated only when honest parties contribute on `M`. The attestation carries the claim, not a checkable validation record. | Cited |
| Bind attesters to one target; expose equivocation | Two valid qAttests on different statements in one context expose only overlapping signers whose assigned bytes differ; signers whose bytes match are indistinguishable from honest replay. Accountability is limited by construction and only partially improved by the Section 7 techniques (Cited examples: 1 detected corruption at n = 284, `d = 1`, rising to 32 when assignments cycle over all 187 bytes). Whether a Leios equivocation is detectable enough is not decided by the papers. | Cited; Gap for Leios |
| Rogue-key / adversarial key generation | No treatment found in either paper: key generation is described as independent, with no rogue-key or adversarial-key-registration analysis. | Gap |
| One-time keys across many rounds | Each QOTS key pair is single-use; key management is explicitly orthogonal and out of scope in both papers (XMSS is mentioned as a possible manager). A Leios-scale rotation/management design is not supplied. | Cited; Gap (design) |
| Publicly verifiable, attributable evidence for clients | Yes: a qAttest exposes who contributed, like aggregate signatures, and the authors name external attestation for signature-free consensus as a use case. | Cited |

## Verdict

**Desk-rejected as a Leios endorser-block finality-certificate
replacement.** The size arithmetic is attractive only in authenticated
bytes, and the conditional wire illustration depends on a hash length
the papers do not pin; but the rejection is on model fit, not size:
QUASI counts parties, not stake; it assumes pre-validation rather than
evidencing it; and its equivocation accountability at `d = 1` is weak.
No size claim here depends on an implementation, and none should be
quoted without the `l` caveat.

**Gap for the authors' named use case** (client-facing attestation of
already-committed state): the exact missing piece is a Leios-layer
design that maps endorser endorsement to a single pre-validated
32-byte statement with stake-weighted counting, an equivocation
exposure rule, and a one-time-key rotation scheme. QUASI supplies none
of those three; until such a design exists and is argued, this packet
opens no prototype work.

The four iVRF proof Gaps are untouched by this packet and remain Gap.
Credit: kshot.
