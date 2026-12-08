# Ouroboros under a quantum adversary: replacements, hybrid migration, open problems

Status: draft for discussion (2026-12-08). Nothing here has been formally analysed. Sizes are
taken from the cited papers and standards; anything marked **(proposal)** is a Tesseract design
idea that needs a security proof before it is trusted.

## 1. Summary

Every signing and leader-election primitive in Ouroboros Praos, Ouroboros Genesis and Midnight's
node consensus is elliptic-curve based. Shor's algorithm recovers the secret key from any of them,
so a large enough quantum computer breaks all of it at once: it can impersonate any stake pool,
learn private leader schedules, and forge old history that forward security was meant to protect.
Hashes (Blake2b-256) only lose about half their bits to Grover and stay safe.

Proposed replacements, in order of how settled they are:

| Role today | Today | Proposed PQ replacement | Confidence |
|---|---|---|---|
| Pool cold key (signs opcerts) | Ed25519 | ML-DSA-65, or SLH-DSA-128s with opcert moved out of the header | High |
| Hot key with forward security | Sum6KES over Ed25519 | Hash-based KES: XMSS^MT-style tree of WOTS+ one-time keys indexed by slot | Medium-high |
| Leader election and nonce | ECVRF-ED25519 (draft-03) | Hash-based indexed VRF (iVRF, ePrint 2022/993), as in the Tesseract prototype. Fallbacks: LaV, or a slot-indexed one-time-signature VRF **(proposal)** | Medium |
| Votes and certificates (Peras, Leios, Mithril) | BLS12-381 aggregate signatures | Hash-based signatures plus ALBA or STARK aggregation | Low |
| Midnight AURA / GRANDPA / partner-chain | sr25519 / Ed25519 / ECDSA | ML-DSA-44 or FN-DSA-512; aggregated GRANDPA justifications | Medium |

Migration follows "verify old, sign new": a hybrid era where headers carry classical and PQ
credentials and both must verify, then a PQ-only era, with pre-cutoff history pinned by
checkpoints because a quantum adversary can forge it.

## 2. Where Ouroboros depends on elliptic curves

### 2.1 Praos (current Cardano block production)

A stake pool has three key pairs:

- **Cold key (Ed25519).** Identifies the pool (its hash is the pool ID). It signs the
  *operational certificate* (opcert): `(KES vk, counter, start KES period)`. The opcert, including
  its 64-byte cold signature, travels in **every block header**.
- **VRF key (ECVRF-ED25519-SHA512-Elligator2, IETF draft-03).** Each slot the pool evaluates
  the VRF on `(epoch nonce || slot)`. Since Babbage a single evaluation is range-extended into a
  leader value (compared against the stake-weighted threshold `phi_f(sigma)`) and a nonce
  contribution. Leaders put the 80-byte proof and output in the header. VRF outputs from the first
  part of an epoch feed the next epoch nonce. Non-leaders never publish anything, which is what
  keeps the leader schedule private.
- **KES key (Sum6KES over Ed25519).** A binary sum-composition of depth 6 gives 64 periods of
  129,600 slots (36 h), about 90 days in total. Each header is signed with the current period's
  key (448-byte signature) and old period keys are erased. This forward security is what stops an
  attacker who later corrupts a pool from rewriting history it once signed.

Header fields that change size under PQ: issuer vk (32 B), VRF vk (32 B), VRF output and proof
(64 + 80 B), KES signature (448 B), opcert (32 B KES vk + counters + 64 B cold signature). The
header is about 0.9 KB today and the `maxBlockHeaderSize` protocol parameter is 1,100 bytes on
mainnet (verify against current parameters before relying on it).

### 2.2 What a quantum adversary gets

| Primitive | Attack once the public key is known | Consequence |
|---|---|---|
| Cold key | Recover secret, sign an opcert with a higher counter | Take over block production for any pool |
| VRF key | Recover secret | Learn every pool's leader slots (targeted DoS); produce valid proofs for the victim's slots |
| KES leaves | Recover a past period's leaf secret from its vk, which is published in old signatures | Forward security is void: forge old blocks for any pool, so long-range attacks come back |

Everything here needs only public data, so "harvest now, forge later" applies to all of chain
history, not only to future blocks.

### 2.3 Genesis

Genesis adds no keys. It changes chain selection for nodes that are syncing from scratch: prefer
the chain that is denser in a window after the fork point. Its proof assumes that the adversary
cannot sign for honest stake, which relies on KES forward security. Once KES is broken, an
adversary can mint a dense alternative history in honest pools' names, and the density rule no
longer protects a syncing node. **Genesis needs a trusted anchor (checkpoint) for every block
signed before the PQ cutoff.** Larger PQ headers also raise the bandwidth Genesis needs to compare
peers' chains.

### 2.4 Peras, Leios and Mithril

These add voting and certificate layers on top of Praos. Mithril uses BLS12-381 multi-signatures
(stake-based threshold signatures), and the Peras and Leios designs use BLS-style aggregate votes.
Pairings have no PQ drop-in, and no standardized PQ scheme aggregates the way BLS does.

### 2.5 Midnight

Per Midnight's documentation, node consensus is Polkadot-SDK based:

- **AURA** round-robin block authorship, signed with **sr25519**.
- **GRANDPA** finality, votes signed with **Ed25519**; justifications carry a signature from
  over two thirds of the committee.
- **ECDSA** for partner-chain messages (committee handover certificates posted to Cardano).
- Committee selection mixes permissioned validators with registered Cardano SPOs (ratio set by the
  `D` parameter). SPO registration is authorised by the SPO's Cardano cold key, so Midnight
  inherits Cardano's cold-key exposure.
- Libp2p peer identity also uses Ed25519.

Midnight's ledger proof system is curve-based and also not PQ. That is outside consensus and out
of scope here, but it has to be on the same roadmap.

## 3. Existing PQ work this builds on

- **NIST standards.** ML-DSA (FIPS 204), SLH-DSA (FIPS 205), FN-DSA/Falcon (FIPS 206 draft),
  and the stateful hash-based XMSS/LMS (SP 800-208).
- **IOG / IOR 2026 research program.** Lists replacing signatures and key-evolving signatures,
  designing a new PQ VRF for slot leader election (D1.2), an end-to-end security proof and
  prototype of an improved Ouroboros (D2.1, D2.2) and a migration-strategy SIP (D3.1). No dates
  are given.
- **Cardano draft CIPs (open, not adopted).** CIP-1300 proposes ML-DSA and SLH-DSA verification
  builtins in Plutus. CIP-1341 proposes ML-DSA-44 for block-production signatures and estimates
  headers of about 6 KB, which needs a hard fork and a header-size change.
- **iVRF (Esgin et al., ePrint 2022/993).** A hash-based *indexed* VRF: the public key is a
  Merkle root over precomputed per-index values, and evaluation reveals one value with its
  authentication path. It reports about 0.02 ms evaluation and verification and only 32 bytes of
  overhead when paired with a PQ forward-secure signature. It has weaker uniqueness and
  pseudorandomness notions than a full VRF. The Tesseract prototype (PR #1) already uses it.
- **Lattice VRFs (Esgin et al., Monash).** LB-VRF (FC'19): pk about 3.3 KB, proof about 5 KB,
  eval 3.1 ms, verify 1.3 ms, but *few-time*, so unusable for a per-slot VRF. LaV (Crypto'23):
  pk about 6.4 KB, proof about 12 KB, effectively unlimited evaluations. Lattice ring-VRFs built
  on both (ePrint 2026/772).
- **Symmetric-key VRFs from MPC-in-the-head (Li et al., arXiv 2109.02012).** ZKB++ proofs of
  129-644 KB per evaluation. Shows feasibility, too large for headers.
- **Unbiasable VRFs from generic assumptions (Brandt, ePrint 2025/766).** Plausibly PQ, and it
  points out a weakness in the naive VUF-then-hash construction, which matters for section 4.3.
- **Ethereum's PQ work** on hash-based signatures with STARK aggregation, which is the closest
  existing model for replacing BLS votes.

## 4. Proposed replacements

### 4.1 Cold key

The cold key is used rarely (opcerts every 90 days, pool registration), but its signature
travels in every header today. Two options:

- **A. ML-DSA-65** (pk 1,952 B, sig 3,309 B). Simple. Adds about 3.3 KB to every header if the
  opcert stays inline.
- **B. SLH-DSA-SHA2-128s** (pk 32 B, sig 7,856 B), with the opcert taken out of the header
  **(proposal)**: the pool posts its opcert once on chain (a new certificate in a transaction, or
  a gossiped object) and the header carries only `hash(opcert)` (32 B). Its security rests on hash
  functions alone, which suits a long-lived identity key, and the tiny public key keeps pool IDs
  cheap.

Recommendation: **B**. Moving the opcert out of the header is the single biggest header-size win
and is independent of the signature chosen.

### 4.2 KES: hash-based forward-secure signatures

Forward security comes naturally to Merkle signature schemes: one-time keys are used once and
then erased. Proposed construction **(proposal, a profile of XMSS^MT)**:

- One WOTS+ key per slot of the key's lifetime, so leaf index = slot offset. A key is used at most
  once, and only when the pool leads that slot. Unused leaves are erased as their slot passes.
- 90 days = 6.48 M slots, so a 2^23-leaf tree. Using a two-layer hypertree (2^12 x 2^11) keeps
  key generation incremental: only the top tree and the current bottom tree exist at once.
- Leaf secrets come from a forward-secure seed chain (`seed_{i+1} = H(seed_i)` per bottom tree,
  erasing old seeds), so compromising today's state reveals nothing about earlier subtrees.
- Parameters at NIST level 1 (n = 16 B, w = 16): WOTS+ signature 35 x 16 = 560 B, auth paths
  23 x 16 = 368 B, plus one extra WOTS+ signature for the hypertree layer. **Signature about
  1.5 KB, public key 32 B** (one Merkle root, which is what the opcert binds).
- Signing two different headers in the same slot reuses a one-time key and leaks it. The node must
  refuse to sign twice per slot. That is a safety rule, not just a policy, and it doubles as an
  equivocation guard.

The alternative is a 64-leaf Merkle tree of ML-DSA-44 period keys: about 2,420 + 1,312 + 6 x 32
= 3.9 KB per signature and much simpler state, but forward security only at 36-hour granularity
and lattice rather than hash assumptions. Keep it as a fallback.

Hardware: bottom-tree generation is about 2^11 x 35 x 15 (about 1 M) hash calls, which takes
milliseconds on a CPU and well under a second on a phone. Full 2^23 precomputation, if wanted, is
a few billion hashes: GPU-friendly but not needed. Verification is a few hundred hash calls,
cheap everywhere. GPUs speed this up but add no security: the security comes from the hash
function.

### 4.3 VRF: the hard part

Constraints: evaluated privately every slot by every pool (432,000 per epoch), published only by
leaders, must be **unique** (one valid output per input, or pools can grind), and the output must
be unpredictable before the nonce is fixed.

**Primary: iVRF.** Matches the prototype. It is hash-only (fast on phones), its proof is a
Merkle path that can share structure with the KES signature, and it is the smallest known
option. What needs checking for Praos specifically: iVRF's weakened uniqueness and
pseudorandomness must be enough for Praos's leader-election and nonce arguments, and the way
the epoch nonce enters an evaluation (iVRF works over a small, fixed message space per index)
must not let a pool bias the nonce.

**Fallback 1: LaV.** About 12 KB proof plus a 6.4 KB key that can be referenced by hash. Unlimited
evaluations and a published security proof. Cost: 12 KB per header, and lattice verification on
every header.

**Fallback 2: slot-indexed one-time-signature VRF (OTS-VRF) (proposal).** A close relative of
iVRF that takes the full epoch nonce as input, at the cost of a larger proof.

- The pool commits a Merkle root over one WOTS+ key per slot of the key's lifetime, like the KES
  tree but with an *independent* seed.
- To evaluate at slot `s` with nonce `eta`: `pi = WOTS+.Sign(sk_s, eta || s)`, `y = H(pi)`.
  Publish `(pi, auth_path_s)` only if `y` is under the leader threshold.
- WOTS+ signatures are deterministic, and for a fixed public key the hash chains make the
  signature on a given message unique (assuming the hash is collision resistant). Each leaf signs
  exactly one message, so one-time security is enough.
- Proof is about 1-1.5 KB and verification is hash calls only. It runs on phones and parallelises
  on GPUs for the private per-slot evaluation.

Problems that need answers before OTS-VRF can be trusted:

1. **Key-grinding.** Because keys are finite, VRF keys must rotate (today they are long-lived).
   The new root must be committed before the nonce it will be evaluated against is known. The
   rotation lag must be at least the stake-snapshot lag, and this needs a proof.
2. **Unbiasability.** This is a VUF-then-hash construction, the pattern that Brandt (2025/766)
   shows can be weak. Check whether slot-indexing and pre-commitment avoid that issue.
3. **Uniqueness under adversarial keys.** A malicious pool controls its own Merkle tree. The
   verifier must check the WOTS+ public key recomputes to the committed leaf, so one leaf gives one
   output. Formalise this.

### 4.4 Votes and certificates (Peras, Leios, Mithril)

There is no PQ aggregate signature with BLS-like size. Candidates: hash-based votes (the KES
scheme above) combined by **ALBA** (IOG's Approximate Lower Bound Arguments, which prove "enough
stake voted" from a small sample), or a STARK proving that a set of hash-based signatures is
valid. Both have proofs in the tens to hundreds of KB, which is acceptable for certificates and
too much per vote. This is the least settled area.

### 4.5 Midnight

- **AURA authorship:** ML-DSA-44 (2.4 KB sig) or FN-DSA-512 (about 666 B sig, harder to
  implement in constant time, which matters on phones). Recommendation: ML-DSA-44 first, FN-DSA
  later if size is the bottleneck.
- **GRANDPA:** a justification with signatures from two thirds of N validators grows from
  64N B to about 2.4N KB. Options: keep individual signatures for small committees, or aggregate
  with a STARK for large ones.
- **Partner-chain certificates to Cardano:** need PQ verification in Plutus (CIP-1300 builtins)
  and a PQ Cardano cold key, so this depends on 4.1.
- **SPO registration:** switches to the PQ cold key once Cardano has one.
- **Libp2p identity:** ML-DSA peer IDs. Lower priority because peer identity is not
  consensus-critical, but it affects eclipse resistance.

## 5. Size budget (per Praos header)

| Component | Today | Hybrid (classical + PQ) | PQ-only (recommended) |
|---|---|---|---|
| Opcert | ~140 B | ~140 B + 32 B hash | 32 B hash |
| KES signature | 448 B | 448 B + ~1.5 KB | ~1.5 KB |
| VRF proof + output | 144 B | 144 B + ~0.5-1 KB (iVRF path) | ~0.5-1 KB (LaV: ~12 KB) |
| Keys in header | 64 B | replaced by hashes | hashes only |
| **Total (approx.)** | **~0.9 KB** | **~3-3.5 KB (iVRF) / ~14 KB (LaV)** | **~2.5-3 KB / ~13.5 KB** |

The 1,100-byte header limit has to rise in any case. Diffusion delay grows with header size and
Praos's security margin (the `Delta` network bound) depends on it, so header size must be
re-measured against the stake-pool network (see open problem 4). The prototype's current
header (ML-DSA-44 KES and opcerts inline, about 7.1 KB) shows the cost of keeping lattice
signatures in every header; hash-based KES plus opcert-by-hash is how this budget gets to ~3 KB.

## 6. Hybrid migration path

Cardano's hard-fork combinator already supports era transitions, so each phase is an era.

**Phase 0: agility (no PQ yet).** Tag every key, signature and proof in the header and in
certificates with an algorithm identifier. Ship opcert-by-hash (4.1), which shrinks headers today
and frees room for phase 2.

**Phase 1: dual registration.** New certificate types let a pool register a PQ cold key, a PQ VRF
root and PQ KES opcerts *alongside* its classical keys. The two cold keys cross-sign each other
(classical signs PQ and PQ signs classical) so neither can be swapped in alone. Ledger rules
accept both. Leadership still uses only the classical VRF.

**Phase 2: hybrid enforcement.** Headers carry both credentials and **both must verify** (AND
combiner, secure if either scheme is).

- Signatures: both KES signatures over the same header body.
- VRF: leader value = `H("L" || y_classical || y_pq)`, nonce contribution = `H("N" || y_classical
  || y_pq)`. Output is unpredictable if either VRF is, and unique only if both are, which they
  must be anyway. Pools that have not registered PQ keys stop being eligible to lead after a
  published deadline, so their stake has to move or re-register.
- Votes: classical aggregate plus a PQ certificate.

**Phase 3: PQ only ("verify old, sign new").** Classical credentials become optional and then
disappear from new headers. Nodes still verify old blocks under old rules, but because a quantum
adversary can forge pre-cutoff history, syncing nodes trust it only up to a **checkpoint**: a
hash of the cutoff block distributed with node releases and attested by a PQ Mithril-style
certificate. Genesis density then only has to arbitrate post-cutoff history, where PQ KES restores
forward security.

**Trigger.** Phase 2 should be in place before a credible estimate of a cryptographically
relevant quantum computer. Phase 3 may be forced early if one appears, so its era should be
prepared in advance and ready to activate on short notice.

## 7. Open problems

1. **A PQ VRF proven secure inside Praos.** iVRF is small and fast but has weaker properties
   than the VRF Praos was proven with; LaV is a full VRF but 12 KB. Proving Praos with iVRF is
   the critical path, and it overlaps with IOR's D1.2.
2. **Praos proof with rotating VRF keys.** Praos's analysis assumes long-lived VRF keys. Show
   that rotation with a commitment lag does not enable grinding.
3. **PQ aggregate certificates** for Peras, Leios and Mithril that are small enough to gossip.
4. **Network delay.** Re-measure `Delta` with 3-15 KB headers. Pipelining (header first,
   proofs lazily) might help but changes the validation model.
5. **Stateful-key safety.** A node restored from backup could reuse KES or VRF leaves. Needs
   operational tooling (monotonic slot guard, hardware counters) and a recovery path.
6. **Hardware heterogeneity.** Phone-class validators need constant-time ML-DSA and fast hashing.
   Benchmark on ARM (phone SoCs), x86 and GPUs, which the Tesseract prototype is set up to do.
7. **Midnight's proof system and wallet keys.** Out of scope here, but they need a PQ plan too.
8. **AI-assisted attacks.** Machine learning does not break these assumptions. Its realistic role
   is faster side-channel analysis and automated exploitation of implementation bugs. Mitigations
   are constant-time implementations, formal verification of the primitives and fuzzing, not a
   different algorithm.

## 8. References

- Midnight docs, consensus: https://docs.midnight.network/concepts/network-architecture/consensus
- Midnight docs, cryptography: https://docs.midnight.network/concepts/network-architecture/cryptography
- IOG, Cardano Vision 2026 research program: https://www.iog.io/news/cardano-vision-2026-the-research-program-securing-cardano
- Cardano PQ roadmap coverage (CIP-1300, CIP-1341): https://crypto.news/cardano-post-quantum-migration-roadmap/
- Esgin et al., iVRF (ePrint 2022/993): https://eprint.iacr.org/2022/993
- Esgin, LB-VRF and LaV slides: https://lattices-meet-hashes23.epfl.ch/slides/Esgin.pdf
- Esgin et al., LB-VRF (ePrint 2020/1222): https://eprint.iacr.org/2020/1222
- Xu, Esgin, Steinfeld, Lattice-based Ring VRFs (ePrint 2026/772): https://eprint.iacr.org/2026/772
- Brandt, Unbiasable VRFs from Generic Assumptions (ePrint 2025/766): https://eprint.iacr.org/2025/766
- Li et al., Post-Quantum VRF and its Applications (arXiv 2109.02012): https://arxiv.org/pdf/2109.02012
- NIST FIPS 204 (ML-DSA), FIPS 205 (SLH-DSA), SP 800-208 (XMSS/LMS)
- David, Gazi, Kiayias, Russell, Ouroboros Praos (Eurocrypt 2018); Badertscher et al., Ouroboros
  Genesis (CCS 2018)
