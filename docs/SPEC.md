# Tesseract protocol specification (draft 0.1)

This draft describes a post-quantum variant of Ouroboros Praos. Section numbers
are referenced from the code.

## 1. Goals and threat model

- **Adversary.** Controls less than half of the active stake, controls message
  delays up to the network bound, and has a cryptographically relevant quantum
  computer. It can run Shor's algorithm (breaking discrete log and factoring)
  and Grover's algorithm (quadratic speedup on search).
- **Goal.** Praos's guarantees (common prefix, chain growth, chain quality)
  must hold against this adversary. With the default parameters every
  cryptographic assumption is a hash function property. The optional ML-DSA-44
  KES (§4) adds the hardness of Module-LWE/SIS.
- **Not in scope yet.** Transaction signatures, addresses, and smart-contract
  primitives. Those belong to the ledger layer (see CIP-0206, post-quantum
  signature builtins for Plutus, CIPs PR #1300). Consensus is the harder and more urgent part, because a quantum
  attacker who can forge leader proofs or block signatures can rewrite history.

## 2. Primitives

| Name | Instantiation | Security |
|---|---|---|
| `H(tag, parts…)` | Blake2b-256 with length-prefixed parts and a domain tag | 128-bit post-quantum preimage resistance |
| Signature | ML-DSA-44 (FIPS 204), hedged signing, context string `tesseract/kes` (block signing) | NIST category 2 |
| Merkle tree | binary, `H("…/merkle/node", l, r)`, padded with `H("…/merkle/empty")` | collision resistance of H |
| Hash KES (§4b, default) | WOTS+ and Merkle trees with n = 16-byte tweakable hashes | NIST category 1, as SLH-DSA-128 |
| Cold-key signature | SLH-DSA-SHA2-128s (FIPS 205), hedged, context `tesseract/opcert` | NIST category 1, hash functions only |

The optional ML-DSA-44 KES matches the draft CIP in Cardano's CIPs PR #1341
("ML-DSA-44 KES Leaf", not yet numbered) and the benchmark recommendation in
`docs/signature-choice.md`. Cold keys use
SLH-DSA-128s: its 7,856-byte signatures and ~0.3 s signing are fine for a
certificate registered on chain a few times a year, and never appear in a
header. It relies on nothing but hash functions and has a 32-byte public key.

## 3. Keys

Each stake pool holds:

1. **Cold key** `(cvk, csk)`: SLH-DSA-SHA2-128s, kept offline. Pool id = `H("pool-id", cvk)`.
   `cvk` is registered on chain with the pool.
2. **KES key**: valid for `T = 64` periods of `slots_per_kes_period` slots.
3. **iVRF master seed**: 32 random bytes, from which one iVRF key per epoch is derived.
4. **Operational certificate** `OC = (kes_pk, counter, start_period, σ_cold)`
   where `σ_cold` is an SLH-DSA signature by `csk` over the first three fields.
   The OC is **registered on chain**, not carried in headers (see §7a).

## 4. Key-evolving signatures (`src/kes.rs`)

- Chain seeds: `s_0 = H("kes/chain0", seed)`, `s_{t+1} = H("kes/next", s_t)`.
- Period `t` key pair: `ML-DSA.KeyGen(H("kes/leaf-seed", s_t))`.
- Public key: Merkle root over `H("kes/vk", vk_t)` for `t = 0 … T-1`.
- Signature for period `t`: `(t, vk_t, ML-DSA.Sign(sk_t, m), path_t)`, 3,929 bytes.
- Verify: path length equals `log2 T`, `vk_t` is leaf `t`, and ML-DSA verifies.
- **Forward security.** Evolving replaces `s_t` with `s_{t+1}` and erases `s_t`.
  Recovering an earlier key requires inverting H. The key-generation `seed`
  must be erased too once `s_0` is derived, since it regenerates every period. A production version must
  zeroize the old seed and keep the key in protected memory.

## 4b. Hash-based KES (`src/hashkes.rs`, the default)

A profile of XMSS^MT (NIST SP 800-208) with two layers, following
`docs/ouroboros-pq.md`. n = 16 bytes, Winternitz w = 16, so 35 chains per WOTS+
signature, the same security setting as SLH-DSA-128.

- `pub_seed` and the chain seeds `s_t` are derived from the key seed as in §4.
- **Top layer:** one WOTS+ key per period `t`, secret from `H(s_t, "top")`. The
  top tree is the Merkle tree over these keys. KES public key =
  `H("hkes/pk", pub_seed, top_root)`.
- **Bottom layer, per period:** one WOTS+ key per slot of the period, secret
  from `H(s_t, "bottom")`. The top key `t` signs the bottom tree's root once.
- **Signature** for slot offset `j` of period `t`: `(t, j, pub_seed, WOTS+ sig on
  H(header), bottom path, top WOTS+ sig on the bottom root, top path)`. At
  mainnet parameters: 4 + 4 + 16 + 560 + 17·16 + 560 + 6·16, plus one length
  byte for each of the four lists, = **1,516 bytes**.
- **Verify:** recompute the bottom leaf from the WOTS+ signature, climb to the
  bottom root, recompute top leaf `t` from the top signature, climb to the top
  root, compare with the KES public key. That is at most ~1,100 hash calls (~0.1 ms).
- **One-time keys.** Each WOTS+ key may sign only once. The signer refuses to sign
  a slot offset at or below one it already signed in that period. Signing two
  headers for one slot (equivocation) would let others forge a third header for
  that slot, so honest nodes must persist `last_signed` across restarts.
- **Forward security** is per period, as in Cardano. Evolving erases `s_t` and
  the period's bottom tree secrets.
- **Cost.** Building a period's bottom tree is ~2^17 × 525 hash calls, about
  15 s on one server core. That's negligible once per 36 hours, but it must be
  built **before** the period starts so the first slot isn't missed.
  (The prototype builds it lazily.)

ML-DSA-44 KES (§4) stays available through `Params::kes_scheme`, for a chain that
prefers a standardised signature over hand-built hash-tree code.

## 5. Leader election with an indexed VRF (`src/ivrf.rs`)

Praos needs a function that only the pool can evaluate, that has exactly one
valid output per slot, and that anyone can verify afterwards. An ECVRF provides
that, but Shor breaks it. Lattice VRFs exist but are large and young. Tesseract
uses the **indexed VRF** of Esgin, Ersoy, Kuchta, Loss, Sakzad, Steinfeld, Yang
and Zhao (ePrint 2022/993), which needs only a hash function.

For pool `P` and epoch `e` with `N` slots:

- `seed_e = H("ivrf/epoch-seed", master, e)`
- `v_i = H("ivrf/value", seed_e, e, i)` for `i = 0 … N-1`
- **Commitment** `C_{P,e}` = Merkle root over `H("ivrf/leaf", v_i)`

To evaluate at slot index `i` under epoch nonce `η_e`:

- `y_leader = H("ivrf/leader", C, v_i, η_e, i)`
- `y_nonce  = H("ivrf/nonce",  C, v_i, η_e, i)`
- proof `π = (v_i, path_i)`, which is 32 + 32·⌈log2 N⌉ bytes (640 bytes at N = 432,000).

**Leader check.** Pool `P` with relative stake `σ` leads slot `i` iff
`int(y_leader[0..8]) / 2^64 < φ_f(σ) = 1 - (1 - f)^σ`.

**Security argument (informal).** Esgin et al. prove uniqueness from collision
resistance, and pseudorandomness only for honestly generated keys, in an
Algorand setting where they assume the per-round seed is truly random. The
points below adapt that to Praos; they are an argument, not a proof (see §10).
Tesseract's construction is the paper's MT-iVRF with hash chains of length one
(one fresh leaf per slot, a new tree every epoch).

- *Uniqueness:* `C` binds each `v_i`, so a pool has exactly one output per slot.
- *Unpredictability:* `v_i` is secret until the pool reveals it in a block.
  Others learn nothing about future slots, so leaders stay private until they
  publish, just as in Praos.
- *Malicious keys:* the paper's pseudorandomness does not cover a pool that
  builds `C` adversarially. Tesseract instead relies on `H` as a random oracle:
  `C` is fixed before `η_e` exists and is hashed into `y_leader`, so even the
  pool that chose `C` cannot predict or steer its outputs.
- *No key grinding:* `v_i` is fixed when `C` is committed, so `C_{P,e}` must be on chain
  **before any input to `η_e` exists** (rule 7.1). After that, the pool can only
  choose whether to publish, which is the same power it has in Praos. This
  needs two more conditions that the prototype does not enforce yet:
  - the registration must be *stable* (deeper than the rollback bound `k`)
    before the first block that feeds `η_e`, so that a fork rewriting the end of
    epoch `e-2` cannot swap a commitment after nonce inputs are seen. With
    mainnet parameters the stability window (3k/f = 129,600 slots) is well
    inside the nonce cutoff, but the rule should be stated in slots, not epochs.
  - the **stake distribution** used for epoch `e` must also be fixed before any
    input to `η_e` exists, as Praos's snapshot rule does. Otherwise an adversary
    could commit cheaply for many zero-stake pools, wait for `η_e`, and then move
    its stake to whichever pool drew the best schedule.
- *Nonce grinding* is not prevented: as in Praos, an adversary can choose which
  of its pre-cutoff blocks to publish to bias `η_{e+1}` (threat model Q5, A3).

**Cost.** Building `C` takes about 3N hashes (about 230 ms per epoch on one
server core). The pool keeps the tree (about 32 MB at N = 432,000) or recomputes
paths from the seed. Verifying takes about 20 hashes.

## 6. Header format (`src/block.rs`)

```
HeaderBody = block_no u64 | slot u64 | prev 32 | body_hash 32 | pool_id 32
           | iVRF proof (v 32 | depth u8 | path 32·depth)
           | opcert_counter u64
Header     = HeaderBody | scheme tag u8 | KES signature over encode(HeaderBody)
```

At mainnet parameters: 120 (fixed fields) + 641 (iVRF proof with its depth byte)
+ 1 (scheme tag) + 1,516 = **2,278 bytes** with hash KES, or 4,691 bytes with
ML-DSA-44 KES (3,929-byte signature: 4 + 1,312 + 2,420 + 1 + 6·32).

## 7. Validity rules (`src/ledger.rs`)

A header `B` at slot `s` (epoch `e`, index `i`, KES period `t`) from pool `P` is valid iff:

1. **Commitment timing (rule 7.1).** `C_{P,e}` was registered while the chain
   was in an epoch `≤ e - 2`, or at genesis for `e ∈ {0, 1}`. The first
   registration for an epoch is final.
2. `s` is greater than the tip's slot, `prev` is the tip hash, and `block_no` is the tip's plus one.
3. `P` is registered. `π` verifies against `C_{P,e}` at index `i` under `η_e`, with path length `⌈log2 N⌉`.
4. `y_leader < φ_f(σ_P)`.
5. `P` has a registered OC, and the header's `opcert_counter` equals its counter.
6. `start_period ≤ t < start_period + T` for that OC, and the KES signature (of the chain's scheme) verifies under its `kes_pk` for relative period `t - start_period` and, for hash KES, slot offset `s mod slots_per_kes_period`.

## 7a. Operational certificates on chain

Praos puts the OC (with its cold signature) in every header. With an ML-DSA cold key that
costs 2,464 bytes per header and an extra signature check per block. Tesseract
registers the OC on chain instead:

- `register_opcert(P, OC)` is accepted iff `σ_cold` verifies under `cvk_P` and
  `OC.counter` is strictly greater than the counter of `P`'s current OC.
- The new OC **replaces** the old one. Headers signed under the old KES key are
  rejected from then on. This gives pools an immediate way to revoke a
  compromised hot key, which is stronger than Praos's rule (where an old
  certificate stays valid until a header with a higher counter is seen).

Trade-off: rotating the KES key now needs an on-chain transaction, and the
chain must settle that transaction before the pool's new headers validate.
In production the registration should take effect after a fixed delay (for
example the stability window), so that every node agrees on which OC was
current at every slot, even across rollbacks.

## 8. Epoch randomness

`η_0` is set at genesis and `η_1 = H("nonce/genesis-1", η_0)`. During epoch `e`,
every valid block in the first `nonce_cutoff` slots updates
`acc ← H("nonce/acc", acc, y_nonce)`. At the epoch boundary,
`η_{e+1} = H("nonce/epoch", η_e, acc)`.

As in Praos, the last honest contributor before the cutoff limits how much an
adversary can bias the nonce. Rule 7.1 makes sure commitments predate the nonce.

## 9. Midnight

Midnight is a Substrate-based partner chain. It uses AURA (round-robin block
production) and GRANDPA (finality votes). Block producers come from
governance-chosen validators and registered Cardano SPOs, and at the time of
writing only permissioned validators produce blocks.

- **Block production.** AURA's leader schedule is public, so it does not need a
  VRF. Swapping in a PQ signature (ML-DSA) for session keys is the main change.
  Tesseract's iVRF would add *private* leader selection, which protects leaders
  from targeted denial-of-service attacks.
- **Finality is the hard part.** A GRANDPA commit carries signatures from 2/3 of
  validators. With ML-DSA-44 that is about 2.4 KB per vote with no aggregation:
  roughly 240 KB for 100 validators. Options to study: committee sampling with
  the iVRF, hash-based aggregation through a STARK proof of many signature
  checks, or lattice-based aggregate signatures (still research).

## 10. Open problems and known gaps

- **Header size.** 2.3 KB with hash KES. Further savings: share the top WOTS+ signature across a period (send it once per period, not per header), or FN-DSA (Falcon) leaves.
- **Hash KES is unreviewed code.** WOTS+ and the tree are hand-written. Before production, replace them with a vetted XMSS/LMS library or get them audited, and add persistent `last_signed` state.
- **OC activation delay.** OCs take effect immediately in the prototype. They need a fixed activation delay (§7a).
- **Floating-point threshold.** Must become exact rational arithmetic.
- **Forks.** The simulator is single-chain. Chain selection and rollback are not implemented.
- **Stake snapshot and commitment stability.** Stake is static in the prototype.
  Production needs Praos's snapshot rule (stake for epoch `e` fixed before any
  input to `η_e`) and rule 7.1 restated as "stable before the first nonce input" (§5).
- **Proof of the iVRF in the Praos model.** The ePrint paper proves its
  security for Algorand-style election. A careful argument (or a formal proof)
  for Praos's dynamic-stake, semi-synchronous setting is still needed.
- **Key storage.** Pools must keep the iVRF tree or seed per epoch, and register a
  commitment every epoch. Missing a registration means not producing blocks
  in that epoch.
- **Side channels.** The ML-DSA crate signs in constant time per attempt, but
  this has not been reviewed end to end.
