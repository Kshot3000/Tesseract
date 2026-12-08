# Tesseract protocol specification (draft 0.1)

This draft describes a post-quantum variant of Ouroboros Praos. Section numbers
are referenced from the code.

## 1. Goals and threat model

- **Adversary.** Controls less than half of the active stake, controls message
  delays up to the network bound, and has a cryptographically relevant quantum
  computer. It can run Shor's algorithm (breaking discrete log and factoring)
  and Grover's algorithm (quadratic speedup on search).
- **Goal.** Praos's guarantees (common prefix, chain growth, chain quality)
  must hold against this adversary. Every assumption is either a hash function
  property or the hardness of Module-LWE/SIS (ML-DSA).
- **Not in scope yet.** Transaction signatures, addresses, and smart-contract
  primitives. Those belong to the ledger layer (see Cardano's CIP-1300 draft for
  Plutus). Consensus is the harder and more urgent part, because a quantum
  attacker who can forge leader proofs or block signatures can rewrite history.

## 2. Primitives

| Name | Instantiation | Security |
|---|---|---|
| `H(tag, parts…)` | Blake2b-256 with length-prefixed parts and a domain tag | 128-bit post-quantum preimage resistance |
| Signature | ML-DSA-44 (FIPS 204), hedged signing, context string `tesseract/kes` (block signing) | NIST category 2 |
| Merkle tree | binary, `H("…/merkle/node", l, r)`, padded with `H("…/merkle/empty")` | collision resistance of H |

| Cold-key signature | SLH-DSA-SHA2-128s (FIPS 205), hedged, context `tesseract/opcert` | NIST category 1, hash functions only |

ML-DSA-44 for block signing matches Cardano's CIP-1341 draft and the
benchmark recommendation in `docs/signature-choice.md`. Cold keys use
SLH-DSA-128s: its 7,856-byte signatures and ~0.2 s signing are fine for a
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
  Recovering an earlier key requires inverting H. A production version must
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
  mainnet parameters: 4 + 4 + 16 + 560 + 17·16 + 560 + 6·16 = **1,516 bytes**.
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
`p = int(y_leader) / 2^256 < φ_f(σ) = 1 - (1 - f)^σ`, with `f` a rational
(1/20) and `σ = stake / total` a rational.

The check is evaluated without floating point (`src/leader.rs`), as in
Cardano's `checkLeaderValue`: it is rewritten as `1 / (1 - p) < exp(σ · c)`
with `c = -ln(1 - f)`, and computed with big integers at 10^34 fixed-point
scale. `c` is summed from its power series once at genesis. `exp` is summed
term by term with an error allowance, stopping as soon as the allowance decides the
comparison. If 1,000 terms can't decide (an output within ~10^-33 of the
boundary), the answer is "not leader". Every node gets the same result.

**Why it is safe.**

- *Uniqueness:* `C` binds each `v_i`, so a pool has exactly one output per slot.
- *Unpredictability:* `v_i` is secret until the pool reveals it in a block.
  Others learn nothing about future slots, so leaders stay private until they
  publish, just as in Praos.
- *No grinding:* `v_i` is fixed when `C` is committed, so `C_{P,e}` must be on chain
  **before any input to `η_e` exists** (rule 7.1). After that, the pool can only
  choose whether to publish, which is the same power it has in Praos.

**Cost.** Building `C` takes about 2N hashes (about 230 ms per epoch on one
server core). The pool keeps the tree (about 32 MB at N = 432,000) or recomputes
paths from the seed. Verifying takes about 20 hashes.

## 6. Header format (`src/block.rs`)

```
HeaderBody = block_no u64 | slot u64 | prev 32 | body_hash 32 | pool_id 32
           | iVRF proof (v 32 | depth u8 | path 32·depth)
           | opcert_counter u64
Header     = HeaderBody | scheme tag u8 | KES signature over encode(HeaderBody)
```

At mainnet parameters: 120 + 640 + 1 + 1,516 = **2,277 bytes** with hash KES,
or 4,690 bytes with ML-DSA-44 KES.

## 7. Validity rules (`src/ledger.rs`)

A header `B` at slot `s` (epoch `e`, index `i`, KES period `t`) from pool `P` is valid iff:

0. **Stake snapshot (rule 7.0).** `σ_P` for epoch `e` is computed from the
   stake distribution in force at the first slot of epoch `e - 1`, before any
   block that feeds `η_e` exists (genesis distribution for `e ∈ {0, 1}`). A
   stake change after that point counts from a later epoch, so pools can't be
   created or emptied to grind against partial randomness.
1. **Commitment timing (rule 7.1).** `C_{P,e}` was registered at a slot `s` with
   `s + stability_window ≤ first slot of epoch e - 1`, or at genesis for
   `e ∈ {0, 1}`. So it is settled (deeper than any rollback the protocol allows)
   before `η_e` starts forming, and a short fork can't swap it. The first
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

## 8a. Chain selection (`src/chain.rs`)

A node stores every valid block it receives together with the ledger state
after it, so a block on any branch is validated against its own parent's
state (§7). It follows the longest valid chain, and never switches to a chain
that would roll back more than `k` blocks from its current tip (Praos's
security parameter; Cardano mainnet: 2,160). On a tie it keeps its current chain.

Not yet modelled: Praos's tie-break by leader output, Ouroboros Genesis's
density rule for nodes syncing from scratch, and pruning of states older than
`k`.

**Network simulation** (`src/bin/netsim.rs`, 10 pools, 3,600 slots, f = 1/20,
blocks arrive 3 slots after they're forged, k = 20):

| Scenario | Honest rollbacks (deepest) | Common prefix (all but last k blocks) | Adversary share of honest chain |
|---|---|---|---|
| All honest | 14 (1 block) | identical on every node | n/a |
| 30% adversary withholding blocks | 41 (1 block) | identical on every node | 28% (stake 30%) |

The adversary keeps its blocks private and releases them only when its chain is
longer than every honest node's. With under half the stake it never gets more
than one block ahead, and its share of the final chain stays at or below its
stake, as Praos's chain-quality property predicts. This is a smoke test of the
implementation, not a security proof. Selfish-mining-style and grinding
strategies are future work.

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

- **Registrations aren't carried in blocks yet.** Rules 7.0 and 7.1 work from
  the slot a registration lands in. A full ledger would carry registrations as
  transactions, so they follow the chain through rollbacks.
- **Header size.** 2.3 KB with hash KES. Further savings: share the top WOTS+ signature across a period (send it once per period, not per header), or FN-DSA (Falcon) leaves.
- **Hash KES is unreviewed code.** WOTS+ and the tree are hand-written. Before production, replace them with a vetted XMSS/LMS library or get them audited, and add persistent `last_signed` state.
- **OC activation delay.** OCs take effect immediately in the prototype. They need a fixed activation delay (§7a).
- **Forks.** Chain selection exists (§8a), but registrations (commitments, operational certificates) are applied to every branch at once in the simulator, not carried in blocks. That is the gap the commitment-depth safeguard above addresses.
- **Proof of the iVRF in the Praos model.** The ePrint paper proves its
  security for Algorand-style election. A careful argument (or a formal proof)
  for Praos's dynamic-stake, semi-synchronous setting is still needed.
- **Key storage.** Pools must keep the iVRF tree or seed per epoch, and register a
  commitment every epoch. Missing a registration means not producing blocks
  in that epoch.
- **Side channels.** The ML-DSA crate signs in constant time per attempt, but
  this has not been reviewed end to end.
