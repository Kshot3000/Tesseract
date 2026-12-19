# Cardano migration path — CIP-style draft preparation

**Status: DRAFT preparation only.** This document has not been submitted to
Cardano, claims no CIP number, and does not claim that Cardano-side ledger,
hard-fork-combinator, wallet, or node work exists in this repository. It
reorganises evidence already in this repository into the shape a future
proposal would need. Claim labels are preserved as they stand in the source
documents; no Gap is upgraded here, and no new headline number is introduced.

## Abstract

Tesseract is a research prototype of a post-quantum variant of Ouroboros
Praos (`docs/SPEC.md` §1). Its migration design (SPEC §11) moves block
production through a classical era, a hybrid era in which classical **and**
post-quantum credentials must both verify, and a checkpointed PQ-only era.
Every header carries an immutable scheme id, and the id required for a slot
comes only from a validated era schedule, never from a peer or from the
header itself (`src/scheme.rs`).

## Motivation

A cryptographically relevant quantum computer running Shor's algorithm breaks
the discrete-log cryptography Praos uses for leader election, block signing,
and pool cold keys (SPEC §1; `README.md`). Replacing those pieces in one step
would bet the chain on young post-quantum code alone. SPEC §11 therefore
requires both credentials during the hybrid era: an AND combiner, not an OR,
so a failure of either the classical scheme or the post-quantum scheme alone
does not by itself let an attacker forge a hybrid header. After cutover, a
checkpoint is needed because classical-era history was signed only
classically and could otherwise be re-forged (SPEC §11, route item 4).

Transaction signatures, addresses, and smart-contract primitives are out of
scope in this repository and belong to the ledger layer (SPEC §1). A real
Cardano proposal would have to cover or explicitly depend on that work.

## Specification of the migration

### Era schedule and scheme ids

The implemented mechanism is `EraSchedule` in `src/scheme.rs`, described in
SPEC §11:

| id | Era | Ed25519 | KES |
|---|---|---|---|
| 0x01 | Classical | required | none |
| 0x02 | Hybrid | required | hash WOTS+ |
| 0x03 | PQ-only | forbidden | hash WOTS+ |
| 0x04 | Hybrid | required | ML-DSA-44 |
| 0x05 | PQ-only | forbidden | ML-DSA-44 |
| 0x06 | Hybrid | required | hash WOTS+, anchored (SPEC §7b) |
| 0x07 | PQ-only | forbidden | hash WOTS+, anchored (SPEC §7b) |

- The registry is append-only; a new combination gets a new id and an unknown
  id is rejected.
- `Params::era_schedule` maps slots to scheme ids. Relabelling a hybrid header
  as PQ-only to drop its classical signature fails, and so does the reverse
  (SPEC §11; `tests/eras.rs`).
- A schedule is validated when built: it starts at slot 0, slots strictly
  increase, every id is registered, eras never go backwards, all entries use
  one KES construction, and no entry repeats the id already in force
  (`src/scheme.rs`, `EraSchedule::new`; issue #386).
- The checkpoint value commits to the schedule hash, which covers every
  `(slot, scheme id)` pair, so nodes that disagree about any part of the
  schedule cannot agree on the checkpoint (SPEC §11).
- The checkpoint rule (SPEC rule 9) is checked in the one header-validation
  path, so it binds the store, a directly applied ledger, the parallel sync
  path, and the WASM light client alike. Its stated limits remain: one
  checkpoint, configured in the parameters; nothing here distributes, updates,
  or authenticates it, and a node started from state already past the height
  is not re-checked (SPEC §11).

`docs/ouroboros-pq.md` §6 sketches additional Cardano-facing phases (agility,
dual registration, hybrid enforcement, PQ-only). That sketch is a proposal in
a research document, not implemented Cardano ledger behaviour, and where it
differs from the code — for example a combined classical-plus-PQ VRF output —
the code is what this repository has tested. In the code, leader election
uses the hash-based iVRF in every era; SPEC §11 notes that on Cardano the
classical ECVRF would be swapped for the iVRF at the start of the hybrid era,
with its own commitment-registration lead time (rule 7.1). The classical era
in the prototype also uses a plain Ed25519 key per operational certificate,
not Cardano's forward-secure Sum6 KES, so it exists to test migration rather
than to model today's security exactly (SPEC §11, "Prototype
simplifications").

### Operational certificates and cold keys

Implemented (SPEC §7a, §11; `src/block.rs`, `src/ledger.rs`):

- A pool's cold key in the prototype is SLH-DSA-SHA2-128s (FIPS 205), and
  every registry entry 0x01–0x07 names that cold-key scheme.
- Operational certificates (OCs) are registered on chain rather than carried
  in every header, are bound to one scheme id, and carry the classical key for
  eras that need one. A hybrid-era certificate cannot be used after cutover,
  so a pool registers a PQ-only certificate before it.
- `register_opcert` requires the cold signature to verify and the counter to
  be strictly greater than both the current and any pending OC. A new OC
  becomes current only after `opcert_activation_delay` slots; until then the
  previous OC stays current, and from the activation slot headers under the
  old KES key are rejected. Activation is branch-local. Rotating or revoking a
  hot key therefore takes the activation delay; it is not instant (SPEC §7a).

Gap: there is no implemented rotation of a live Cardano Ed25519 cold key to a
post-quantum cold key in this repository. Prototype pools start with the
SLH-DSA cold key, including in the classical era. The dual-registration and
cross-signing idea in `docs/ouroboros-pq.md` §6 (Phase 1) is a written
proposal only: no certificate type, ledger rule, pool-identity continuity
rule, delegation or reward-account treatment, or deadline for pools that do
not register PQ keys is implemented or tested here. Those are Cardano-side
design decisions a real proposal must specify.

### No chain reset — what is and is not shown

The design intent is continuity, not a new chain: one era schedule assigns a
scheme to every slot, hybrid headers stay bound by their PQ signatures, and
the cutover checkpoint pins exactly one block at one height so forged
classical signatures cannot replace history before it (SPEC §11).

That is as far as the evidence goes. `src/genesis.rs` encodes a chain's
genesis as public data — parameters (including the era schedule and any
checkpoint), genesis nonce, and each pool's cold key, stake, and starting
registrations — so anyone can rebuild the genesis ledger and validate this
prototype's chain from block 1. A schedule must start at slot 0. Nothing in
that code imports a live Cardano ledger state, UTXO set, stake distribution,
pool registrations, protocol parameters, or block history; nothing
distributes or authenticates a checkpoint for a live chain; and a node started
from state already past the checkpoint height is not re-checked (SPEC §11).
So "no chain reset" is a property of the proposed era/checkpoint shape, not a
demonstrated migration of live Cardano. Proving it for Cardano would need
the Cardano-side ledger and hard-fork work that is not in this repository.

## Rationale

- **Hash-based where it fits.** Leader election (iVRF), default block signing
  (WOTS+ KES), and cold keys (SLH-DSA) rely on hash functions; consensus keys
  are used a bounded number of times on a known schedule (SPEC §11).
- **AND, not OR, in the hybrid era**, for the reason given under Motivation.
  SPEC §11 states the classical signature costs 64 bytes per header.
- **No negotiation.** The required scheme id is a pure schedule lookup, which
  removes a downgrade negotiation surface (`src/scheme.rs`).
- **Certificates on chain.** Registering the OC once instead of carrying it in
  every header is what keeps the measured headers below the sizes quoted next
  (`README.md`; SPEC §7a), at the cost of the activation delay above.

### Small-pool impact, using only numbers already in the repo

No small-pool-specific measurement exists in this repository, so this section
only restates existing figures with their source labels; it does not derive a
new cost, bandwidth, or hardware requirement.

- Header sizes are **Measured** on forged, validated headers at mainnet
  parameters (SPEC §6): anchored hash KES 1,598 B PQ-only (0x07) and 1,662 B
  hybrid (0x06); hash KES 2,280 B PQ-only (0x03) and 2,344 B hybrid (0x02);
  ML-DSA-44 KES 4,693 B PQ-only (0x05) and 4,757 B hybrid (0x04).
  `scripts/check_evidence.py` checks the SPEC §6 table against
  `bench/results/header-sizes.md`.
- `README.md` states these stay under 5,000 bytes, the most Cardano's
  constitution allows for `maxBlockHeaderSize` (guardrail MBHS-01), and that
  mainnet's current value is 1,100 bytes, so a parameter change would still be
  needed. That is the README's statement, not a governance outcome.
- Costs reported in `README.md` from `bench` on a 2.3 GHz Xeon server core:
  building an iVRF commitment for a 432,000-slot epoch ~230 ms once per epoch;
  hash KES sign / verify header ~0.06 ms / ~0.11 ms; building a period's
  2^17-leaf tree ~15 s once per 36 h, ahead of time. SPEC §4b adds that the
  tree must be built before the period starts and that the prototype builds it
  lazily.
- Anchored hash KES (SPEC §7b): each anchor costs 727 B in a block body once
  per pool per period; a pool that forges a single block in a period pays 45 B
  more than it saves, and from two blocks on it saves. Anchors are never
  pruned from ledger state here — a **Gap** stated in SPEC §7b.
- Operational burden already recorded as such: a pool must register an iVRF
  commitment every epoch, and missing a registration means not producing
  blocks in that epoch (SPEC §12, "Key storage"); hash-KES one-time-key state
  must persist across restarts, with the rollback and production-adapter
  limits stated as **Gap** in SPEC §12.

Whether these costs are acceptable for small pools on real Cardano hardware
and network conditions is not measured here. In particular,
`docs/ouroboros-pq.md` §7 lists re-measuring network delay (`Delta`) with
larger headers as an open problem.

## Path to active

Nothing in this repository can activate anything on Cardano. A credible path
would need, at minimum, each of the following as separately reviewed work,
none of which is claimed here:

1. Close or explicitly bound the open Gaps below, starting with the iVRF proof
   Gaps.
2. A Cardano-side specification: ledger rules, certificate and registration
   types, cold-key rotation and pool-identity continuity, header-size
   parameter change, hard-fork-combinator era transition, and checkpoint
   distribution and authentication.
3. Independent review and audit of the hand-written hash-KES code, which SPEC
   §12 records as unreviewed, or replacement with a vetted library.
4. Testnet evidence at realistic scale, including network-delay measurement.
   No testnet is boarded or claimed by this document.
5. The normal Cardano CIP and governance process. This draft has no CIP
   number and has not been submitted.

## Linear Leios migration review

### Production and endorsement

**Cited** — [Linear Leios](https://github.com/input-output-hk/ouroboros-leios/blob/695a34109b2d517f86d2ee0f9a0afe65d857212a/docs/leios-design/README.md#L52) gives the producer an EB opportunity alongside the RB. [CIP-0164](https://github.com/cardano-foundation/CIPs/blob/69fa4808e71479ba034caa2a29c6444ab558d221/CIP-0164/README.md#L908-L937) seats the top active-stake pools deterministically for an epoch, breaking ties by pool ID. Every member is eligible on every EB. [The vote](https://github.com/cardano-foundation/CIPs/blob/69fa4808e71479ba034caa2a29c6444ab558d221/CIP-0164/README.md#L950-L967) signs the announcing RB header hash. These rules specify no separate IB draw or use of the Praos leader output for voter selection in this version.

**Cited** — Distinguish the benchmark. [vote.rs](https://github.com/input-output-hk/ouroboros-leios/blob/695a34109b2d517f86d2ee0f9a0afe65d857212a/crypto-benchmarks.rs/src/vote.rs#L122-L151) includes persistent voters and tests nonpersistent eligibility using the election-ID signature and stake. [bls_vote.rs](https://github.com/input-output-hk/ouroboros-leios/blob/695a34109b2d517f86d2ee0f9a0afe65d857212a/crypto-benchmarks.rs/src/bls_vote.rs#L56-L69) separates election and message signatures. [vrf.rs](https://github.com/input-output-hk/ouroboros-leios/blob/695a34109b2d517f86d2ee0f9a0afe65d857212a/crypto-benchmarks.rs/src/vrf.rs#L48) supplies a separate primitive. [Vote.lean](https://github.com/input-output-hk/ouroboros-leios/blob/695a34109b2d517f86d2ee0f9a0afe65d857212a/post-cip/formal-crypto/lean/src/Leioscrypto/Vote.lean#L17-L46) and [Certificate.lean](https://github.com/input-output-hk/ouroboros-leios/blob/695a34109b2d517f86d2ee0f9a0afe65d857212a/post-cip/formal-crypto/lean/src/Leioscrypto/Certificate.lean#L17-L49) model that two-class vocabulary. These files do not establish shared-output wiring.

**Gap** — Relative to [Tesseract’s Praos obligations](https://github.com/Kshot3000/Tesseract/blob/b2f0405282115f64ca220b3158853792a74e7eb3/docs/ouroboros-pq.md#L407-L491), “harder” below means extra proof obligations. No quantitative security ordering claimed.

| Obligation | Linear Leios | Hypothetical identical output for production and endorsement |
|---|---|---|
| QROM Lemma 2 | Unchanged for production. Membership is public ledger data, with no private per-EB draw to predict. | Harder composition. Specify a joint eligibility law and what is public before each decision. A single-role lemma would not establish independent draws. |
| Nonce grinding | Same production Gap. Holding PoolDistr fixed, changing a nonce cannot change the deterministic seat map. Still need a chain-level bound covering permitted announcement, vote, certificate and rollback histories and their effect on the nonce inputs. | Harder joint objective. One seed determines both outcomes. Bound the joint event over admissible histories, without counting a second independent seed choice. |
| 7.0/7.1 snapshot fit | Harder integration. Prove branch-by-branch agreement on active stake, tie order, key eligibility, weight denominator and commitment cutoff through settlement. | Also pin the two role thresholds and stake views to the intended epochs. |
| Per-epoch rotation | Same iVRF Gap plus a separate voting-key lifecycle. Prove effective online stake through activation, expiry, missing registration and rollback. [Pending announcements retire at rollover](https://github.com/input-output-hk/ouroboros-leios/blob/695a34109b2d517f86d2ee0f9a0afe65d857212a/docs/leios-design/README.md#L1063). | Also show which role uses which root at rollover and that both agree after rollback. |

**Proven** — Conditional arithmetic only. For one uniform U on [0,1) and eligibility tests U < p and U < q with p,q in [0,1], both pass exactly when U < min(p,q), hence joint probability min(p,q). This example assumes a shared scalar and threshold tests. It does not model the CIP committee.

**Gap** — All four stay open. A transfer would need a trace mapping from the selected Leios version to the Praos proof model, including what certification changes in the ledger before the next snapshot. No adoption or protocol change proposed.

### Certificate compatibility and RB capacity

**Cited** — [CIP-0164's example parameters](https://github.com/cardano-foundation/CIPs/blob/69fa4808e71479ba034caa2a29c6444ab558d221/CIP-0164/README.md#L2525-L2526) use 900 seats and 75% of **total active stake**. [The certificate goes in the RB body](https://github.com/cardano-foundation/CIPs/blob/69fa4808e71479ba034caa2a29c6444ab558d221/CIP-0164/README.md#L1160-L1164). This comparison uses [upstream trace configuration](https://github.com/input-output-hk/ouroboros-leios/blob/695a34109b2d517f86d2ee0f9a0afe65d857212a/leios-trace-hs/src/LeiosConfig.hs#L194) as a scenario, not a universal limit or a live committee reading.

**Proven** — The archived 500-seat [fixture](https://github.com/Kshot3000/Tesseract/blob/b2f0405282115f64ca220b3158853792a74e7eb3/bench/results/vote-cert.md#L15-L20) is plain ShortVote. [The example](https://github.com/Kshot3000/Tesseract/blob/b2f0405282115f64ca220b3158853792a74e7eb3/examples/certs.rs#L157-L169) calls verify_telescope_short. [Support](https://github.com/Kshot3000/Tesseract/blob/b2f0405282115f64ca220b3158853792a74e7eb3/src/vote.rs#L1260-L1274) adds a block hash per distinct vote. Using the [slot encoding](https://github.com/Kshot3000/Tesseract/blob/b2f0405282115f64ca220b3158853792a74e7eb3/src/hashkes.rs#L670-L693) with 35 nodes and depth 10, short = 4 + 2 + 16×(35+10) = 726 bytes. For [chain length u and d distinct votes](https://github.com/Kshot3000/Tesseract/blob/b2f0405282115f64ca220b3158853792a74e7eb3/src/vote.rs#L999-L1013), size = 4 + 2u + d×(726 or 758). Recomputing with u=228, d=184 and giving the certificate the entire 90,112-byte body:

| Conditional encoding | Bytes | Excess before other RB data |
|---|---:|---:|
| Plain | 134,044 | 43,932 |
| Support with the same chain shape | 139,932 | 49,820 |

**Proven** — Neither fits this scenario. At u=228 the support limit is floor((90,112−460)/758) = 118 distinct ballots before anchors, ancestry evidence or framing. For the 900-seat CIP example, a full-width [bitmap and signature](https://github.com/cardano-foundation/CIPs/blob/69fa4808e71479ba034caa2a29c6444ab558d221/CIP-0164/README.md#L3465-L3468) with [48-byte signature](https://github.com/cardano-foundation/CIPs/blob/69fa4808e71479ba034caa2a29c6444ab558d221/CIP-0164/README.md#L3523-L3524) take ceil(900/8)+48 = 161 raw bytes, or 166 with minimal definite CBOR (array head + two byte-string heads = 1+2+2). This is field accounting across different fixtures, not an equal-security benchmark.

**Gap — endorsement authenticity.** [Support verification](https://github.com/Kshot3000/Tesseract/blob/b2f0405282115f64ca220b3158853792a74e7eb3/src/vote.rs#L1281-L1310) checks signatures on voted blocks with a caller-supplied ancestry predicate. [CIP validation](https://github.com/cardano-foundation/CIPs/blob/69fa4808e71479ba034caa2a29c6444ab558d221/CIP-0164/README.md#L971-L990) requires the specific announcing RB. Require an exact-message verifier or a proved implication to that endorsement, plus authenticated epoch keys and anchors. Ancestry alone does not establish which closure the voter validated.

**Gap — selection and quorum.** A target-keyed chain does not by itself bound the number of eligible targets across histories. Specify admissible targets, starts and total failure accounting. A count threshold cannot establish a stake threshold without weights. For example, three of four seats at weights (10,10,10,70)% can represent just 30%. Require a weighted proof against the full denominator, plus availability accounting for keyless and offline stake.

**Gap — scale.** No runtime measurements here. [#515](https://github.com/Kshot3000/Tesseract/issues/515) should record actual committee and weights, u and d, serialized bytes with separate anchor/justification costs, remaining RB body after other payload, and vote diffusion separately from verification. No 900-seat Telescope result follows from this fixture. Faster verification cannot shrink the encoded body. Research only.

## Open Gaps

- **iVRF proof Gaps.** Of nine assumptions in the map in
  `docs/ouroboros-pq.md` §4.6, five are Cited or Proven and four remain
  **Gap**: the quantum (QROM) version of adversarial-key unpredictability,
  the nonce-grinding counting bound redone for iVRF outputs, and the model-fit
  of the rule 7.0 stake snapshot and the rule 7.1 per-epoch key rotation. A
  formal proof is still needed and the composition remains a conjecture
  (SPEC §12; whitepaper Conjecture 9). This document does not change that.
- **Issue #285 (open).** Epoch-0 nonce outputs leak into η₂ because the
  accumulator never resets at the genesis boundary; the fix changes every
  seeded simulator number measured over three or more epochs and needs a
  fix-plus-regeneration slice. No number in this document is taken from those
  simulator tables, and #285 is not fixed here.
- **Unauthenticated commitment registrations (Gap, issue #175).** A commitment
  registration carries no credential binding it to the pool it names and is
  recorded first-wins (SPEC §12). Closing it is a design decision; no
  mechanism is adopted here.
- **Cold-key rotation, checkpoint distribution/authentication, and all
  Cardano-side ledger, hard-fork, wallet, and node work** are not in this
  repository, as described above.
- **Stateful-key safety in production (Gap).** The external monotonic anchor
  is measured against an in-memory reference adapter only; a production
  adapter, lost-anchor recovery, anchoring of vote/AURA/GRANDPA keys, and
  protection against a malicious holder of an exportable key remain Gap
  (SPEC §12; `docs/ouroboros-pq.md` §7).
- **Vote aggregation and network delay.** Post-quantum committee-certificate
  compression and re-measuring `Delta` with larger headers remain open
  problems (`docs/ouroboros-pq.md` §7; SPEC §11 route item 5). No Telescope
  adoption or slashing mechanism is decided here.

## References in this repository

- `docs/SPEC.md` §§1, 4b, 6, 7a, 7b, 11, 12
- `docs/ouroboros-pq.md` §§4.6, 6, 7
- `src/scheme.rs`, `src/genesis.rs`, `src/block.rs`, `src/ledger.rs`
- `tests/eras.rs`, `tests/era_schedule_canonical.rs`
- `bench/results/header-sizes.md`, checked by `scripts/check_evidence.py`
