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

### 4.2a LMS (RFC 8554) as the alternate vetted route — inventory and mapping (issue #194)

SPEC §12 names the remediation route for the hand-written KES above: "Hash KES is unreviewed
code. WOTS+ and the tree are hand-written. Before production, replace them with a vetted
XMSS/LMS library or get them audited." This section inventories the LMS half — RFC 8554 and
NIST SP 800-208 — and maps it onto the hash KES. The XMSS half is issue #168. The two halves
do not have the same verification story; that is the main finding.

**What LMS is** [Cited]. RFC 8554 (IRTF Informational, April 2019, a CFRG deliverable;
McGrew, Curcio, Fluhrer) specifies LM-OTS, LMS, and HSS. Its own parameter sets are
SHA-256 only, n = m = 32, w in {1, 2, 4, 8}, p = 265/133/67/34 respectively, and tree
heights h in {5, 10, 15, 20, 25} (not every height in between). An LMS public key is the
typecodes, a 16-byte tree identifier, and the Merkle root; the private-key format is an
implementation matter, but it must track the next leaf q and the OTS secret material (or a
secret from which it is derived). HSS is a hierarchy of L = 1..8 levels: each non-bottom
LMS tree signs public keys of successive trees at the next level, and only the bottom tree
signs messages. NIST SP 800-208 (final, October 2020) also approves SHA-256/192,
SHAKE256/256, and SHAKE256/192 families. The 24-byte families have p = 200/101/51/26 for
w = 1/2/4/8; the 32-byte SHAKE family keeps p = 265/133/67/34. SP 800-208 left the added
numeric identifiers TBD; RFC 9858 (October 2025) has since assigned them. SP 800-208's
conformance profile is also narrower than "use a library": approved key and signature
generation belong in hardware cryptographic modules that do not export secret keying
material, while verification has no such hardware requirement.

**Signature size** [Cited — RFC 8554 §5.4.2 requires an LMS signature to be exactly
12 + n·(p+1) + m·h bytes]. SHA-256 sets, n = m = 32:

| LMS set | w | h | leaves per key | sig bytes |
|---|---|---|---|---|
| LMS_SHA256_M32_H5 | 8 | 5 | 32 | 1,292 |
| LMS_SHA256_M32_H10 | 8 | 10 | 1,024 | 1,452 |
| LMS_SHA256_M32_H15 | 8 | 15 | 32,768 | 1,612 |
| LMS_SHA256_M32_H20 | 8 | 20 | 1,048,576 | 1,772 |
| LMS_SHA256_M32_H25 | 8 | 25 | 33,554,432 | 1,932 |
| LMS_SHA256_M32_H10 | 4 | 10 | 1,024 | 2,508 |
| LMS_SHA256_M32_H20 | 4 | 20 | 1,048,576 | 2,828 |

For the SHA-256 sets the full bare-LMS range is 1,292 B (H5/W8) to 9,324 B (H25/W1).
A bare public key is 24 + m = 56 B. These are not HSS sizes: HSS adds a 4-byte level count
to the public key (60 B here) and, in a signature, a 4-byte signed-key count plus one LMS
signature and lower-level public key for each non-bottom level. The implementation's full
hash-KES signature is 1,516 B at mainnet parameters (SPEC §4b; the ~1.5 KB figure in §4.2
is the earlier proposal profile), so bare H10/W8 or H15/W8 is size-comparable but does not
by itself reproduce the two-layer, period-evolving construction. Capacity depends on the
mapping: a sequential LMS tree spends leaves on signatures actually made, whereas
preserving leaf-index-equals-slot-offset for all 129,600 offsets in one KES period needs
h >= 17, hence H20 among the approved heights (1,772 B bare, W8). The repo builds 129,600
real bottom WOTS+ keys and pads the tree to 2^17 leaves with an empty-leaf value
(src/hashkes.rs). The pinned header totals are unchanged (2,280 B HashWots PqOnly, 1,598 B
HashAnchored PqOnly; bench/results/header-sizes.md); no LMS header has been built or
measured here, and §7 item 4 remains the network-delay gate if one is.

**State rule maps onto CheckpointStore — and inherits its residual** [Cited + repo facts].
RFC 8554 §5.4.1 requires q to be incremented, and the incremented value stored in
nonvolatile memory, before a signature is released. That write-ahead rule prevents the
RFC's crash scenario (release, crash before the state update, reboot, reuse); it does not
detect a later restore of an older valid image. The repo has the same boundary: PR #152
measured same-period re-signing after an image-style rollback to an older valid checkpoint,
while issue #158 is specifically the still-unmeasured cross-period rollback case. SP 800-208
states the consequence of OTS reuse and §8 gives the module conformance requirements. The
repo's forger checkpoint record (period, highest signed offset, and the pool's public
KES key history since issue #233) is written atomically before release and corrupt/out-of-range states fail closed (src/hashkes.rs, src/checkpoint.rs), but
a well-formed older state loads as current. A local q has no more rollback evidence than
(period, offset). For the repo's block-forging hash KES the chosen primary defense is now
an external monotonic anchor (src/anchor.rs, issues #219, #233; SPEC §12): signer-scoped
key history plus the current key's high-water outside the restorable image, reserved and
enrolled write-ahead, fail-closed. What remains Gap is everything the reference trait cannot prove — a production
adapter's atomicity/durability/separation, the unanchored vote/AURA/GRANDPA keys, and a
malicious holder of an exportable key (§7 item 5). An LMS signing state would need the
same external anchor around q; none is built here.

**Two structural mismatches** [Cited + Conjectured]:

1. Leaf access. The hash KES indexes bottom leaves by slot offset and refuses an offset at
   or below its high-water mark, which doubles as the honest-node per-slot equivocation
   guard while its state is intact. RFC 8554 signing instead uses the next unused q and
   increments it; it defines no slot binding or skip-to-offset operation. Persistently
   burning leaves up to an offset and having verifiers require q = offset is a conceivable
   custom state policy, not a property or API this inventory establishes for any library.
   Without such a binding, monotonic q prevents OTS reuse (given intact state) but not two
   signatures, from different leaves, for the same slot; a per-slot guard is still needed.
2. Forward security. The hash KES evolves a seed chain at period granularity
   (s_{t+1} = H(s_t)); the in-object old chain value is zeroized on evolution and drop,
   though compiler/allocator copies and any caller-retained master seed are outside that
   guarantee. LMS/HSS has no native period, seed chain, or erasure rule. The structural
   analogue is not "one HSS level per period" — levels are hierarchy depth (at most eight)
   — but a two-level HSS whose top tree signs successive bottom-tree instances. RFC 8554
   regenerates a lower tree on exhaustion and requires independently generated key pairs;
   retiring and erasing one early at each period boundary, binding it to that period, and
   proving the resulting forward-security and anchored-verification behaviour would be new
   protocol design. A slot-bound H20 bottom tree has 1,048,576 LM-OTS keys against the
   repo's 129,600 real bottom keys (whose tree build is documented at ~15 s on one 2.3 GHz
   server core and ~65 s on a small shared VM); no LMS keygen time is measured here. Issue
   #159 / rule 7.1 is about per-epoch iVRF commitment rotation, not KES forward security,
   so it supplies no evidence for this mapping.

Also a hash and parameter substitution: the repo's WOTS+ is BLAKE2b truncated to n = 16,
w = 16 (src/wots.rs); approved LMS uses SHA-256 or SHAKE256 at n = 32/24, w <= 8, with
different encodings, domain separation, checksum, and security bounds. That stays within
hash-based assumptions, but it is not a drop-in hash swap and no equivalent security level
is claimed here.

**Implementation inventory** [Cited; status as published by the project or validator.
CAVP/CMVP validation, an external code audit, and formal verification are different kinds
of evidence and are not conflated below]:

| Implementation | Language | Verification status as published |
|---|---|---|
| Cisco hash-sigs | C | RFC authors' implementation, linked by RFC 8554; no external audit or formal-verification claim found |
| Trail of Bits LMS (Rust + Go, 2024) | Rust, Go | "engineered and reviewed by several of our cryptographers"; the Go README says it has not been externally audited; the Rust work was integrated into RustCrypto as `lms-signature` (no_std, no heap allocations) |
| OpenSSL `EVP_SIGNATURE-LMS` | C | verification only; disabled by default at compile time; docs say LMS is for older deployments and new deployments should use ML-DSA or SLH-DSA |
| Bouncy Castle FIPS Java API | Java | CMVP certificate 4943 lists LMS SigVer among approved algorithms — externally validated verification, not LMS signing in that certificate |
| wolfCrypt | C | native LMS/HSS; the vendor reports CAVP certificate A8437 for LMS/LM-OTS verification, with the PQC FIPS 140-3 module validation still in process |
| Botan | C++ | HSS-LMS signing and verification, with the application responsible for persisting updated private-key state; no LMS-specific external audit or formal verification found |
| liboqs | C | LMS off by default; key/signature generation additionally gated behind a hazardous-experimental option the project discourages; prototyping library |
| Fraunhofer-AISEC hbs-lms-rust | Rust | RFC 8554 implementation, binary-compatible with hash-sigs, no_std; no external audit found |
| Rambus SHSlib | — | commercial bare-metal LMS/XMSS library; no public audit or formal-verification evidence found |
| formally verified LMS | — | none found in this inventory (Gap) |

This is a notable-implementations inventory, not proof that no other audited LMS exists.
The closest formal chain found is ePrint 2026/134 (Barbosa, Dupressoir, Fernandes, Hülsing,
Meijers, Strub, "Completing the Chain"), whose authors present it as the first formally
verified hash-based-signature implementation linked to a machine-checked security proof:
Jasmin reference implementations of XMSS and XMSS^MT for AMD64, EasyCrypt specifications
transcribed from RFC 8391, and adherence proofs for both — but the machine-checked
refinement to the CRYPTO'23 abstract security specification is stated for XMSS, not
XMSS^MT, and neither result covers LMS or Tesseract's profile (issue #168).

**Verdict** [Gap stays Gap]. The LMS route does not close SPEC §12 by itself. Externally
validated LMS *verification* exists, so "no externally audited or validated LMS" would be
false; what this inventory did not find is a formally verified or externally code-audited
signing library that supplies Tesseract's slot binding, period evolution and erasure,
anchored split verification, and rollback handling. SP 800-208-conformant signing would
additionally point at non-exporting hardware, a deployment decision no packet has made.
Size alone does not rule LMS out, and its write-ahead state rule maps onto the existing
checkpoint discipline, but the period/forward-security layer would remain new, unreviewed
design around the library. Comparatively, the repo's KES is already "a two-layer profile of
XMSS^MT" (src/hashkes.rs), while the verified XMSS/XMSS^MT artefacts still need the #168
profile mapping before any coverage claim. No adoption proposed; no code changed.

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
   output. Formalise this. **Label: Gap.** As stated above, the uniqueness claim rests on WOTS+
   determinism for a fixed, honestly generated key — deriving VRF uniqueness from signature
   uniqueness is exactly the pattern a 2026 analysis reports broken for X-VRF (ESORICS 2022)
   under adversarial keys. Until an adversarial-key argument exists, OTS-VRF's uniqueness is a
   Gap, not a property (see also the construction table in 4.6).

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

### 4.6 The iVRF argument in the Praos setting (assumption map)

The iVRF paper (Esgin et al., ePrint 2022/993) proves its properties for Algorand-style
election: a per-round seed that is assumed truly random, and a stake distribution that is
fixed for the round. Tesseract runs the construction inside Praos instead — dynamic stake,
a chain-derived epoch nonce, semi-synchronous delivery. This section lists the assumptions
the Algorand-setting argument relies on and labels each one for the Praos setting, exactly
one label per assumption:

- **Cited** — proved in the paper (or another cited source) under conditions that carry
  over as stated.
- **Proven** — argued in this repo, in the whitepaper's section 4.2/4.3 lemmas; the
  random-oracle results there are classical ROM, as labelled.
- **Gap** — neither the paper nor this repo backs it yet. Do not quote a Gap as a property.

1. **Uniqueness under adversarial keys — Proven.** The paper's Theorem 5.1 gives
   computational full uniqueness from collision resistance, for an adversarially generated
   public key (Cited). Whitepaper Lemma 1 redoes the proof for Tesseract's exact encoding
   (fixed path length, index bits choose the direction at each level, domain-separated leaf
   and node tags), so for each commitment and slot index there is at most one openable
   value, hence at most one leader/nonce output pair per pool per slot.
2. **Pseudorandomness for honestly generated keys — Cited.** Theorem 5.2 of the paper,
   from PRG and PRF security. The Praos setting changes nothing for an honest pool: it
   derives its per-slot values from a secret seed exactly as the paper's key generation
   prescribes, and its outputs are indistinguishable from random to anyone who has not
   seen the revealed values.
3. **Unpredictability under adversarial keys — Proven (classical ROM).** Praos's ideal VRF
   functionality guarantees leader outputs that are unpredictable even when the adversary
   generates its own keys; the paper does *not* prove this for the iVRF (its
   pseudorandomness is honest-key only, assumption 2). Tesseract's substitute is the
   timing rules: the commitment is fixed before the epoch nonce exists (rule 7.1), the
   stake — hence every pool's leader threshold — is fixed before any input to that nonce
   exists (rule 7.0), and the nonce is hashed into the output. Whitepaper Lemma 2 makes
   this precise: up to an error of (2q^2 + q)/2^256, each adversarial pool's leader events
   are independent coins with the honest probability. This is proven only in the classical
   random-oracle model.
4. **Assumption 3 against a quantum adversary — Gap.** Lemma 2 is a classical ROM
   argument. No QROM version of it exists in the paper or in this repo, and there is no
   standard-model proof of adversarial-key pseudorandomness for the iVRF either. A quantum
   adversary's oracle queries change the error terms at minimum; the bound has not been
   redone.
5. **A truly random per-round seed — Gap.** The Algorand setting assumes the seed is
   truly random. Praos derives the epoch nonce from the chain itself, and the adversary
   can bias it by choosing which of its pre-cutoff blocks to publish (Praos models this as
   a resettable leaky beacon). Lemma 2 applies to each candidate nonce separately, but the
   counting bound on how many distinct nonces the adversary can induce — Praos's
   Corollary 3 — has not been redone with the iVRF's output definition. CPS-0021 (Cited,
   for ECVRF-based Praos) quantifies nonce-grinding feasibility as escalating beyond a
   ~20% adversarial stake threshold; whether that quantification carries over to the iVRF
   is part of this Gap. The iVRF adversary's per-slot options are fixed by its commitment,
   so its only lever is publish-or-withhold, as in Praos — but "same lever" is an
   observation, not the redone bound.
   Inventory of the inputs a redone bound would need (issue #154 — records the inputs,
   claims no bound, changes no code or parameter). The classical inputs already cited in
   this repo are not just a resample number. Whitepaper section 6.1 (Cited; its Theorem 8
   is Theorem 9 in the Praos manuscript numbering) carries the epoch length `R`, lifetime
   `L`, active-slot coefficient `f`, delay `Delta`, persistence parameter `k`, honest stake
   fraction `alpha_H`, margin `epsilon`, maximum stake shift `sigma` over `R` slots, and a
   resettable leaky beacon with leakage/reset parameters `tau` and `r`; Corollary 3 there
   sets `r ~= 8tkq/(1+epsilon)` for `t` adversarial parties making `q` queries per slot.
   The whitepaper does not identify that `q` with the number of VRF outputs, and Lemma 2
   reuses `q` for an adversary's random-oracle queries in its one-epoch game, so a redone
   proof must first recover Praos's exact query model and relate the two budgets and error
   terms rather than treating iVRF uniqueness as a query bound. CPS-0021 (Cited above for
   ECVRF-based Praos) quantifies grinding feasibility as escalating beyond a ~20%
   adversarial-stake threshold. Gaži, Quader & Russell, "Taming Iterative Grinding Attacks
   on Blockchain Beacons" (ePrint 2025/1974, ASIACRYPT 2025; Cited) is a different route:
   a grindable beacon is described by seed-indexed grinding-option and failure
   distributions, summarized under a uniform seed by natural grinding capacity and failure
   rate. Its Praos instantiation assumes ideal private sortition, models honest and
   adversarial leader counts per slot as independent Poisson variables in a characteristic
   string, counts length-competitive option sequences (including which of several eligible
   leaders makes a block), takes the beacon from the first two thirds of the longest chain
   seen at the epoch's end, and defines failure through chain-growth, common-prefix and
   chain-quality events. It reports Cardano-Praos beacon security up to about 12%
   adversarial stake without bounding grinding computation, and about 15% under an added
   chain-density assumption supported there by Cardano data. Neither figure transfers to
   Tesseract without the mapping below. Measured in this repo: the netsim grinding adversary
   (`mode=grind`, SPEC section 8a) prices each block it leads before the cutoff and at 30%
   stake dropped 36 blocks, finishing at 29.1%: one greedy strategy at one stake level, not
   a bound and not a count of the candidate chains or nonces available to it.
   Counterpart of each counted object in this repo, or Gap: (i) Parties, outputs and queries
   — on one branch the first commitment for a pool and epoch wins, and assumption 1
   (Proven) pins at most one efficiently openable value, hence one leader/nonce pair, per
   commitment and slot index; `src/ivrf.rs` `verify` enforces the fixed path length and
   Merkle membership. That does not by itself define Praos's `t`: the proof must map
   adversarial parties to pools, stake, duplicate commitments, adaptive corruption and
   branch-local commitment sets, and must separately bound hash/oracle work spent evaluating
   candidate accumulators and schedules. Gap. (ii) Leader/nonce separation — the outputs use
   distinct domain tags over the same commitment, revealed value, epoch nonce and index, and
   assumption 7 labels their independence Proven in the ROM. Independence does not hide an
   adversarial pool's own nonce output from that pool once the current nonce is known, nor
   prove the joint distribution of eligibility, honest contributions and candidate
   accumulators in the chain game. (iii) Candidate chains and the resample lever — SPEC
   section 8 folds each valid pre-cutoff block's `y_nonce`, in branch order, into `acc`, then
   folds `acc` with the current nonce at the boundary. "Publish-or-withhold" is therefore
   shorthand, not the counted set: forks and parents, release timing, equivocation, which
   eligible adversarial pool supplies a slot, honest blocks already seen, the same-slot
   tie-break, the `k` rollback limit and any retained Peras boost, Genesis or finality path
   can all change which accumulator a node adopts. The code's nonce is branch-local ledger
   state finalized when that branch advances an epoch; it names no single longest-chain
   strike time. Counting distinct adoptable `eta_e` values, or proving an option-sequence
   abstraction covers them, stays Gap; whitepaper section 6.3 item 1 records only the
   expectation that Praos's argument adapts — Conjectured. (iv) Per-epoch rotation — honest
   generation derives a fresh tree from `seed_e = H("ivrf/epoch-seed", master, e)`, but the
   ledger accepts an arbitrary 32-byte commitment, first on its branch, subject to rule
   7.1's slot deadline and four-epoch horizon. A slot margin of `3k/f` is not by itself
   deterministic settlement deeper than `k` blocks (assumption 8 inventory), and missed or
   rolled-back honest registrations change the registered honest stake that can actually
   lead. Registration, corruption and long-lived-key model-fit are assumption 9 / open
   problem 2. Gap. (v) Stake and `sigma` — rule 7.0's direct-ledger snapshot fixes the
   thresholds used for an epoch from entries before the preceding epoch, but stake events
   are not yet chain data, and a snapshot does not supply Praos's bound on stake shift over
   `R` slots or prove its honest-stake condition for registered, online pools. Assumption 8
   is a dependency. Gap. (vi) Chain parameters — both presets use `f = 1/20` and a nonce
   cutoff at two thirds of the epoch, and the code carries epoch length and `k`; `L`,
   `epsilon`, `tau`, the failure event and error budget are proof parameters, not code
   constants, while `Delta` must be re-measured for the header and network actually modelled
   (open problem 4). Naming the same letters is not a parameter mapping. (vii) Iterated-
   beacon fit — Tesseract has not been shown to induce the paper's ideal-sortition/Poisson
   characteristic strings from a 256-bit chain-derived nonce and adversarial commitments,
   its selection layers have not been reduced to that longest-chain strike rule, and no
   Tesseract density assumption or data replaces the Cardano one. Which steps use only
   uniqueness, privacy and output independence, and which need stronger ECVRF or ideal-VRF
   properties, has not been mapped. Gap.
   What a redone bound would still need, beyond the behaviour rules 7.0/7.1 enforce on a
   branch: a precise adversary, query, corruption, network and chain-selection model; the
   candidate-nonce or grinding-capacity counting argument for the exact iVRF and accumulator
   encodings, with its failure probability; settlement/common-prefix and branch-alternative
   arguments connecting slot deadlines to the beacon; assumptions 8 and 9; and composition
   over epochs without assuming each chain-derived nonce is uniform or independent. Lemma 2
   is classical ROM and fixes commitments and thresholds before an independently sampled
   nonce, so applying it candidate by candidate is itself part of that composition, not a
   discharged step. A quantum version additionally needs the QROM Lemma 2 (assumption 4), a
   quantum query budget for candidate evaluation, and quantum composition; the classical
   `r` and the ePrint figures do not supply those. No composition claim; Conjecture 9
   unchanged; this assumption stays Gap.
6. **Leader privacy for honest pools — Proven (ROM).** In the random-oracle model an
   honest pool's unrevealed values are uniform and independent of everything the adversary
   has seen (whitepaper section 4.3, note to Lemma 2), so honest leaders stay hidden until
   they publish — the property Praos's adaptive-corruption argument uses. The
   standard-model analogue is assumption 2 (Cited).
7. **Independent leader and nonce outputs — Proven (ROM).** The two outputs are oracle
   answers on domain-separated inputs (SPEC section 5), hence independent, as with Praos's
   range-extended VRF. This independence is a random-oracle statement; it is not proven
   separately in the standard model.
8. **Stake fixed over the election period — Gap.** Algorand's rounds take the stake
   distribution as given for the round. Praos answers dynamic stake with a snapshot rule;
   Tesseract implements it as rule 7.0, enforced and pinned by tests (PRs #14, #28). What
   is missing is the proof that the snapshot plus the stability window deliver Lemma 2's
   "commitments and thresholds fixed before the beacon" condition on *every* chain an
   honest node might adopt, including across rollbacks of up to k blocks. Implemented and
   tested is not proven to fit the model.
   Inventory of that missing proof (issue #155 — records the obligations, claims no bound,
   changes no code or parameter). For `e >= 2`, let `B` be the first slot of epoch `e - 1`.
   Rule 7.0's `stake_for` includes genesis entries and `stake_log` entries with slot `< B`,
   then returns the pool stake and total from which the leader threshold is derived; epochs
   0 and 1 use genesis. `η_e` accumulates valid blocks from the first `nonce_cutoff` slots of
   epoch `e - 1` (SPEC §8). Rule 7.1 accepts a non-genesis commitment for `e` only in a block
   at slot `s` with `s + stability_window <= B`, and the first commitment on a branch wins.
   Both parameter presets set the window to `3k/f` (129,600 slots mainnet-like, 1,200 small),
   but that slot margin is not by itself a deterministic block-depth fact: `src/params.rs`
   states the Praos expectation that it contains at least `k` blocks with overwhelming
   probability. A proof must supply the chain-growth/common-prefix event and its failure
   probability rather than treating slots as blocks.
   Two implementation boundaries also belong in the inventory. Stake events are not yet
   chain data: block `Registration`s carry only iVRF commitments, operational certificates
   and KES anchors, while `register_pool` and `set_stake` mutate a `Ledger` directly. The
   snapshot tests therefore pin cutoff arithmetic on a directly mutated ledger, not an
   authenticated, ordered, branch-local stake history or its rollback. And adoption is not
   only the online longest-chain rule: `add`/`adopt_heaviest` select by length plus any
   recorded Peras boosts, subject to the finalized block and `k` (with the narrow same-slot,
   same-parent leader-output tie-break in `add`); `adopt_genesis` applies the density rule
   subject to `k`; `finalize` can switch to the longest stored chain through a finalized
   descendant whatever the rollback depth. The proof must state which layers its model
   includes and cover every retained path.
   Chain cases: (i) no rollback — three rule 7.0 tests
   (`stake_changes_only_count_from_a_later_snapshot`,
   `late_registration_waits_for_the_snapshot`,
   `emptied_pool_stops_leading_after_the_snapshot`) pin the direct-ledger snapshot behaviour,
   and `commitment_must_settle_before_the_nonce_forms` pins rule 7.1's deadline boundary.
   Lemma 2, however, fixes commitments and thresholds before a nonce sampled independently
   of the adversary's view; ordering them before epoch `e - 1` blocks does not by itself map
   the chain-derived beacon, information already determined by earlier nonces and the
   adversary's own keys, or candidate nonces into that game. Gap. (ii) rollback crossing the
   snapshot — `refuses_rollback_deeper_than_k` and
   `fork_within_k_still_validates_and_switches_after_pruning` pin generic online rollback and
   pruning behaviour, but neither contains a stake event or crosses `B`, and current blocks
   cannot carry the missing event. Snapshot invariance cannot be inferred from `k` alone:
   `k` counts blocks, the margin counts slots, chains can be sparse, and finality can
   override `k`. The proof must show the relevant prefix is settled before beacon inputs
   under its stated assumptions, or bound the alternatives still adoptable. Gap.
   (iii) rollback crossing the commitment window —
   `commitment_carried_in_a_block_counts_only_on_that_branch` pins branch locality, while the
   netsim `late` test pins a sharper limit: an on-time commitment on a private fork is
   abandoned after the landing deadline, re-submitted, never lands again, and yields no valid
   blocks for that pool in the target epoch. (The separate `miss` test never submits one.)
   Thus rule 7.1's deadline does not guarantee inclusion or settlement of a particular
   registration; safety and liveness obligations must be separated, including which
   commitment sets remain adoptable after beacon information appears. Gap. (iv) competing
   branches — parent-state validation means an adopted branch is checked with that branch's
   own commitments and `stake_for` result by construction, and tests pin the named selection,
   boost, density, finality and pruning behaviours in isolation. No test has two branches
   with different stake snapshots for the same epoch. The missing step is not which snapshot
   function validation calls; it is whether selection can choose among branch-local
   `(commitments, thresholds, η_e)` tuples after beacon information, and whether that set is
   settled or bounded in the model. Gap.
   Discharged as behaviour: direct-ledger cutoff arithmetic, the commitment deadline and
   branch locality, parent-state validation, and the isolated selection/pruning rules above.
   Not discharged: an on-chain stake transition, chain growth/common prefix, a bound on
   adoptable branch alternatives, composition with any retained Peras/Genesis/finality path,
   and the mapping into Lemma 2. Dependencies on the other §4.6 Gaps, noted not merged: the
   QROM version of Lemma 2 (assumption 4), the candidate-nonce counting bound (assumption 5,
   issue #154), and rule 7.1 rotation / long-lived keys (assumption 9). No composition claim;
   Conjecture 9 unchanged; this assumption stays Gap.
9. **Long-lived VRF keys — Gap.** Both the paper's setting and Praos's analysis assume
   long-lived VRF keys registered with the stake. Tesseract instead registers a fresh
   commitment per pool per epoch (rule 7.1; registrations carried in blocks, PR #23;
   re-submission after rollback modelled, PR #26). That the registration schedule fits
   Praos's dynamic-stake model is unproven — this is open problem 2 below and item 2 of
   the whitepaper's section 6.3. (A missed registration costing the pool its epoch is an
   operational fact, pinned by a simulator test in PR #52 — not a security proof.)

Semi-synchronous delivery (the Delta bound) is *not* an assumption of the VRF argument
itself: it enters Praos's consensus analysis, and its dependence on header size is open
problem 4 below.

**Net:** of the nine assumptions, four are Gap (4, 5, 8, 9). The composition "Praos with
the iVRF" remains a conjecture (whitepaper Conjecture 9), not a theorem, until they close.

**Which object each construction's uniqueness derives from.** A 2026 analysis reports
X-VRF (ESORICS 2022) broken because it derives VRF uniqueness from signature uniqueness;
the recommended shape is uniqueness from a commitment over the secret, which is the
primary construction's shape. Per construction:

| Construction | Uniqueness derives from | Label |
|---|---|---|
| iVRF (primary, 4.3) | the Merkle commitment binding each per-slot value (collision resistance), adversarial keys covered | Proven (assumption 1) |
| LaV (fallback 1) | its own published lattice-VRF proof | Cited |
| OTS-VRF (fallback 2) | WOTS+ signature determinism for a fixed, honestly generated key | Gap — adversarial-key case open (4.3, problem 3) |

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
   the critical path, and it overlaps with IOR's D1.2. The assumption-by-assumption map is
   written down in 4.6: nine assumptions, four still Gap.
2. **Praos proof with rotating VRF keys.** Praos's analysis assumes long-lived VRF keys. Show
   that rotation with a commitment lag does not enable grinding.
3. **PQ aggregate certificates** for Peras, Leios and Mithril that are small enough to gossip.
4. **Network delay.** Re-measure `Delta` with 3-15 KB headers. Pipelining (header first,
   proofs lazily) might help but changes the validation model.
5. **Stateful-key safety.** A node restored from backup could reuse KES or VRF leaves. The
   block-forging hash KES now has the chosen primary defense in the reference code — an
   external monotonic anchor (signer-scoped key history plus (period, offset) high-water
   outside the restorable image, write-ahead reservation and successor enrollment,
   fail-closed; src/anchor.rs, issues #219, #233, SPEC §12) — measured against an in-memory model
   adapter only. Still Gap: a production adapter (separate signer, TPM/HSM counter,
   append-only witness) proven atomic, durable, and outside the image; lost-anchor recovery
   history and the C ABI's per-key callback; anchoring the vote/AURA/GRANDPA keys and any
   VRF leaf state; and non-exportable keys or
   signing-through-the-anchor against a malicious key holder.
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
- RFC 8554, Leighton-Micali Hash-Based Signatures (IRTF Informational, April 2019):
  https://www.rfc-editor.org/info/rfc8554
- NIST SP 800-208, Recommendation for Stateful Hash-Based Signature Schemes (final,
  October 2020): https://nvlpubs.nist.gov/nistpubs/SpecialPublications/NIST.SP.800-208.pdf
- Barbosa, Dupressoir, Fernandes, Hülsing, Meijers, Strub, Completing the Chain: Verified
  Implementations of Hash-Based Signatures and Their Security (ePrint 2026/134):
  https://eprint.iacr.org/2026/134
- Trail of Bits, Announcing two new LMS libraries (April 2024):
  https://blog.trailofbits.com/2024/04/26/announcing-two-new-lms-libraries/
- RustCrypto `lms-signature` crate: https://crates.io/crates/lms-signature
- OpenSSL `EVP_SIGNATURE-LMS(7)`: https://docs.openssl.org/master/man7/EVP_SIGNATURE-LMS/
- Fraunhofer-AISEC hbs-lms-rust: https://github.com/Fraunhofer-AISEC/hbs-lms-rust
- RFC 9858, Additional Parameter Sets for HSS/LMS Hash-Based Signatures:
  https://www.rfc-editor.org/rfc/inline-errata/rfc9858.html
- Cisco hash-sigs: https://github.com/cisco/hash-sigs
- NIST CMVP certificate 4943 (BC-FJA):
  https://csrc.nist.gov/projects/cryptographic-module-validation-program/certificate/4943
- wolfSSL, wolfCrypt post-quantum CAVP certificate A8437:
  https://www.wolfssl.com/wolfcrypt-is-quantum-safe-and-has-a-fips-140-3-cavp-cert/
- Botan public-key cryptography (HSS-LMS):
  https://botan.randombit.net/handbook/api_ref/pubkey.html
- liboqs configuration (stateful signatures):
  https://raw.githubusercontent.com/open-quantum-safe/liboqs/main/CONFIGURE.md
- Rambus quantum-safe cryptography (SHSlib):
  https://www.rambus.com/security/quantum-safe-cryptography/
- David, Gazi, Kiayias, Russell, Ouroboros Praos (Eurocrypt 2018); Badertscher et al., Ouroboros
  Genesis (CCS 2018)
- Gaži, Quader, Russell, Taming Iterative Grinding Attacks on Blockchain Beacons
  (ePrint 2025/1974; ASIACRYPT 2025): https://eprint.iacr.org/2025/1974
