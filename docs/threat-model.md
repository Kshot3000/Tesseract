# Tesseract threat model: quantum and AI-driven attacks on Ouroboros-style consensus

Status: draft v0.1 (2026-12-08). Scope: block production, leader election, chain selection,
randomness, finality/certificates and the node's network layer for Cardano (Ouroboros Praos and
its planned extensions) and Midnight (a Cardano partner chain). Wallet UX, exchange custody and
smart-contract application bugs are out of scope except where they feed consensus.

The goal of this document is to say plainly **what breaks, when, and what replaces it**, so that
the Tesseract spec and prototype can be judged against concrete threats rather than slogans.

---

## 1. Summary

| # | Threat | Breaks | Severity once CRQC exists | Tesseract mitigation (short form) |
|---|--------|--------|---------------------------|-----------------------------------|
| Q1 | Shor vs. Ed25519 (pool cold keys, op-certs, tx witnesses) | Pool identity, delegation, ledger authorization | Critical | ML-DSA (hybrid with Ed25519 during transition) |
| Q2 | Shor vs. KES leaves (Sum-composed Ed25519) | Forward security; enables posterior-corruption / long-range forks | Critical | Hash-based forward-secure signatures (XMSS/LMS-style) as KES |
| Q3 | Shor vs. ECVRF (leader election) | Private leader schedule, slot theft, targeted DoS | Critical | Post-quantum VRF (open research; see §4.3) |
| Q4 | Shor vs. BLS12-381 (Mithril, Plutus builtins, pairing-based SNARKs) | Stake certificates, light clients, ZK soundness | Critical | Hash-based aggregation via STARKs; FRI-based proof systems |
| Q5 | Quantum vs. class-group VDF (Phalanx anti-grinding) | Grinding cost guarantee | High | PQ-sound sequential function (iterated hash + STARK proof) |
| Q6 | Shor vs. sr25519 / ECDSA / Ed25519 on Midnight (AURA, GRANDPA, partner-chain msgs) | Midnight block authorship and finality | Critical | Same as Q1 + PQ finality votes |
| Q7 | Harvest-now-decrypt-later on encrypted data (Midnight shielded data, any TLS/Noise links) | Confidentiality of past data | High (already live) | Hybrid ML-KEM key exchange now |
| Q8 | Grover vs. hashes (Blake2b-224/256) | Minor margin loss only | Low | Keep ≥256-bit outputs where collision resistance matters |
| A1 | AI-assisted vulnerability discovery in node/ledger/crypto code | Anything, via implementation bugs | High (live today) | Formal spec, differential + fuzz testing, defenders use the same tools |
| A2 | Learned adversarial strategies (selfish forging, timing, withholding) | Chain quality/growth margins when assumptions are near limits | Medium | Proofs hold for any PPT strategy; keep margins, simulate adversaries |
| A3 | Optimized grinding of epoch randomness | Leader-schedule bias | Medium–High | Phalanx-style cost + PQ-sound VDF (Q5) |
| A4 | ML traffic analysis / deanonymization of block producers | Targeted DoS of leaders | Medium | Private leader election (needs Q3), relay topology hygiene |
| A5 | ML-assisted side-channel attacks on PQ implementations, especially on phones | Key extraction | High for mobile signers | Constant-time, masked implementations; fixed-point FN-DSA only |
| A6 | AI-scaled social engineering of key holders and governance | Keys, upgrades | High | Key ceremonies, HSM/TEE, multi-party upgrade authorization |
| H1 | "More GPUs = more security" | n/a, misconception | n/a | Hardware gives speed, not hardness (§6) |

CRQC = cryptographically relevant quantum computer.

---

## 2. System model and assumptions

**Protocol family.** Ouroboros Praos: time is divided into slots and epochs; a party with relative
stake α wins a slot with probability φ(α) = 1 − (1 − f)^α, checked privately with a VRF evaluated on
the epoch nonce and slot. Blocks are signed with key-evolving signatures (KES) so that keys from
past periods can be erased. The chain-selection rule is longest-chain with a bounded rollback (k)
plus Genesis-style density rules for bootstrapping. Security holds under an honest-stake majority
and Δ-bounded network delay ("semi-synchronous").

**Cardano primitive inventory (what a quantum attacker targets).**

| Role | Primitive today | Public key exposed on-chain? |
|------|-----------------|------------------------------|
| Pool cold key, operational certificate | Ed25519 | Yes (pool registration, every block header's op-cert) |
| Block signing (KES) | Sum6KES built from Ed25519 | Leaf VK revealed in every block signature |
| Leader election | ECVRF-ED25519-SHA512 | Yes (pool registration) |
| Tx witnesses | Ed25519 | Only after first spend (addresses hash the key) |
| Mithril stake certificates | BLS12-381 multi-signatures | Yes |
| Plutus builtins | BLS12-381, secp256k1 ECDSA/Schnorr | Per-contract |
| Hashes | Blake2b-256 / Blake2b-224 | n/a |
| Anti-grinding (Phalanx, CIP-0161) | Wesolowski VDF over class groups | n/a |

**Midnight.** Midnight is a Substrate (Polkadot SDK) partner chain: AURA round-robin block
production with sr25519, GRANDPA finality with Ed25519, partner-chain messages with ECDSA, and
Blake2-256 hashing. The committee mixes permissioned validators and registered Cardano SPOs (the
`D` parameter currently gives SPOs no seats). Its ledger uses zero-knowledge proofs for shielded
state; public material indicates a Plonk/Halo2-family system over pairing-friendly elliptic
curves, which is not post-quantum sound. Sources: Midnight docs, consensus and cryptography pages.

**Adversary.** We model three adversaries and require security against all of them at once:

1. **Classical PPT adversary** with large compute (GPUs/ASICs) and network position, controlling
   less than half the stake. This is the adversary the Praos proofs already cover.
2. **Quantum adversary** with a CRQC that can run Shor on 256-bit elliptic curves in minutes and
   Grover-style search at limited parallelism. Assume it can also record all traffic today.
3. **Automated ("AI") adversary**: any of the above, plus ML systems that search code for bugs,
   optimize attack strategies, analyze traffic and run social engineering at scale. Formally this
   is still a PPT (or QPT) adversary. It does not get new mathematical powers; it gets cheaper and
   faster at finding the places where implementations or assumptions are weaker than the proofs.

---

## 3. How close is the quantum threat?

- Babbush, Zalcman, Gidney et al. (Google Quantum AI with Boneh and Drake, arXiv:2603.28846, March
  2026) estimate Shor's algorithm for 256-bit ECDLP at fewer than ~1,200 logical qubits and under
  ~90M Toffoli gates, which on superconducting hardware with 10⁻³ physical error rates is under
  ~500,000 physical qubits running for **minutes**. This is a large drop from earlier estimates and
  explicitly calls out proof-of-stake consensus as a systemic risk.
- "Minutes" matters for consensus specifically: an attacker who can recover a key from a public key
  within one KES period (36 hours on Cardano) or even within the forging window can impersonate a
  pool live, not just steal dormant funds.
- Cardano's own direction (Dec 2026 roadmap; an unnumbered draft CIP in CIPs PR #1341 that swaps
  the KES leaf for ML-DSA-44, still in triage; CIP-0206, CIPs PR #1300, for ML-DSA/SLH-DSA
  verification in Plutus) is "verify old, sign new": historical blocks stay valid under the rules
  of their time, new authorizations need PQ signatures after a cutoff. The PR #1341 author
  estimates ~6 KB headers. That is above both mainnet's current `maxBlockHeaderSize` (1,100
  bytes) and the constitution's 5,000-byte ceiling for it (guardrail MBHS-01), so it needs a
  hard fork plus a guardrail change. Its scope is the KES leaf only, not the VRF or op-certs.

**Planning assumption for Tesseract:** treat a CRQC as possible within the lifetime of keys and
data created today, and treat harvest-now-decrypt-later as already happening.

---

## 4. Quantum threats in detail

### 4.1 Q1: Shor vs. Ed25519 identity and authorization keys

**Attack.** Every pool's cold verification key is public. With Shor, the attacker derives the cold
secret key, issues a fresh operational certificate with a higher counter for its own KES key, and
forges blocks as that pool. Retiring or re-registering the pool, changing reward addresses and
voting in governance with its stake all follow. For tx witnesses, any address whose key has been
revealed by a spend can be drained.

**Mitigation.**
- Replace Ed25519 with **ML-DSA** (FIPS 204). ML-DSA-44: 1,312-byte public key, 2,420-byte
  signature, fast verification on phone-class CPUs. (Tesseract now uses SLH-DSA for cold keys
  and hash-based KES for block signing; see below and SPEC §2.)
- **Hybrid during transition:** sign with Ed25519 and ML-DSA, accept a block only if both verify,
  until a hard-fork cutoff after which only PQ signatures authorize new actions.
- Optional compact alternative: **FN-DSA** (Falcon, FIPS 206, still being finalized). NIST's
  September 2026 plan, posted for comment, proposes allowing only fixed-point arithmetic for
  signing; we must use only that variant,
  because floating-point Falcon signing has a history of side-channel leaks (see A5).
- **SLH-DSA** (FIPS 205, hash-based) for the highest-value, rarely used keys (cold keys, genesis
  delegates, upgrade authorization): large signatures (~7.8 KB for 128s) but security rests only on
  hash functions.
- **Key-rotation path that does not rely on the old key alone:** a quantum attacker holding the old
  Ed25519 secret can also "rotate". Pre-commit to a PQ key now (hash of a PQ public key registered
  under today's key), so that after the cutoff only the pre-committed PQ key can authorize changes.

### 4.2 Q2: Shor vs. KES (forward security collapses)

**Attack.** Sum-composition KES reveals the leaf Ed25519 verification key inside each block
signature. Erasing old leaf secret keys protects against later key theft classically, but a
quantum attacker does not need the erased key: it recomputes the leaf secret key from the public
leaf key. That gives it valid signatures for **past** periods, which is exactly the posterior
corruption / long-range attack that KES was designed to stop. Combined with Q1 and Q3 it can build
an alternative history that passes signature checks, leaving only chain-density and checkpoint
rules to reject it.

**Mitigation.**
- Use a **hash-based forward-secure signature** as KES. Stateful hash-based schemes (XMSS, LMS, and
  forward-secure variants) map naturally to KES: each period uses fresh one-time keys whose
  secret seeds are derived and then erased, and security reduces to hash preimage/second-preimage
  resistance, which Grover only weakens quadratically.
- Tesseract's default (PR #8) is such a scheme: a two-layer WOTS+/XMSS^MT-style tree with
  ~1.5 KB signatures. The alternative it keeps as an option (and used first, in PR #1) is a
  Merkle tree of ML-DSA-44 period keys: larger signatures, and forward security depends on
  erasure plus lattice hardness.
- Keep Genesis-style density checks and Mithril/checkpoint anchors (once PQ, see Q4) as a second
  line of defense against long-range forks.

### 4.3 Q3: Shor vs. ECVRF (leader election)

**Attack.** The VRF public key is registered on-chain. Recovering the VRF secret key lets an
attacker (a) compute every victim's private leader schedule in advance, removing Praos's
protection against targeted DoS, and (b) produce valid VRF proofs for the victim's slots.
Together with Q1/Q2 this is full impersonation; with Q3 alone it already enables precise
leader-targeted network attacks (A4).

**Mitigation (this is the main open research item for Tesseract).** There is no standardized PQ VRF.
Candidates:

| Option | Idea | Pros | Cons |
|--------|------|------|------|
| Hash-based iVRF (Esgin et al., ePrint 2022/993) | Merkle tree over pre-generated hash-chain outputs; reveal the leaf for each slot (Tesseract uses chains of length one and a new tree per epoch) | Only hash assumptions; small, fast to verify; fits phones | Keys are bounded in number of evaluations and must be renewed; outputs pre-committed |
| Lattice VRF (e.g. LB-VRF, Esgin et al. 2021) | VRF from Module-SIS/LWE | Small-ish proofs (~5 KB) | Few-time keys, needs key refresh; less studied |
| Hash-based VRF via STARK | pk = H(sk); output y = PRF(sk, nonce‖slot); proof = STARK that y was computed with the committed sk | Only hash assumptions; well understood | Proofs tens of KB; proving cost (a fit for GPUs, see §6) |
| Unique-signature VRF | VRF from a PQ unique signature | Simple | No efficient PQ unique signature exists today |
| Commit-reveal or threshold beacon instead of VRF | Leaders derived from shared randomness | Avoids the primitive | Loses private leader election, which A4 then exploits |

Recommendation: the Tesseract prototype (PR #1) uses the hash-based iVRF, which matches this
model's preference for hash-only assumptions. Commitments are renewed every epoch, must be
stable on chain before any input to that epoch's nonce exists, and the stake snapshot must be
fixed by the same point, so that neither keys nor stake can be chosen after the nonce is known
(SPEC §5). That stops key grinding; it does not stop grinding of the nonce itself (A3). Keep a VRF abstraction so the STARK-based or lattice VRF can replace it if
iVRF key sizes or renewal costs prove too high.

### 4.4 Q4: Shor vs. BLS12-381 and pairing-based SNARKs

**Attack.** Mithril aggregates BLS signatures from stake pools to certify stake distributions and
chain state for light clients; forged BLS signatures let an attacker certify an arbitrary chain to
every light client and bootstrapping node. For Midnight, breaking the discrete log behind the
proof system's commitments (e.g. KZG) breaks **soundness**: the attacker can prove false
statements about shielded state (for example, minting value). Zero-knowledge (privacy) of past
proofs is usually statistical and survives, but encrypted notes do not (Q7).

**Mitigation.**
- Replace BLS aggregation with **hash-based signatures aggregated inside a STARK** (the approach
  Ethereum's post-quantum consensus research is pursuing), or with plain ML-DSA certificates and a
  STARK that proves "≥ threshold stake signed".
- Move proof systems to **FRI/STARK-style hash-based** systems (plausibly post-quantum, no trusted
  setup). Larger proofs, but GPUs make proving fast enough.
- Version every proof and certificate with its scheme so old ones can be re-proved under new
  systems.

### 4.5 Q5: Quantum vs. the anti-grinding VDF

Phalanx (CIP-0161) adds a sequential computation to epoch randomness using **Wesolowski's VDF over
class groups of imaginary quadratic fields**. The sequentiality of that VDF depends on the group
order being unknown. Quantum algorithms (hidden-subgroup methods, Hallgren-style class-group
computation) can find the class group structure, after which the "slow" computation can be
shortcut. So after a CRQC, Phalanx's grinding cost guarantee disappears even though the protocol
still looks correct.

**Mitigation.** Use a PQ-sound sequential function: iterated hashing (sequential under standard
hash assumptions) with a STARK proof of correct evaluation, or isogeny-based VDFs if they mature.
Measure verification cost on phone-class hardware.

### 4.6 Q6: Midnight's consensus keys

AURA (sr25519), GRANDPA (Ed25519) and partner-chain messages (ECDSA) are all broken by Shor. The
committee is small and its keys are public, so a quantum attacker can impersonate enough
validators to finalize conflicting blocks. Mitigation is the same as Q1 (ML-DSA, hybrid
transition), plus aggregation of finality votes (Q4) so PQ signature size doesn't dominate.

### 4.7 Q7: Harvest now, decrypt later

Anything encrypted with ECDH today (Midnight shielded outputs encrypted to recipients, wallet
backups, any TLS or Noise transport between nodes or relays) can be recorded now and decrypted
later. Consensus does not depend on confidentiality, but Midnight's value proposition does.
**Mitigation:** hybrid X25519 + **ML-KEM-768** (FIPS 203) for all key agreement now, before a CRQC
exists. This is the one quantum mitigation whose deadline is already past.

### 4.8 Q8: Grover vs. hashes

Grover gives a quadratic speedup for preimage search: Blake2b-256 keeps ~128-bit quantum preimage
security, Blake2b-224 (address hashes) ~112 bits. Grover parallelizes poorly (splitting over M
machines only gives a √M gain) and quantum collision algorithms (BHT) need impractical quantum
memory, so collision security stays effectively at the classical 2^112–2^128. **Mitigation:**
none needed beyond using ≥256-bit outputs wherever collision resistance protects consensus
(block hashes, nonces, Merkle roots). Note this is also why hash-based primitives are the
conservative choice throughout this document.

---

## 5. "AI attacks": what is realistic

An AI system does not break SHA-3 or lattice problems; no known learning method gives a speedup
against well-designed cryptographic primitives, and Tesseract should not claim "AI resistance" in
that sense. What AI realistically does is make attackers **cheaper, faster and more numerous** at
finding gaps between the proof and the deployed system. Those gaps are what we defend.

### A1. Automated vulnerability discovery

LLM-assisted code audit, guided fuzzing and symbolic execution now find real bugs in large
codebases quickly. Targets: node networking (mini-protocol state machines, resource limits),
ledger rule edge cases, serialization (CBOR), the PQ crypto implementations themselves (new
code, large keys and signatures, many new parsing paths), and ZK circuits (under-constrained
circuits are a common and severe bug class).

Mitigations: executable formal specification of consensus and ledger rules (Cardano already uses
Agda specs; Tesseract should keep its spec machine-checkable); conformance and differential
testing across implementations; continuous fuzzing of every parser and state machine; use of
verified or widely reviewed PQ libraries rather than custom code; circuit-constraint checking;
running the same AI-assisted audit tools ourselves before release; and a bug bounty.

Status: every message a node receives from a peer is decoded by `src/wire.rs`, which is total,
bounded and canonical (SPEC §6a), and `tests/adversarial.rs` runs a bit-flip sweep over every byte
of valid headers, votes, certificates and AURA seals plus a seeded structure-aware fuzzer in CI,
which also runs whatever decodes through the verifier. That found a remote stall (a commitment for
a far-future epoch made every node fold the epoch nonce through every epoch in between), fixed by
bounding how far ahead a commitment and a header may reach (SPEC §7 rule 7.1). Coverage-guided
fuzzing (cargo-fuzz), differential testing against a second implementation and an external audit
are still to do.

### A2. Learned adversarial strategies

Reinforcement learning and search can find good selfish-forging, private-chain, withholding and
timing strategies. The Praos proofs bound the advantage of **any** PPT strategy, so a learned
strategy cannot beat the bound, but it can find the best attack where deployed parameters sit near
the edge of the assumptions: real network delay approaching Δ, honest stake near the threshold,
low participation, or the choice of k and f.

Mitigations: keep safety margins on Δ and stake thresholds; publish an adversarial simulator in the
Tesseract repo and run learned agents against it in CI; monitor chain density, fork rates and
orphan rates in production as early warning.

### A3. Grinding

Grinding means trying many candidate blocks or withholding decisions to bias the epoch nonce
toward a favorable leader schedule. This is a pure computation contest, so GPUs and optimized
search help the **attacker**. Mitigations: Phalanx-style cost per bit of bias (keep), made
quantum-safe per Q5; nonce snapshot earlier in the epoch; fall-back rules when too many intervals
are empty.

### A4. Network-level ML: traffic analysis and targeted DoS

ML on timing and propagation data can link block producers to IP addresses behind relays. In
Praos the leader schedule is private, so an attacker cannot know whom to DoS until the block
appears. That defense depends entirely on the VRF (Q3): once the VRF key falls, leaders are known
in advance and traffic analysis tells the attacker where to aim. Mitigations: PQ VRF; relay
topology and peer-selection hygiene; rate limits; diverse hosting; eclipse-resistant peer
selection (Genesis/Peras-style rules).

### A5. ML-assisted side-channel attacks

Deep-learning side-channel analysis is very effective against power, EM and timing leaks, and
lattice schemes have more leakage surface than Ed25519 (rejection sampling, Gaussian sampling,
NTTs). Phones are the most exposed platform. Mitigations: constant-time implementations; masking
for signing on devices an attacker can get near; hedged/randomized ML-DSA signing; only the
fixed-point FN-DSA signer; keep pool signing keys off general-purpose phones unless they live in
a secure element or TEE; key-usage rate limits; erase key material from memory once it is no
longer needed, so a later memory image, cold-boot read or core dump holds less (done in the
prototype: every secret-holding type zeroes on drop and on KES evolution; see SPEC §12 and
`docs/side-channel-review.md` F3).

### A6. Social engineering and governance manipulation at scale

AI-generated phishing, voice and video impersonation of SPOs and developers, and floods of
plausible governance proposals target people rather than protocols. Mitigations: key ceremonies
and hardware-isolated cold keys; multi-party authorization (threshold PQ signatures where
available, otherwise k-of-n ML-DSA) for protocol upgrades; independent review windows for
governance actions; signed, reproducible node builds.

### A7. Lookahead-aware withholding (a pool's own schedule is not private from itself)

Leader privacy (SPEC, and docs/ouroboros-pq.md §4.6) is a statement about *other* pools: a pool's
`v_i` is secret until it reveals it, so nobody else learns its future slots. It says nothing about
the pool itself. Once the epoch nonce η_e is fixed, a pool holds everything needed to evaluate
its own iVRF outputs for every remaining slot of the epoch — its commitment was fixed before η_e
existed (rule 7.1), and the key material is its own. Own-schedule lookahead is therefore inherent
to epoch-based election, in Praos exactly as here; it is not a leak in the construction.

Cai (ePrint 2025/1428, Cited, checked 2026-12-09) formalises this as the *Lookahead Property* and
gives Lookahead-Aware Mining (LAM): the exact optimal withholding strategy, computed in O(T log T)
by mapping the mining process to weighted interval scheduling on the difference of prefix sums.
His simulations report miners with as little as 5% stake outperforming honest mining, versus >30%
stake required in earlier probabilistic MDP models. Those are simulation results in his model,
not measurements of this prototype.

What this means here, labelled: the Praos-style safety argument bounds the advantage of *any* PPT
strategy (see A2), so lookahead does not break a stated safety claim. The profitability edge at
this prototype's parameters is now measured (issue #65, `netsim mode=lam`, SPEC §8a,
bench/results/lam-withholding.md): a LAM-style adversary that plans withholding segments by
weighted interval scheduling over its own epoch schedule — an expectation-based adaptation of
Cai's mapping, not his exact optimal strategy — finished above its stake at 30% in all three
seeds tried (31.0–34.0%) and at 20% in two of three (19.3–25.2%), and within noise of its stake
at 5% (4.3–6.5%), where Cai's 5% headline is not reproduced in this model. Common prefix at
depth 20 held in every run, so at these parameters the edge is chain quality, not a settlement
break; honest rollbacks roughly double to quadruple. What remains **Gap**: the exact optimal
LAM strategy (Cai's O(T log T) construction on exact arrival processes) is unimplemented, and
no measurement exists at other delays, epoch lengths, or settlement depths.

Mitigations: none adopted. Shorter epochs shrink the lookahead window but raise nonce and
registration churn; per-slot or short-horizon randomness would remove the property at the cost
of the beacon latency the epoch design exists to amortise. The measurement question is now
answered for the default parameters (above); a mitigation decision remains open, and no
parameter has changed.

---

## 6. Hardware: phones, CPUs and GPUs

**Hardware does not add cryptographic security.** The security of a signature, VRF or hash comes
from the hardness of the underlying problem and the key size. Running ML-DSA on a GPU makes it
faster, not harder to break, and a quantum computer is equally happy attacking keys generated on
any device. Hardware choice matters for three other reasons:

1. **Who can participate.** Verification must be cheap enough for phones and modest CPUs, or the
   network centralizes. This argues for ML-DSA-44 or FN-DSA-512 verification on the hot path,
   batch verification, and keeping STARK verification (not proving) on light clients.
2. **Who does heavy work.** GPUs are the right place for STARK proving (PQ VRF, PQ aggregation,
   Midnight proofs), hash-based signature key generation, and Mithril-style certificate building.
   That is a performance role.
3. **Key protection.** Secure elements, TEEs (ARM TrustZone, Apple Secure Enclave) and HSMs protect
   keys from theft and side channels (A5). They do not help against Shor once a public key is
   known.

**A warning on "GPU-based security".** If consensus security were made to depend on GPU work, the
system would become proof-of-work-like: security proportional to the honest share of compute,
dominated by whoever buys the most GPUs or builds ASICs, and exposed to the same grinding
economics as A3. That is a different security model from Ouroboros proof-of-stake and would not
add quantum resistance. Tesseract should keep stake-based security and use hardware for speed.

---

## 7. Migration plan implied by this model

Ordered by deadline, not difficulty.

1. **Now:** hybrid ML-KEM for all key agreement (Q7). Pre-commit PQ keys for pools and governance
   bodies under today's keys (Q1). Start AI-assisted audit and fuzzing of all new code (A1).
2. **Next hard fork:** hybrid Ed25519 + ML-DSA headers and op-certs; hash-based KES (Q1, Q2);
   header size limit raised (`maxBlockHeaderSize`, today 1,100 bytes, ceiling 5,000).
3. **Research track, prototype in Tesseract:** PQ VRF (Q3), PQ-sound anti-grinding sequential
   function (Q5), STARK-based stake aggregation to replace BLS in Mithril (Q4).
4. **Cutoff:** after a published date, only PQ signatures authorize new blocks, certificates and
   spends; history stays verifiable under old rules ("verify old, sign new").
5. **Midnight:** same signature path for AURA/GRANDPA/partner-chain keys (Q6); migrate the ledger
   proof system to a hash-based one (Q4).

### External clocks (Cited, checked 2026-12-09)

The ordering above is this model's own; the deadlines other ecosystems are
working to are external facts, cited here so the ordering can be checked
against them. None of them changes a Tesseract parameter or a tested claim.

- **NIST IR 8547 (final, October 2026)** is the standards clock: quantum-vulnerable
  public-key algorithms are deprecated under NIST standards after 2030 and
  disallowed after 2035. US federal dates sit inside that window — EO 14412 /
  OMB M-26-15 put PQC key establishment by Dec 31, 2030 and PQC signatures by
  Dec 31, 2031 for the most sensitive systems. NSA CNSA 2.0 runs earlier for
  national security systems: new NSS acquisitions are expected to support
  CNSA 2.0 from Jan 1, 2027, with most categories exclusive by 2033; on
  Dec 2, 2026 the NSA advised NSS owners to accelerate the transition.
- **Cardano** is at problem-statement stage: CPS-0030 (quantum-secure
  settlement layer, consensus scope) and CPS-0027 (Plutus scope) each survey
  candidate schemes and carry empty proposed-solutions lists — no scheme is
  selected for Cardano consensus yet, and the KES/VRF replacement question is
  explicitly open in CPS-0030.
- **Midnight** is likewise at problem-statement stage: MPS-0050 (post-quantum
  confidentiality for shielded note delivery — the harvest-now-decrypt-later
  item, accepted November 2026) and MPS-0051 (post-quantum authorization for
  unshielded spending) are open, with further proposals for signatures and
  consensus keys under review.

So the two ecosystems Tesseract's design tracks (Cardano consensus, Midnight
signatures/confidentiality) have published the problem but not a scheme
choice. Tesseract's prototype choices (hash-KES, iVRF, scheme-tagged hybrid
era) are therefore not yet in conflict with any adopted ecosystem direction —
that is a statement about the public record as of the check date, not a
security claim.

### The never-migrate case (Cited, checked 2026-12-09)

Step 4 above sets a cutoff but does not say what happens to funds and pools
whose owners never migrate — that is the open question in §8. Three Cardano
CIP drafts opened 2026-12-07 (Rusch, Wiley, Leathers, Dean; all still open
PRs, status Proposed, no CIP number assigned, no governance decision) are,
as of this check, the most fully worked public answer to that exact
question. They are cited here as a candidate pattern only: nothing in them
is adopted, and nothing here changes a Tesseract parameter or claim.

- **Credential migration (CIPs PR #1346).** Three governance-triggered
  stages. At *Availability*, a hard fork makes PQ credentials available for
  payment, stake and governance use, and a holder can attach a PQ key to an
  existing address or credential — neither value nor identity has to move.
  The Availability fork must implement at least two PQ algorithms from
  different hardness families, named in a companion CIP (the draft answers
  CPS-0027's "more than one scheme?" question and defers the choice itself).
  At the *Governance Cutover* — no sooner than 36 epochs (~6 months) after
  Availability, and only once every Constitutional Committee member holds
  PQ hot and cold credentials and DReps holding at least 0.8 of active
  delegated voting stake (a proposed value, "a starting point for
  discussion") hold PQ credentials — PQ credentials become mandatory for
  governance and legacy addresses stop receiving funds (sending still
  works). At the *Stake Cutover*, set by parameter with at least 36 epochs'
  notice, stake credentials that have not migrated leave the stake
  distribution: no delegation, no further rewards, reward balances still
  withdrawable.
- **Legacy signature retirement (CIPs PR #1347).** The endgame for value
  itself: governance sets a retirement epoch with at least one year of
  notice; at that epoch legacy outputs are rekeyed in place and the owner
  recovers them with a quantum-safe recovery proof (knowledge of a parent
  key above a hardened derivation step). Only value for which no proof can
  ever exist moves to a keyless legacy escrow, released to the reserves in
  installments over five years.
- **Unclaimed property (CIPs PR #1348).** A separate, later hard fork may
  impose a linear storage rent on whatever legacy value remains: the period
  cannot start sooner than 365 epochs (~5 years) after the retirement
  epoch, must be announced at least 73 epochs (~1 year) ahead with no rent
  accruing during the notice year, and runs at least 73 epochs (worked
  example in the draft: recovering 1,000 ADA 20 epochs into a 73-epoch
  period costs ~274 ADA in rent); what is left at the close moves to the
  escrow.

The pattern worth recording for Tesseract's own cutoff design is the
ordering: associate in place first (no forced movement), then cut off
inflows and governance, then staking eligibility, then — years later, and
only by a fresh decision — value itself, with a recovery path that never
fully closes before the final stage. Whether Tesseract adopts any of it is
undecided; the §8 question stays open.

## 7a. Crypto-agility and lattice-margin commitments

Lattice cryptanalysis is an active field. Asymptotic quantum results on module lattices do not
break ML-DSA's parameter sets, but they show the safety margin can move. The right response is
agility, margin and monitoring, not a bigger claim. These commitments are adapted from Kyle's
UMBRA project (`Kshot3000/UMBRA`, `docs/LATTICE_THREAT_MODEL.md` and
`docs/ARCHITECTURE_CRITIQUE.md` §6), and a PR that breaks one of them needs a written reason.

1. **Every signed object names its scheme.** Headers, op-certs and votes carry a `scheme_id` from
   a fixed registry. The id is inside the signed bytes, an unknown id is rejected, and an id's
   meaning is never changed (a new combination gets a new id). The expected id comes only from the
   era schedule, never from a peer, so there is no downgrade negotiation.
2. **Standard parameter sets only.** ML-DSA and SLH-DSA are used at their FIPS 204/205 sets. Any
   non-standard lattice construction (for example the Chipmunk-class vote multisignatures in
   `docs/vote-aggregation.md`) needs a lattice-estimator run under both the classical and the
   quantum sieving cost models, quoted at the minimum of the two, before it is called secure.
3. **A hash-based fallback for every lattice use.** Long-lived identity (cold keys) already uses
   SLH-DSA, block signing uses hash-based KES, leader election uses the hash iVRF, and vote
   certificates use hash-KES votes with ALBA. ML-DSA stays for wallets and transactions, with
   SLH-DSA as the registered fallback scheme id. A lattice break should cost a scheme switch, not
   a redesign.
4. **Hash outputs of at least 256 bits** wherever a commitment must resist Grover search (Q8).
5. **Published numbers are checked.** Every benchmark figure in the docs must trace to a raw file
   in `bench/results/`, and `scripts/check_evidence.py` (run in CI) fails on any mismatch.
6. **Standing watch.** The lattice and hash-based cryptanalysis literature is reviewed at each
   phase gate (each hard-fork-sized milestone), and the outcome is logged below, including "no
   change".

Review log:

- 2026-12-08: Commitments adopted. No known attack changes the security level of ML-DSA-44,
  SLH-DSA-128s or the 256-bit hashes Tesseract uses.

## 8. Open questions

- Which PQ VRF meets a ~10 KB header budget and phone-class verification time?
- Hash-based KES at today's 62 × 36 h periods gives ~1.5 KB signatures (PR #8). Is a per-slot
  one-time key acceptable operationally (persisted `last_signed` state, ~15 s tree build per
  period), or should the top signature be sent once per period?
- What is the bandwidth and storage cost of PQ headers at Cardano's block rate, and does Peras or
  Leios change the budget?
- How do we handle funds and pools whose owners never migrate before the cutoff?

## 9. References

- Babbush, Zalcman, Gidney, et al., *Securing Elliptic Curve Cryptocurrencies against Quantum
  Vulnerabilities: Resource Estimates and Mitigations*, arXiv:2603.28846 (2026).
- NIST FIPS 203 (ML-KEM), FIPS 204 (ML-DSA), FIPS 205 (SLH-DSA); FIPS 206 (FN-DSA) in progress,
  NIST pqc-forum "New plan for FN-DSA" (Sept 2026).
- NIST IR 8547, *Transition to Post-Quantum Cryptography Standards* (final, October 2026);
  NSA CNSA 2.0 transition timeline and Dec 2, 2026 acceleration advisory.
- CPS-0030, *Quantum-secure settlement layer* (Cardano, consensus scope); CPS-0027 (Plutus
  scope) — both problem statements, no scheme selected.
- Rusch, Wiley, Leathers, Dean, *Post-Quantum Credential Migration*,
  *Legacy Signature Retirement*, and *Unclaimed Property for Unrecovered
  Legacy Value* — Cardano CIP drafts, cardano-foundation/CIPs PRs #1346,
  #1347, #1348 (opened 2026-12-07, status Proposed, unassigned numbers).
- Midnight blog, *The Post-Quantum Clock and Midnight's Path* (Dec 2026): MPS-0050 (shielded-note
  PQ confidentiality, accepted Nov 2026) and MPS-0051 (PQ authorization for unshielded spending).
- CIP-0161, Ouroboros Phalanx: anti-grinding via class-group VDFs.
- Cardano post-quantum roadmap (Dec 2026); cardano-foundation/CIPs PR #1341, "CIP-???? |
  ML-DSA-44 KES Leaf for Post Quantum Consensus" (open, triage); CIP-0206 (CIPs PR #1300,
  post-quantum signature verification builtins for Plutus, open).
- Esgin, Ersoy, Kuchta, Loss, Sakzad, Steinfeld, Yang, Zhao, *A New Look at Blockchain Leader
  Election: Simple, Efficient, Sustainable and Post-Quantum*, ePrint 2022/993 (AsiaCCS 2023).
- Cai, *Strategic Mining in Proof-of-Stake with Practical Random Election* (Lookahead-Aware
  Mining), Cryptology ePrint Archive 2025/1428.
- Cardano constitution, Appendix I guardrails MBHS-01 to MBHS-05 (`maxBlockHeaderSize`).
- David, Gaži, Kiayias, Russell, *Ouroboros Praos* (2018); Badertscher et al., *Ouroboros Genesis*
  (2018).
- Esgin et al., *Practical Post-Quantum Few-Time Verifiable Random Function with Applications to
  Algorand* (LB-VRF), FC 2021.
- Midnight documentation: network architecture, consensus and cryptography pages
  (docs.midnight.network).
