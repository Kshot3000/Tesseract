---
CIP: TBD (draft — not submitted; submission is the author's call)
Title: Hybrid post-quantum signatures for Praos block production and a maxBlockHeaderSize raise
Category: Consensus
Status: Proposed (draft in this repository)
Authors: Kyle Cox
Created: 2026-12-22
License: CC-BY-4.0
---

# CIP-TBD — Hybrid post-quantum signatures for Praos block production

> Draft status: this document lives in the Tesseract repository
> (`docs/cip/`) for review. It has **not** been submitted to the Cardano
> CIPs repository. Every size figure below is **Measured** in this
> repository on forged, validated headers at mainnet parameters
> (`docs/SPEC.md` §6, `bench/results/header-sizes.md`) unless it carries
> an explicit Estimate / Conjectured / Gap label. Claim labels are part
> of the text and must not be stripped.

## Abstract

Cardano's block-production signatures — the KES hot-key signature and
the VRF-based leader election — rest on assumptions that a
cryptographically relevant quantum computer breaks (Shor). This
proposal migrates Praos block production to a **hybrid header seal**:
the existing classical signatures are kept, and a hash-based
key-evolving signature (hash KES) in its **anchored** form is added, so
block production never depends on a single assumption family during the
transition. At mainnet parameters the anchored hybrid header measures
**1,662 B** (Measured), which exceeds the current
`maxBlockHeaderSize` of **1,100 B**. The proposal therefore also raises
`maxBlockHeaderSize` from 1,100 B to **2,048 B** — a protocol-parameter
change that stays well inside constitutional guardrail **MBHS-01**
(maximum 5,000 B), so no guardrail change is required. Leader election
moves to the hash-based iVRF construction evaluated in this repository;
its two open proof gaps (QROM security and the nonce-grinding bound)
are named in this document (§ Specification 3 and § Open gaps) and are
**not** claimed as properties.

## Motivation

1. **Harvest-now, forge-later is a present-tense risk for long-lived
   keys.** Pool cold keys and historical headers are public today. A
   future quantum adversary that can forge classical signatures can
   dispute history signed only classically. Hash-based signatures rest
   on hash-function assumptions (preimage / second-preimage resistance,
   sized for Grover) and are the conservative post-quantum family
   behind NIST's SLH-DSA standard; the construction here is a
   WOTS+-style hash KES (§ Specification 1).
2. **The header is the binding constraint, not the block.** A naive PQ
   header does not fit Cardano's current limits: a plain (unanchored)
   hash-KES header measures 2,280 B and an ML-DSA-44 KES header
   4,693 B (both Measured, SPEC §6). The anchored construction —
   registering the period half of the KES signature once per pool per
   KES period in a block body — brings the PQ-only header to
   **1,598 B** and the hybrid header to **1,662 B** (Measured). Only
   the anchored form is proposed.
3. **External migration clocks are running.** NIST IR 8547 (final,
   Oct 2026) deprecates quantum-vulnerable public-key algorithms after
   2030 and disallows them after 2035 (Cited; see
   `docs/threat-model.md` §7). CPS-0030 scopes Cardano's own
   post-quantum work with KES/VRF replacement explicitly open (Cited).
   A hybrid transition can start before those dates without betting
   the chain on any single new assumption.

## Specification

### 1. Hybrid header seal (anchored hash KES + classical)

- The block header carries, in addition to the existing classical KES
  signature and VRF proof, a hash-KES signature over the same signed
  header bytes (domain-separated, scheme-tagged; the reference header
  format is SPEC §6, scheme IDs 0x06 hybrid-anchored / 0x07 PQ-only
  anchored).
- **Anchoring (SPEC §7b).** The top (period) half of the hash-KES
  signature is registered once per pool per KES period as a 727 B
  entry in a block body (Measured). Headers in that period then carry
  only the short (per-slot) half. Anchors are branch-local: a rollback
  past the carrying block removes the anchor, and a branch that never
  carried it rejects the pool's short-form headers for that period
  (the pool's next header there self-anchors at full size).
- Header sizes at mainnet parameters (Measured, SPEC §6,
  `bench/results/header-sizes.md`):

  | KES scheme | PQ-only | Hybrid (+ Ed25519) |
  | --- | --- | --- |
  | Anchored hash KES | **1,598 B** | **1,662 B** |
  | Hash KES (unanchored) | 2,280 B | 2,344 B |
  | ML-DSA-44 KES | 4,693 B | 4,757 B |

- Verification accepts a header only if **both** the classical and the
  hash-KES signatures verify during the hybrid era (the transition
  never depends on one assumption family). A later hard fork may
  retire the classical component (scheme 0x07, PQ-only anchored,
  1,598 B); that retirement is out of scope for this CIP.

### 2. Parameter change: `maxBlockHeaderSize` 1,100 → 2,048

- New value: **2,048 B**.
- It fits the proposed hybrid anchored header (1,662 B) with 386 B
  (23%) of headroom for encoding growth, and the PQ-only anchored
  header (1,598 B) with 450 B.
- It deliberately does **not** fit the unanchored hash-KES header
  (2,280 B) or the ML-DSA-44 KES header (4,693 B): the limit itself
  steers implementations to the anchored construction and caps the
  diffusion cost of the header (§ Rationale).
- Guardrail check: MBHS-01 permits `maxBlockHeaderSize` up to
  5,000 B. 2,048 B is 41% of the guardrail maximum, so this is a
  protocol-parameter change enacted through the normal parameter-change
  governance action — **not** a guardrail change.
- The anchor's 727 B body cost is charged against `maxBlockBodySize`
  (90,112 B today), once per pool per KES period, so the body limit is
  not the binding constraint. At ~6,480 blocks per period the headers
  save ≈4.4 MB per period against ≈2.2 MB of anchor body bytes if all
  ~3,000 pools register one anchor per period (derived from the
  Measured sizes in SPEC §7b). A pool that forges a single block in a
  period pays 45 B more than it saves; from two blocks on it saves.

### 3. Leader election: iVRF sortition, with its gaps named

- Leader election replaces the ECVRF proof in the header with the
  hash-based iVRF construction (Esgin et al., ePrint 2022/993; Cited)
  as integrated in the reference implementation: per-epoch commitments
  fixed before the epoch nonce exists (SPEC rule 7.1) and stake fixed
  before any nonce input exists (rule 7.0).
- Assumption status in the Praos setting (`docs/ouroboros-pq.md`
  §4.6; external statement: issue #593):
  - Uniqueness under adversarial keys — **Proven** (whitepaper Lemma 1,
    for this repo's exact encoding).
  - Pseudorandomness for honestly generated keys — **Cited**
    (iVRF paper Theorem 5.2).
  - Unpredictability under adversarial keys — **Proven in the
    classical random-oracle model only** (whitepaper Lemma 2, via the
    commitment/stake timing rules above).
  - Assumption 4, the same statement against a quantum adversary
    (QROM) — **Gap**. No QROM version of Lemma 2 exists in the paper
    or in this repository.
  - Assumption 5, the nonce-grinding counting bound (how many distinct
    epoch nonces an adversary can induce by publish-or-withhold, and
    whether the CPS-0021 quantification for ECVRF carries over) —
    **Gap**. The bound has not been redone for the iVRF output
    definition.
- This CIP does **not** claim quantum-secure leader election. It
  claims a hash-based sortition path whose classical-ROM argument is
  Proven, with the QROM and grinding statements open and named. A
  deployment decision that requires those gaps closed should wait for
  them; the hybrid seal in §1 does not depend on them (the seal can
  ship with ECVRF retained, at the same header sizes, since the iVRF
  proof field replaces the VRF field it succeeds).

## Rationale

### Why hybrid, why anchored, why hash-based

- **Hybrid** removes the single-point assumption risk in both
  directions: if the classical schemes fall to a quantum adversary,
  the hash-KES seal still authenticates block production; if a flaw
  were found in the new construction, the classical seal remains.
- **Anchored** is what makes the size fit: 682 B (30%) smaller than
  the unanchored hash-KES header (Measured, SPEC §7b), at a body cost
  paid once per pool per period instead of on every header.
- **Hash-based** is the conservative PQ choice for a KES role:
  security reduces to hash properties, forward security comes from
  key evolution as with today's KES, and no lattice assumption is
  needed in the header path. ML-DSA-44 was measured and rejected on
  size alone (4,693 B header — it would consume 94% of the MBHS-01
  maximum by itself).

### The Δ / diffusion argument (Estimate — uncalibrated)

Praos's security margin depends on blocks diffusing within the slot:
raising the header limit raises the per-hop serialisation cost of the
header, which eats into Δ. This must be argued with numbers, not
waved.

Modelled in `bench/results/header-diffusion.md` (release-build
simulation, 3,000 relays, header-first diffusion; **Estimate — the
model is not calibrated against live Cardano blockperf data, and that
calibration is a Gap**):

- Empty blocks (the case that isolates header cost): the anchored
  1,598 B header adds **+1.5 ms (+0.3%)** to time-to-95%-of-relays in
  the base configuration, **+3.1 ms (+0.7%)** with 20 peers dialled,
  and **+9.7 ms (+2.1%)** in the harshest column (half the relays on
  10 Mbit/s uplinks). The sensitivity sweep (issue #109) keeps the
  anchored header within +0.2% to +0.7% in every variant except that
  harsh uplink column.
- Full 90 KB blocks: body transfer dominates and the model cannot
  separate a header cost from its fetch-peer artefact — the
  empty-block figures are the bound to use.
- Scale check: the worst modelled anchored cost (9.7 ms) is ~1% of
  the 1-second slot. By contrast the unanchored 2,280 B header costs
  up to +4.3% and a ~6 KB header up to +14.7% in the same model —
  which is why this CIP caps the limit at 2,048 B rather than
  proposing the guardrail maximum, and why the anchored form is the
  only one proposed.
- Header-check time also favours the anchored form: 0.065 ms vs
  0.121 ms for the full hash KES (Measured on one core,
  `bench/results/parallel-sync.md`).

**Honest limit of this argument:** these are modelled differences on
an uncalibrated baseline. Before the parameter change is enacted, the
diffusion model should be re-run against live blockperf data; if the
calibrated Δ cost of the 1,662 B hybrid header materially exceeds the
modelled range, the proposed value — not the guardrail — is what
should be revisited. That calibration is listed as a Gap below, not
assumed away.

### Alternatives considered

- **PQ-only from day one** (drop the classical seal): rejected for
  the transition — it bets the chain on the newest construction and
  on the iVRF gaps closing on schedule.
- **ML-DSA-44 KES**: rejected on measured size (4,693 B).
- **Raise the limit to the 5,000 B guardrail maximum**: rejected —
  it would admit header forms whose modelled diffusion cost is
  several times the anchored form's, for no current need.
- **Do nothing until QROM/grinding gaps close**: the seal (§1) does
  not depend on those gaps; waiting leaves harvest-now-forge-later
  exposure growing against the NIST 2030/2035 clocks (Cited).

## Backwards compatibility

- The parameter change alone is backwards compatible (a limit raise;
  existing headers remain valid).
- The hybrid seal is a consensus change requiring a hard fork: pre-fork
  headers remain valid history; post-fork headers must carry both
  seals. Wallets and non-block-producing nodes are unaffected except
  for header-size accounting.
- Operational certificates gain the anchor-registration flow: a pool
  must register its period anchor before (or with) its first
  short-form header of a period; the self-anchoring fallback means a
  missed registration costs the pool one full-size header, not its
  blocks — subject to the commitment-authentication decision in
  § Open gaps.

## Path to Active

1. Review of this draft and independent verification of the measured
   figures against `bench/results/header-sizes.md` (proposer ≠
   verifier).
2. Diffusion-model calibration against live blockperf data (closes
   the Δ Gap or revises the proposed value).
3. Testnet deployment of the hybrid seal with the 2,048 B limit;
   anchor-registration tooling in pool operator workflows.
4. Governance: protocol-parameter change action for
   `maxBlockHeaderSize` (within MBHS-01) plus the hard-fork
   governance action for the hybrid seal era.
5. The iVRF sortition (§3) activates only under its own review; its
   Gaps are tracked in § Open gaps.

## Open gaps (named, not upgraded)

- **iVRF assumption 4 (QROM)** — Gap.
- **iVRF assumption 5 (nonce grinding)** — Gap.
- **Diffusion calibration** against live network data — Gap (the
  § Rationale numbers are Estimate until then).
- **Commitment authentication mechanism** — open decision (SPEC §12):
  how epoch commitments and anchors are authenticated is not yet
  fixed, and the choice affects the registration flow in §1.

## Copyright

This CIP draft is licensed under CC-BY-4.0.

— @kshot9000 (https://x.com/kshot9000) · Cardano/Midnight: addr1q8hnl6vl5a6k3rw3n5g3jtte696zcl76kfatzv7gpswa9r0dj7fma6klq55y4ffm7tf0em09udnyhuk4ah92pl5x9jpqjae44v
