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
- Verify: `t < T` (tree padding is not lifetime — 5 and 8 periods share a depth, issue #317), path length equals the depth for `T`, `vk_t` is leaf `t`, and ML-DSA verifies. The hash-KES full verifier and the anchored header check enforce the same period bound `verify_anchor` always did, and the vote committee's round-to-period position bounds it for casting, anchors and both vote verifiers (issue #325: an anchor book carried across a committee change records no lifetime, so the short path must take the verifying committee's), so an expired in-memory vote or certificate is refused, not only by the wire decoder.
- **Forward security.** Evolving replaces `s_t` with `s_{t+1}` and erases `s_t`.
  Recovering an earlier key requires inverting H. The key-generation `seed`
  must be erased too once `s_0` is derived, since it regenerates every period. A production version must
  zeroize the old seed and keep the key in protected memory.

## 4b. Hash-based KES (`src/hashkes.rs`, the default)

A profile of XMSS^MT (NIST SP 800-208) with two layers, following
`docs/ouroboros-pq.md`. n = 16 bytes, Winternitz w = 16, so 35 chains per WOTS+
signature, the same security setting as SLH-DSA-128.

- `pub_seed` and the chain seed `s_0` are derived from the key seed **and both
  tree parameters** (derivation v2, issue #277):
  `pub_seed = H("hkes/v2/pub-seed", seed, max_periods, slots_per_period)`,
  `s_0 = H("hkes/v2/chain0", seed, max_periods, slots_per_period)`, then
  `s_{t+1} = H("hkes/next", s_t)` as in §4. One seed under different
  parameters is therefore an independent key. Under v1 (seed alone), changing
  `slots_per_period` kept the top tree and public key while changing every
  bottom root, so a checkpointed restore under drifted parameters released a
  second top WOTS+ signature from the same one-time key and public-key
  identity checks could not see it (Measured by the issue's probe: 32 of 35
  top chains differed, public key identical). Migration: v2 keys differ from
  v1 keys derived from the same seed, and a v1 checkpoint, anchor record, or
  registered public key will not match a v2 key — identity checks fail closed
  rather than silently continuing. This is prototype research code with no
  mainnet or deployed key, so no migration path is built; recorded bench and
  simulator results before v2 were measured on v1 keys (sizes and encodings
  are unchanged, pinned by test; timings were not re-measured for v2), and the
  bare-WOTS+ demo vectors do not use KES key derivation and are unaffected.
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
`p = int(y_leader) / 2^256 < φ_f(σ) = 1 - (1 - f)^σ`, with `f` a rational
(1/20) and `σ = stake / total` a rational.

The check is evaluated without floating point (`src/leader.rs`), as in
Cardano's `checkLeaderValue`: it is rewritten as `1 / (1 - p) < exp(σ · c)`
with `c = -ln(1 - f)`, and computed with big integers at 10^34 fixed-point
scale. `c` is summed from its power series once at genesis. `exp` is summed
term by term with an error allowance, stopping as soon as the allowance decides the
comparison. If 1,000 terms can't decide (an output within ~10^-33 of the
boundary), the answer is "not leader". Every node gets the same result.

The coefficient guard is checked arithmetic, in one predicate
(`leader::valid_active_slot_coeff`) shared by the series itself,
decoded-genesis sanity, and the FFI check (issue #298,
`tests/leader_arithmetic.rs`): the series' own guard was an unchecked
`2 * num`, so hand-built parameters overflowed in debug and in release
wrapped past the guard — `f` above 1/2 was accepted and `f = 1` never
returned, its series never decaying. Decoded genesis and the FFI
already checked the doubling, so this was malformed hand-built
configuration, not a wire or header attack; `neg_ln_one_minus` and
`Ledger::new` keep their documented panic on an invalid coefficient.
The public check likewise fails closed on a `c` outside `(0, 10^34)`
(a `c` between `-ln(1/2)` and `10^34` stays accepted by a direct
caller — inside the `exp` precondition, not producible by a valid
`f`). No valid coefficient changes value: `f = 1/20` is pinned
bit-exact, so no published number moves.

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
HeaderBody   = scheme_id u8 | block_no u64 | slot u64 | prev 32 | body_hash 32 | pool_id 32
             | iVRF proof (v 32 | depth u8 | path 32·depth)
             | opcert_counter u64
SignedBytes  = "tesseract-header-v1" | HeaderBody
Header       = HeaderBody
             | KES signature over SignedBytes (tag u8 + signature), or 0xff if none
             | Ed25519 signature over SignedBytes (flag u8 + 64 bytes), or 0x00 if none
```

Measured on forged, validated headers at mainnet parameters (`examples/bench.rs`):

| KES | PQ-only | Hybrid (+ Ed25519) |
|---|---|---|
| Anchored hash KES (§7b) | **1,598 B** (0x07) | 1,662 B (0x06) |
| Hash KES | 2,280 B (0x03) | 2,344 B (0x02) |
| ML-DSA-44 KES | 4,693 B (0x05) | 4,757 B (0x04) |

(Earlier drafts gave 2,281, 2,345, 4,694 and 4,758: the bench added the field
sizes up and counted the iVRF count byte twice. It now forges real headers.)

`scheme_id` is looked up in the registry of §11. It's the first byte, and every
signature covers it, together with the domain string.

## 6a. Wire decoding (`src/wire.rs`)

The peer-message forms decoded so far — headers, blocks, standalone
registrations, votes, period anchors, Telescope certificates in their plain
and descendant-support forms, the justification headers shipped with a
descendant-support certificate, the full-collection and ALBA lottery
certificate envelopes, the Peras certificate envelopes in their plain and
Telescope forms, full and short votes, Substrate headers, Midnight
AURA seals, and GRANDPA justifications (issue #195) —
are decoded by `src/wire.rs` before any validity rule runs. A standalone
registration goes through the same decoder as a block body's, so the gossip
and in-block forms cannot drift apart, and a Peras Telescope certificate's
inner certificate goes through the plain Telescope decoder. Automated, increasingly AI-assisted, bug-hunting goes after this code
first, so the decoders follow three rules:

1. **Total.** Every decoder returns `Result`; no input panics. That now
   includes extreme parameters (issue #300): Merkle depth was computed in
   five copies as `n.next_power_of_two().trailing_zeros()`, which panics in
   debug builds above 2^63 leaves — reachable, because the genesis sanity
   check does not bound `slots_per_epoch` above, so a header under accepted
   parameters could panic its decoder — and in release reached the exact
   64 only because the wrapped power of two is zero. One shared
   `merkle::depth` is exact for every `u64` (64 at the top), so such a
   header is refused for its wrong path count instead. No parameter is
   newly rejected, no in-range depth or encoding changes, and building a
   tree anywhere near that size remains impossible in memory; this is
   decoder totality, not a claim such parameters are usable.
   Indices are exact across targets too (issue #327): Merkle and
   hash-KES path folds take `u64` indices, where the old `usize` cast
   dropped bits >= 32 on wasm32 — the light client accepted an iVRF
   proof folded for `index mod 2^32` at `index + k*2^32`, with the
   full-index leader output, and refused the honest high proof, the
   opposite of a 64-bit node on a genesis both accepted (observed in
   a wasm32 probe, not inferred). Extreme-but-sane parameters only:
   genesis is trusted and mainnet-like epochs are nowhere near, so
   this is cross-platform agreement, not a mainnet-parameter claim.
2. **Bounded.** Headers over `MAX_HEADER_BYTES` (5,000, Cardano's
   `maxBlockHeaderSize` guardrail) and blocks over `MAX_BLOCK_BYTES` (1 MiB)
   are refused unread. The cap and the genesis sanity check agree
   (issue #321): the 4,757-byte biggest header above is mainnet-like
   only, and deep enough iVRF/KES trees put a canonical ML-DSA header
   past 5,000 bytes, so `params_sane` now refuses a schedule any of
   whose schemes' largest header shapes (`wire::largest_header_len`:
   the ordinary `wire::canonical_header_len`, or an anchored scheme's
   longer self-anchoring full form, §7b; exact because the parameters
   fix every length) exceed the cap —
   a genesis that decodes but whose headers never could. Per scheduled
   scheme, not a blanket epoch bound: hash, anchored and classical
   headers fit at every sanity extreme and stay accepted, presets and
   published sizes unchanged. Every count byte must equal the length the
   parameters fix (iVRF path `depth_for(slots_per_epoch)`, WOTS+ `LEN` = 35, Merkle paths
   `log2` of the tree width), and every length is compared with the bytes
   left *before* it drives an allocation, with one exception: a Telescope
   certificate's votes vector is sized from the distinct seats in the chain
   already received, before the ballot bytes are shown to be present.
   Decoded allocation is linear in the message received, never driven by an
   unchecked length prefix; work is linear too, except for sorting a
   Telescope chain, which adds an `n log n` term in its length. A
   justification has no total cap beyond its `u16` header count
   and the per-header cap, and no rule that every shipped header be used;
   a transport-level message cap is future work. A Substrate header's cap
   is the caller's, refused unread above it — no Midnight limit is claimed
   — and its compact digest count and byte-string lengths are checked
   against the bytes left before they size an allocation. A standalone
   registration has no total cap of its own: its three forms are fixed-size
   under the parameters (commitment 73 bytes; opcert 7,935, or 7,967 with a
   classical key, nearly all of it the SLH-DSA cold signature; anchor fixed
   by the KES period-tree depth), no length prefix drives an allocation,
   and trailing bytes are an error, so a longer input costs no more work
   than a valid one. The full-collection and lottery envelopes have no
   total cap of their own either, and no count prefix: a vote is
   fixed-size under the committee, so a full collection's count is the
   bytes present, bounded by the committee's seats because its seats
   strictly increase below the committee size, and a lottery certificate
   is exactly the `u` votes its parameters fix. The Peras envelopes have
   no total cap of their own either: a plain certificate's `u16` count is
   refused past the committee's seats and checked against the bytes left
   before a vote is read, the vector growing only as votes arrive, and a
   Telescope certificate is the plain decoder's bounds past a fixed
   48-byte head. The decoders take the committee alone, not the
   `PerasCommittee`: the chain id and the weights are the verifier's.
   A GRANDPA justification's total cap is likewise the caller's,
   refused unread above it — no Midnight limit is claimed — and its
   bounds are internal: the precommit count is refused past the
   committee's seats (a seat can appear at most once in anything that
   verifies) and checked against the bytes left before a precommit is
   read, the vector growing only as precommits arrive, and each
   ancestry header is taken from exactly its 4-byte length prefix and
   decoded by the Substrate header decoder. The wire carries the set
   id the struct does not: the encoder takes it as an argument and the
   decoder returns it alongside the value.
3. **Canonical.** One encoding per value. Flags are 0 or 1, tags are known
   (KES: `0xff` none, `0` ML-DSA, `1` hash, `2` anchored slot signature;
   registration: `0` commitment, `1` opcert, `2` period anchor), KES periods and slot offsets are in range, seats are below the
   committee size, a Telescope certificate's votes appear once per distinct
   chain seat in increasing seat order, a full-collection or lottery
   certificate's votes arrive strictly increasing in seat (a lottery
   attempt below `r_max`, exactly `u` votes), a Peras plain certificate's
   count is exact and its votes strictly increasing in seat, a
   justification's headers
   arrive strictly increasing
   in `(block_no, hash)` order with no slack inside a length prefix, a
   GRANDPA justification's precommit seats are distinct (a repeat can
   never verify, and its builder refuses to emit one) and its ancestry
   headers arrive strictly increasing in `(number, hash)`, the order
   its builder emits, a
   Substrate header's SCALE compact integers are in the encoder's minimal
   form, its block number fits `u32`, and only the digest tags the prototype
   models are accepted (`0` other, `4` consensus, `5` seal, `6` pre-runtime;
   an unmodelled tag is refused, not skipped), and trailing bytes are an
   error. So
   `decode(b) = Ok(x)` implies `encode(x) = b`, and the header hash names
   exactly one byte string.

```
Block      = Header | payload_len u64 | payload | Registration*
Registration = 0 | pool 32 | epoch u64 | commitment 32
             | 1 | pool 32 | OpCert
             | 2 | pool 32 | Anchor (period bounded by max_kes_periods)
Vote       = seat u32 | HashKesSignature
ShortVote  = seat u32 | wots (count u8 = 35 | 16·35) | bottom path (count u8 | 16·depth)
Anchor     = period u32 | pub_seed 16 | bottom_root 16 | top wots | top path
Telescope  = start u32 | chain seat u16 · u | one vote per distinct chain seat, by seat
Support    = voted block 32 | Vote or ShortVote (the ballot a descendant
             certificate carries in place of a plain vote)
Justification = header count u16 | (header length u16 | Header)*
FullCert   = Vote* (no count: a vote is fixed-size under the committee)
AlbaCert   = attempt u32 | Vote · u
PerasCert  = round u64 | slot u64 | hash 32 | vote count u16 | (Vote or ShortVote)*
PerasTelescopeCert = round u64 | slot u64 | hash 32 | Telescope
AuraSeal   = 1 | HashKesSignature
             | 2 | SlotSig
SubstrateHeader = parent 32 | compact number | state root 32
             | extrinsics root 32 | compact count | DigestItem*
DigestItem = 0 | compact length | bytes
             | 4, 5 or 6 | engine id 4 | compact length | bytes
GrandpaJustification = round u64 | set id u64 | target hash 32
             | target number u32 | precommit count u32
             | (precommit hash 32 | precommit number u32 | Vote or ShortVote)*
             | ancestry count u32 | (header length u32 | SubstrateHeader)*
```

The GRANDPA form likewise carries no in-band tag for its ballot form:
caller framing chooses the full- or short-vote decoder, as with the
certificates.

The layouts carry no in-band tag for a certificate's form (Telescope,
full-collection, lottery or Peras; plain or descendant-support; full or
short votes), and only a Peras envelope names its round and certified
block. Caller framing chooses the decoder and pairs a justification with
the certificate, round and target it belongs to. A Peras plain
certificate's 2-byte count caps it at 65,535 votes, so its encoder
refuses more rather than truncating, as a justification's does; the
same rule covers a Telescope chain seat past its 2-byte reference (the
old cast wrote seat 65,536 as seat 0, which the decoder accepted as
that other certificate), a genesis past its 1-byte era or 2-byte pool
and registration counts or with a wrong-length cold key, and a
checkpoint record past its 4-byte key count (issue #310). The two
count producers refuse at the same bound too (issue #377):
`PerasCert::new` is fallible past 65,535 distinct votes (checked
after dedup) and `Justification::build` returns `None` past 65,535
headers, where both used to emit a value that verified or answered
its oracle in memory while its encoder refused it and `encoded_len`
booked unshippable bytes; refused whole, never truncated, and a
hand-assembled oversized value stays the encoder's refusal. No
measured committee or ancestry is anywhere near the bound, so no
published number moves. The genesis era count is the one width no
producer can reach any more: `EraSchedule::new` refuses a redundant
entry (issue #386, §11), which bounds a valid schedule at three
entries under today's registry, and the encoder's count check stays
as defense; pools and registrations are public fields with no
validating constructor, so their counts stay the encoder's refusal. A
certificate below the 3/4 quorum, the empty one included, decodes,
since the quorum, the signatures, the weights and the Telescope proof
are the verifiers'. The count-free full
collection has consequences, kept rather than papered over: the empty
input is the empty certificate, a prefix ending on a vote boundary is a
smaller certificate, and an extra in-order vote a larger one — whether
enough votes are present is the verifier's quorum, not the decoder's.

Decoding says nothing about validity: a decoded header still goes through
§7, and a decoded Substrate header through AURA's checks (§9). Nor about
authentication: a decoded opcert or anchor still has to verify under the
pool's cold or certificate KES key before it counts, and a decoded
commitment is still unauthenticated — the §12 Gap stays open, and the
gossip decoder does not close it. The
Substrate layout is the prototype encoder's; it has not been checked
against a running Midnight node, and no compatibility is claimed.

`tests/adversarial.rs` checks the rules in CI. Headers and blocks round-trip
in every era and KES scheme; standalone registrations (all three forms,
each equal to the same registration decoded inside its block, plus an
opcert without a classical key), votes, anchors, plain and
descendant-support certificates, justifications, full-collection,
lottery and Peras certificates and Substrate headers round-trip in their
own fixtures, the full-collection and lottery envelopes into
`verify_full` and `verify_alba` from bytes and the four Peras forms
(plain and Telescope, full and short) into their real verifiers.
GRANDPA justifications round-trip in their own fixture
(`tests/grandpa_wire_decoder.rs`, issue #195): the full and short
forms re-encode byte-identically and verify from bytes through
`verify` and `verify_short`, every proper prefix and a trailing byte
are refused, and a padded ancestry decodes and is refused by the
verifier as an unused header. GRANDPA justifications are bit-swept
(issue #511, Measured): every byte of both forms of the #195 fixture
(6,881 B full, 3,871 B short) under masks `0x01`, `0x80` and `0xff` —
32,256 mutations in all, 31,700 of them decoded (the ballot bytes
are opaque to the decoder, so most mutations reach the verifier) —
against the real verifiers (`verify` and `verify_short`, called
with the wire's decoded set id and the caller's expected target):
no mutation was accepted, and everything that decoded re-encoded
to its own bytes. One deterministic fixture per form and three
masks per byte, not each bit individually. GRANDPA justifications
are not in the adversarial fuzz corpus; no fuzz claim is made for
them.
Flipping bits (masks `0x01`, `0x80`, `0xff`) at every byte of a valid
header, vote, anchor, short-vote and full-vote certificate, at every
byte of each of the four Peras certificate envelopes (plain and
Telescope, full and short), of the two Telescope envelopes at the
64-bit parameters of
`peras.rs`'s own test (issue #207), at every byte of both GRANDPA
justification forms (issue #511), and the low bit at 1,500 spread
positions of a block body,
never yields an input the node accepts: the decoder refuses it, or it
decodes to a different value that the ledger or vote verifier
rejects. The full-vote form is swept at every byte since issue #213
(Measured): the fixture is a 60-seat committee with 54 votes at
`choose_telescope(54, 20, 16, 8, 64)` — u=14, starts=56, threshold
0x4c1bf828c6dc5400 — and its certificate is start plus 14 chain
references plus 13 distinct votes of 1,216 B each, 15,840 B total;
47,520 mutations (15,840 bytes × 3 masks), 46,827 decoded, none
accepted, 57.8 s in one standalone run on a Windows i9-11900KF box —
a machine timing, not an invariant. An extended run also flipped every
single bit of that same certificate (issue #228, Measured): 126,720
mutations (15,840 bytes × 8 one-bit masks), 124,858 decoded, each
re-encoding to its own bytes, none accepted, 202.1 s in release on a
4-vCPU 2.1 GHz Xeon cloud VM. That test is ignored by default, so CI
compiles it but does not run it; the three-mask sweep still runs there.
One deterministic fixture, single-bit flips and the masks above, not
multi-bit exhaustiveness. Truncations and padding fail
for the messages pinned that way (headers, standalone registrations, votes,
short votes, anchors, short plain and support certificates, justifications,
GRANDPA justifications, lottery and Peras certificates, Substrate headers and AURA seals); a full
collection's non-boundary prefixes and partial trailing votes fail, its
vote-boundary prefixes decoding to smaller certificates as above.
Full-collection and lottery certificates are not bit-swept; their
fixtures also pin duplicate and out-of-order seats, a seat at the
committee bound, and a lottery attempt at and past `r_max` and a vote
count other than `u`. Peras certificates are bit-swept (issues #189, #207):
every byte of each of the four envelope forms under masks `0x01`, `0x80` and
`0xff`, against the real verifiers (`PerasCert::verify` and `verify_short`,
`PerasTelescopeCert::verify` and `verify_short`) for the decoded round and
point — no mutation was accepted, and everything that decoded
re-encoded to its own bytes. The two Telescope envelope forms are swept
again at the 64-bit parameters of `peras.rs`'s own test (issue #207):
`choose_telescope(30, 13, 64, 20, 1 << 16)` picks u=57, starts=821 and
threshold 2^59 (q = 2^-5; the test asserts those parameters), proved
from 30 votes of 40 equal-weight seats, and that fixture's certificates
carry a 57-reference chain over 26 distinct votes — 31,782 bytes full
and 16,130 bytes short, 143,736 mutations, again no mutation accepted
and everything that decoded re-encoded to its own bytes (the short form
verified against the fixture's registered anchors, for the decoded
round and point as above). That is one deterministic fixture per form
per parameter set and three XOR masks per byte, not each bit
individually: the
plain forms carry 6 votes from 8 equal-weight seats, exactly the 3/4
quorum, and the 16-bit Telescope forms are proved from 30 votes of 40
equal-weight seats, each certificate carrying a 17-reference chain over
13 distinct votes. The plain forms are swept again with unequal
weights above the quorum (issue #205, Measured): 8 seats weighted
1..=8 (total 36, so the quorum is weight 27) and 6 votes from seats
2..=7 carrying weight 33 — exactly the 3/4 quorum by vote count,
above it by weight; the fixture pins that dropping its lightest vote
still verifies (weight 30) and dropping its heaviest is below quorum
(weight 25). Every byte of both forms (7,346 B full, 3,734 B short;
33,240 mutations) under the same three masks against the same
verifiers: no mutation accepted, and everything that decoded
re-encoded to its own bytes. The weights are the verifier's and never
on the wire, so no flip can change the quorum arithmetic, and a count
flip cannot drop a vote and still decode (exact consumption is
required) — the above-quorum drop-a-vote case the fuzzer paragraph
below names needs a length change, not a bit flip. Their fixtures also
pin a count one past and one short of the votes present, a
count past the committee's seats, duplicate and out-of-order seats, a
seat at the committee bound, the inner Telescope start and chain bounds,
and a moved point decoding to votes that sign a different block. Standalone registrations are
bit-swept (issue #190, Measured): every byte of the commitment (73 B),
of opcerts with and without a classical key (7,967 and 7,935 B) and of
the anchor (727 B) under the same three masks — 50,106 mutations in
all, against the checks the ledger runs next. The credentialed forms
hold: 47,694 opcert mutations decoded and none verified under the
fixture pool's cold key (only the tag and classical-key flag bytes
failed to decode), and 2,161 anchor mutations decoded and none passed
`verify_anchor` under the pool's KES key (the rest refused at the tag
byte, the period bound and the WOTS+ count fields). The commitment is
the stated exception: 216 of its 219 mutations decode to a different
commitment, because the form is unauthenticated (§12 Gap) and no
predicate could honestly reject a changed one; the tag byte's three
mutations are refused. One deterministic fixture per form and three
masks per byte, not each bit individually, is not a proof. Their
fixture also pins an unknown tag, trailing bytes, a
non-canonical classical-key flag, an anchor period at the parameter bound
and a WOTS+ count the parameters do not fix. Blocks got
only the prefixes shorter than the header plus the complete payload-length
field, and no padding case; that hole is closed for the fixture below
(issue #202, Measured): every proper prefix (the empty one included, so
the count equals the block length) of the era-1 hybrid block at
`Params::small()` — the fixture carrying registrations and a non-empty
17-byte payload — is tested under each of the three KES schemes
(12,598 / 10,057 / 10,102 prefixes; 32,757 in total; 5.4 s in one run on
a Windows box, a machine timing, not an invariant). The empty era-0/2
blocks are now prefix-swept under the other two schemes too (issue
#212, Measured): every proper prefix of the era-0 (classical) and era-2
(PQ-only) empty fixtures at `Params::small()` — one deterministic
fixture per era and scheme, no payload, no registrations, so the wire
form is the header plus the 8-byte payload-length field — under MlDsa44
(612 / 4,477 prefixes) and HashAnchored (612 / 1,254; 6,955 in total,
sizes and counts asserted by the test;
2.2 s in one run on a Windows box, a machine timing, not an invariant)
is refused by the decoder as `Truncated`; none legitimately decodes,
because the blocks carry no registrations, so no registration-boundary
prefix exists as in the era-1 fixture, and the complete block is the
control (it decodes to itself and applies). Era-0 headers carry no KES
signature (the classical scheme has none), so their size is the same
under both schemes (604 B header, 612 B block);
era-2 headers carry the scheme's own signature (MlDsa44 4,469 B header,
HashAnchored 1,246 B). HashWots era-0/2 prefixes remain covered by the
pre-existing truncation test. The decoder refuses every
era-1 prefix except those ending exactly at a registration boundary short
of the full block — 7 across the three fixtures: immediately after the
payload, and after each complete registration but the last — and those 7
decode to the same header and payload with exactly the registrations
before the boundary, and re-encode to their own bytes: the decoder reads
registrations until its bytes run out, so they are the exact encodings of
the same block with fewer registrations. All 7 truncated decodes are then
refused by `apply_block` with `WrongBodyHash`, because the header's
`body_hash` commits to the full body; the complete block applying to the
same state is asserted as the control. Trailing padding is not refused
as a class, since the body carries no registration count: a partial
registration (1 zero byte; 128 zeros, one complete 73-byte commitment
plus 55 partial bytes; a complete registration plus a partial one) fails
`Truncated` and an unknown tag (1 or 64 bytes `0xff`, or one after a
complete registration) fails `BadTag`, but any sequence of complete
registrations appended decodes — each fixture registration on its own,
73 zero bytes (an all-zero commitment) and 146 zero bytes (two) are
pinned — and each is refused only by `apply_block` with `WrongBodyHash`.
No decoder defect was found; `src/wire.rs` is unchanged. The same
body commitment is checked before every acceptance shortcut (issue
#314): `ChainStore::add_block` refuses a swapped body with
`WrongBodyHash` even when its header is already stored (not
`Duplicate`), and `Mempool::include_block` records and drains nothing
for a body the header does not commit to and never overwrites an
existing rollback record with different registrations; a genuine
duplicate is unchanged. A seeded fuzzer feeds random
bytes and structure-aware mutations
(byte sets, length-field rewrites, inserts, deletes, splices within each
target's corpus — headers and blocks mix schemes, the other corpora are one
message kind) to every decoder and checks that nothing panics, that anything
that decodes re-encodes to the same bytes, and that the test predicate for
that target (`apply`, the parallel sync path `apply_blocks`, vote, anchor and
certificate verification in the plain, descendant-support,
full-collection, lottery and Peras forms, the justification ancestry oracle,
AURA `check_header`) neither panics nor
accepts a changed generated case. Standalone registrations are the
exception, fuzzed for panics and canonical re-encoding only, with no
verifier predicate: a commitment is unauthenticated (§12 Gap), so no
predicate could honestly reject a changed one, and none is claimed for
the credentialed forms there either. The predicates are the tests' own:
descendant-support fuzzing checks votes against target equality (the decoded
justification path is the clean round trip below), and justification fuzzing
pins its two-header chain, since a canonical superset would legitimately
justify the same ancestry, and full-collection fuzzing pins the quorum to
its corpus's vote count, the corpus holding no further valid vote, since
a boundary prefix or an extra valid vote would legitimately be a smaller
or larger certificate, and the Peras plain corpus sits exactly at the 3/4
quorum and holds no further valid vote, since a count change dropping a
vote from a certificate above quorum would legitimately still verify;
the Peras predicates are otherwise the real verifiers on the decoded
round and point. A
descendant-support certificate and its justification also round-trip
end to end from bytes: votes sign a real chain's tip, the decoded
certificate certifies an ancestor through the decoded headers alone.
`TESSERACT_FUZZ_ITERS` sets its length (default 3,000 per target). The targets
that existed at §6a's merge ran 3,000,000 per target clean before merging, in
release and, at 100,000, in a debug build that traps integer overflow. On
2026-12-10 the full 23-instance target set at 5527823 ran 3,000,000 cases
per instance in release, clean (Measured;
bench/results/fuzz-extended-209.md) — registrations canonical-only as
above, and no per-target decoded counts are printed. On 2026-12-24 the
24-instance set at ba8df33 (those 23 plus the genesis decoder, also
canonical-only) ran 100,000 cases per instance in a debug build that traps
integer overflow, clean (issue #218, Measured;
bench/results/fuzz-debug-218.md). AURA seals get the same bit sweep,
truncation and fuzzing, and so does every bit of the AURA slot digest.
Substrate headers' fixture pins every compact-mode edge of the block
number, non-minimal compact forms, an unmodelled digest tag, counts and
lengths the remaining bytes cannot hold, and the caller's cap, and real
full- and short-seal AURA headers go from bytes through the decoder into
`check_header`, with the header corpus fuzzed against it. Those two
headers are also bit-swept (issue #187, Measured): masks `0x01`, `0x80`
and `0xff` at every byte of the full-seal header (1,348 B, 4,044
mutations, 4,025 decoded) and the short-seal header (730 B, 2,190
mutations, 2,171 decoded), each decoded mutation re-encoding to its own
bytes and run through `check_header` from that header's own parent
state: no mutation was accepted, and every decoded one was rejected
(mostly `BadSignature`; the per-error split is pinned in
`tests/adversarial.rs`). No field is unbound, but `parent_hash` is bound
only by the seal signature over the pre-hash: `check_header` keeps no
parent linkage, so a header's parent is not checked there. One
deterministic header per seal form and three masks per byte, not each
bit individually.

Running the verifier on fuzzed input found one bug, a remote stall, now
fixed. A header's epoch nonce is folded forward one epoch at a time, and
nothing bounded how far ahead a header's epoch could be: rule 7.1 accepted a
commitment for any later epoch, and `apply` folded the nonce to the header's
epoch before reading its leader proof, so one ~70-byte commitment for epoch
2^40 and one header for that epoch cost every node about 2^40 hashes and
map entries. The parallel sync path (§7c) folded nonces the same way for any
header, with no commitment at all. Commitments now reach at most
`COMMITMENT_HORIZON_EPOCHS` (4) epochs past the epoch they land in, headers
further ahead than that are refused before any nonce work (`TooFarAhead`),
and pre-verification stops guessing at such a header
(`tests/consensus.rs`, `a_far_future_commitment_or_header_cannot_stall_a_node`).
Planting a non-canonical flag in the decoder makes both the sweep and the fuzzer
fail.

## 7. Validity rules (`src/ledger.rs`)

A header `B` at slot `s` (epoch `e`, index `i`, KES period `t`) from pool `P` is valid iff:

0. **Stake snapshot (rule 7.0).** `σ_P` for epoch `e` is computed from the
   stake distribution in force at the first slot of epoch `e - 1`, before any
   block that feeds `η_e` exists (genesis distribution for `e ∈ {0, 1}`). A
   stake change after that point, including a new pool's registration,
   counts from a later epoch, so pools can't be created or emptied to grind
   against partial randomness. `register_pool` and `set_stake` refuse,
   without changing the ledger, a total that does not fit in `u64`, a
   duplicate pool, and an entry out of log order (dated before the last
   logged one, or a genesis entry after a slotted one) (issue #292,
   `tests/stake_overflow.rs`): the totals were unchecked, so a malformed
   genesis — reachable from decoded genesis bytes — panicked in debug and
   wrapped the leader check's denominator in release. Two behaviour
   changes go beyond overflow, deliberately: a duplicate pool and a
   backdated entry are now refused even when their totals would have fit
   (the first double-counted the total while overwriting the pool; the
   second could make a snapshot overflow though every current total fit,
   and the log was already documented as in order), and the public
   `is_leader_exact` returns false for a direct caller passing
   `stake > total`. The log is per-ledger, so a branch or rollback clone
   is judged by its own log, never another branch's; in-repo blocks append
   no stake entries (genesis and direct callers only). Refusal is per
   ledger entry, not per genesis: building a genesis may have applied
   earlier pools before the error, and no ledger is returned. Nothing
   on-chain changes stake, so this is malformed-configuration refusal,
   not a header-attacker defense; a total supply above `u64::MAX` is
   refused rather than represented.
1. **Commitment timing (rule 7.1).** `C_{P,e}` was registered at a slot `s` with
   `s + stability_window ≤ first slot of epoch e - 1`, or at genesis for
   `e ∈ {0, 1}`. So it is settled (deeper than any rollback the protocol allows)
   before `η_e` starts forming, and a short fork can't swap it. The first
   registration for an epoch is final. It was also registered no more than
   `COMMITMENT_HORIZON_EPOCHS` (4) epochs before `e` (`e ≤ epoch(s) + 4`;
   honest pools commit two ahead), so `e` is at most 4 epochs past the
   chain's current epoch, and a header further ahead is refused before its
   nonce is resolved (`TooFarAhead`): folding the nonce costs one hash per
   epoch, and the header must not choose how many (§6a).
   The timing comparison is exact past `u64` (issue #296): a wire epoch
   is unbounded, so the deadline product and `s + stability_window` are
   computed in `u128` in the one helper the ledger and the simulator's
   carrying filter share, instead of panicking in debug or wrapping in
   release; a far-future epoch is then refused by the horizon, as above.
   The forger's iVRF key retention is derived from the same horizon plus
   one previous epoch (issue #339): a narrower magic window let a
   max-horizon commitment delete the current epoch's own key. Every
   producer applies the carrying filter, not just netsim (issue #361):
   the genesis simulator carried its whole pending set in whatever
   block came first, so a sparse chain whose first leader arrived past
   the deadline panicked on its own honest block; a commitment whose
   window closed is dropped and its pool produces nothing that epoch.
   The genesis simulator carries the CLI simulators' epoch bound too
   (issue #365, after #351): its keys start at period 0 and never
   rotate, so a run reaching KES-signing slots past one key's
   lifetime — or whose slot count does not fit `u64`, which used to
   wrap into a short plausible chain — is refused up front with the
   bound named, while a run that signs nothing with KES stays
   ungated; simulator liveness only, the ledger already refused
   expired keys.
2. `s` is greater than the tip's slot, `prev` is the tip hash, and `block_no` is the tip's plus one.
3. `P` is registered. `π` verifies against `C_{P,e}` at index `i` under `η_e`, with path length `⌈log2 N⌉`.
4. `y_leader < φ_f(σ_P)`.
5. **Scheme (§11).** `scheme_id` equals the id the era schedule gives for slot
   `s`, and is in the registry. The header carries exactly the credentials that
   id requires: an Ed25519 signature iff classical, and a KES signature of the
   named construction iff post-quantum. All of this is checked before any
   signature is verified.
6. `P` has a registered OC **for this `scheme_id`** that is *current at this header's slot* (§7a: a registered OC becomes current only `opcert_activation_delay` slots after the slot it landed in; until then the previous OC is current), and the header's `opcert_counter` equals the current OC's counter.
7. If the scheme is classical or hybrid, the Ed25519 signature verifies (strict) over `SignedBytes` under the OC's `classical_vk`.
8. If the scheme is hybrid or PQ-only, `start_period ≤ t < start_period + T` for that OC, and the KES signature verifies under its `kes_pk` over `SignedBytes`, for relative period `t - start_period` and, for hash KES, slot offset `s mod slots_per_kes_period`.
9. If the node is configured with a cutover checkpoint `(n, c)` and `block_no = n`, then `H("checkpoint", hash(B), hash(era schedule)) = c`.

Rule 8's "if" binds the producer and the pre-check too (issue #323): a
classical-only header has no KES period, so forging one is not refused by an
expired, unstarted or already-evolved KES key and does not spend the key's
forward-only evolution — the key catches up at the first header that signs
with it, evolution having always been signing-driven — and the parallel
pre-check (§7c) caches it without demanding an in-range period. Honest-forger
liveness only; no header the ledger refused is now accepted. A refused
evolution is likewise non-destructive (issue #329): asking either KES key
for an earlier period, or one it does not have, leaves it as it was, so a
forge attempt for a slot past the key's lifetime cannot erase the pool's
actual current period on its way to returning nothing. The producer
preflights the ledger's KES parameters against the key's own the same
way (issue #355): a scheme the key was not built for, a tree shape the
verifier refuses on path length, a period past the declared lifetime,
or an offset past the key's own slots is refused in the KES-signing
branch before evolution or any anchor reservation, so parameter drift
between a pool and a ledger cannot spend forward-only periods on a
header that cannot stand; same-depth parameters in range, which the
verifier intentionally accepts, still forge, and classical headers
stay ungated. Rotation carries the same preflight (issue #359): the
successor is generated from the forger's own parameters and adoption
is irreversible — the old key is dropped, and an anchored enrollment
burns it externally — so a ledger whose KES scheme or tree shape
drifted is refused before anything is generated, registered,
enrolled, or persisted, by the same predicate at the successor's
first position; a schedule with no KES era stays ungated.
Registration carries that shared ledger check too (issue #419),
before the genesis entry is built, with a zero-length KES period
refused on both paths — the depth predicate alone misses it for
an ML-DSA key, which has no bottom tree.
Honest-forger liveness only; in-repo forgers are built
from the ledger's own parameters, so no published number moves.
Rule 2 binds the producer the same way (issue #371): `forge` takes
`prev` and `block_no` from the ledger's tip, so a slot at or before
that tip is refused before any nonce, key, anchor, or checkpoint
work instead of spending the forward-only key on a header the
ledger refuses first (`NotAfterTip`); a competing block is forged
against a view whose tip is the parent, and an empty ledger has no
tip to be after. Builder/verifier consistency only — in-repo
callers forge in ascending slots on views whose tips are earlier,
so no published number moves.
Rule 3's path length binds the producer too (issue #399): an iVRF
key is stored with whatever `slots_per_epoch` its commitment was
prepared under, so `check_leader`, `ivrf_output`,
`count_leader_slots`, and `forge` preflight the key's shape
against the ledger's epoch — the depth rule 3 demands and a leaf
at the slot, a whole epoch's leaves for the count — before any
nonce, key, or anchor work, instead of panicking past the key or
spending the forward-only KES leaf on a proof refused on path
length; same-depth keys in range, which the verifier
intentionally accepts, still evaluate. Honest-forger liveness
only; in-repo callers prepare commitments from the ledger's own
parameters, so no published number moves.
Rule 1's horizon binds the producer the same way (issue #409):
`check_leader`, `ivrf_output`, and `forge` refuse a slot more than
`COMMITMENT_HORIZON_EPOCHS` epochs past the ledger's current epoch
— the one predicate `apply` (`TooFarAhead`) and `leader_output`
share — before any nonce, key, anchor, or checkpoint work, instead
of finalising the nonce state an epoch at a time toward a drifted
slot and spending the forward-only KES leaf on a header the ledger
refuses first; the boundary epoch still forges and applies, and
the bound is scheme-blind, as in `apply`. `count_leader_slots`
takes a supplied nonce and mutates nothing, so it stays ungated.
Honest-forger liveness only (`tests/forge_commitment_horizon.rs`).

## 7a. Operational certificates on chain

Praos puts the OC (with its cold signature) in every header. With an ML-DSA cold key that
costs 2,464 bytes per header and an extra signature check per block. Tesseract
registers the OC on chain instead:

- `register_opcert(P, OC)` is accepted only if the scheme id is registered,
  the classical key is present exactly when that scheme requires it and, when
  present, decompresses as a non-weak Ed25519 point (issue #427: an
  undecodable or small-order key can never pass rule 7's strict verification,
  so it is refused before its counter or an activation slot is consumed),
  `σ_cold` verifies under `cvk_P`, and `OC.counter` is strictly greater than
  the counter of `P`'s current OC **and** of any OC already pending for `P`
  (counters never go backwards on a branch).
  Registering a newer OC replaces a pending one that never took effect;
  a pending one whose activation slot the registration has reached is
  current first, and the newer one queues behind it (issue #286: promotion
  is otherwise lazy, run by a header from the pool, so a pool that forged
  nothing in between used to lose the due certificate outright and keep
  the old one current for another full delay).
- The new OC becomes current only after a fixed **activation delay**:
  `opcert_activation_delay` slots after the slot its registration landed in
  (genesis registrations are current at once). Until then the previous OC
  stays current — headers under the new KES key are stale, headers under the
  old one still validate. From the activation slot on, the new OC replaces
  the old one and headers signed under the old KES key are rejected.
  The delay equals the stability window in the parameter sets here, so by
  the time an OC activates, the block that carried it is settled: no allowed
  rollback can un-activate it, and every node agrees on which OC was current
  at every slot, even across rollbacks. Activation is branch-local, like
  the registration itself (§12).
  An activation slot that does not fit in `u64` is refused untouched
  (`OpCertActivationOverflow`, issue #296), never wrapped to an
  already-passed slot; an activation exactly at `u64::MAX` is accepted.

Trade-off: rotating the KES key needs an on-chain transaction *and* the
activation delay before the pool's new headers validate — and revoking a
compromised hot key takes the same delay, it is not instant. That is weaker
than the immediate revocation an earlier draft of this section claimed, and
it is the price of making "which OC was current at slot s" a function of the
chain alone rather than of when a node happened to see the registration.
(Praos's rule is weaker still in the other direction: an old certificate
stays valid until a header with a higher counter is seen.)

## 7b. Anchored hash KES: the period half on chain (issue #33)

A hash-KES signature has two halves (§4b): the slot's WOTS+ signature and its
path to the period's bottom root, which change every slot, and the period's
*anchor* (public seed, bottom root, the top WOTS+ signature on that root and
the top path), which is the same in every signature of a KES period. Votes
already send the anchor once per period (`vote::AnchorBook`). Schemes 0x06
(hybrid) and 0x07 (PQ-only) do the same for headers:

- A header's KES field is tag `2` followed by the slot half only
  (`SlotSig`: 35 WOTS+ chains and a 17-node path, 834 B at mainnet
  parameters, against 1,516 B for the full signature).
- `Registration::Anchor { pool, anchor }` (727 B at mainnet parameters) rides
  in a block like any registration. It is accepted iff it verifies
  (`hashkes::verify_anchor`) under the KES key of one of the pool's
  certificates, current or pending, *for an anchored scheme*; it is stored
  under that key and the key-relative period. The first anchor for a key and
  period wins; the same one again is a no-op, a different one is refused
  (`AnchorConflict`). Only the key holder can make a second anchor, by signing
  a second bottom root with the period's top one-time key.
- A header under 0x06 or 0x07 is checked against the anchor registered on its
  parent's branch for the current certificate's KES key and the header's
  period: `NoAnchor` if there is none, then `hashkes::verify_slot`. Together
  the two checks are exactly what `hashkes::verify` checks for a full
  signature.
- **Self-anchoring header.** If the parent's branch has no anchor for that
  key and period, the header may carry the full signature instead (tag `1`,
  as under 0x02/0x03). It is checked with `hashkes::verify`, which also yields
  the anchor the signature proves (`kes::verify_self_anchored`), and that
  anchor is registered on the branch as the header is applied, exactly as
  if a registration had carried it. If the branch already has the anchor
  the full form is refused (`AnchorAlreadyOnChain`), so a header has exactly
  one valid encoding on a given parent: the KES field is covered by the
  header hash, and two encodings would let anyone re-wrap a pool's header
  under a second hash. A forger therefore picks the form from its own
  branch (`Ledger::has_period_anchor`). Without this rule a header is
  validated before its block's registrations apply, so a pool whose only
  anchor carriers were rolled back could never publish again: its block
  bodies can carry the anchor, but its headers cannot use it
  (bench/results/anchor-eclipse.md, issue #87). With it the pool pays the
  full signature's 682 B once per branch and period
  (bench/results/anchor-eclipse-fix.md).
- Branch-local like every registration (§12): a rollback past the carrying
  block removes the anchor, and a branch that never carried it rejects the
  pool's short-form headers for that period (the pool's next header there
  self-anchors). A rotated KES key needs anchors of its own.
- No timing rule. The anchor feeds neither leader election nor the nonce, so
  registering it late only costs the pool its own blocks. Anchors for later
  periods can be computed ahead (`HashKesSecret::anchor_at`, one bottom-tree
  build; the top key signs the same root then as it will when the period
  arrives, so this is not a second use of it), and a pool knows its leader
  slots for an epoch once the nonce is fixed, so it needs anchors only for
  periods in which it leads. Genesis registration includes period 0's.

Cost at mainnet parameters: headers shrink by 682 B (2,280 to 1,598 B, 30%),
and the header is what diffuses on the latency-critical path. Each anchor costs
727 B in a block body once per pool per period. A period has about 6,480
blocks, so the headers save about 4.4 MB per period; if 3,000 pools each
registered one anchor per period that would cost about 2.2 MB of it. A pool
that forges a single block in a period pays 45 B more than it saves; from two
blocks on it saves.

In the network simulator (`netsim kes=anchored`) pools offer next period's
anchor at the start of each period, and a forger carries every known anchor
its own branch lacks, as a node's mempool re-checks transactions against its
tip. The default delivery model is one global known-anchor list offered to
every forger; under `anchors=relay` (issue #87) each pool's anchors enter
its own node's mempool at the period boundary and gossip to peers through
the registration path instead, and a forger carries only the anchors its
own node holds. Every adversary mode then produces exactly the same chains
as plain hash KES, with mean header size 1,246 B against 1,928 B at the
simulator's parameters, and no block is lost to a missing anchor. Tests:
`tests/anchors.rs` (a short-form header for a period without an anchor is
rejected and a full-form one registers it, the full form is refused once the
anchor is on the branch,
registration is branch-local and abandoned by rollback, anchors must verify
under the pool's own anchored-scheme key, a rotated key needs its own, eras
migrate under 0x01, 0x06, 0x07) and `tests/adversarial.rs` (decoding, bit-flip
sweeps and fuzzing cover the new tags).

Gap: anchors are never pruned from ledger state here; a deployment would drop
them once their period is past the rollback window.

## 7c. Parallel header pre-verification for sync

Validity (§7) is defined in chain order: each header is checked against the
state its parent leaves. Most of the cost is three checks that read that
state but change nothing: the iVRF proof (rule 3), the Ed25519 signature
(rule 7) and the KES signature (rule 8). A node catching up on a run of
blocks can run those three ahead of time, in parallel, and then apply the
run in order (`Ledger::apply_blocks`, `preverify_blocks`, `apply_block_with`).

- **What is guessed.** `preverify_blocks` works out, for each header, the
  inputs those checks would read once the headers before it are applied:
  the pool's commitment for the header's epoch (from the starting state or
  a commitment registered earlier in the run), its current certificate
  (with any pending one that has reached its activation slot), the epoch
  nonce (folded from the run's own leader outputs before the cutoff, as
  `apply` folds them), and, for a short-form header, the period anchor
  (from the state, an anchor registered earlier in the run, or one that a
  self-anchoring header earlier in the run proves). Headers are checked on
  `threads` threads, an epoch at a time, since each epoch's nonce depends
  on the epoch before. A header more than `COMMITMENT_HORIZON_EPOCHS`
  epochs past the last folded epoch ends the guessing (`apply` refuses
  it), so a far-future slot cannot make the nonce fold run long.
- **Why a wrong guess is harmless.** Each passed check is stored under a
  digest of every input it read: a lossless, length-framed form of every
  header field (not the header hash — the compact wire encoding is not
  injective over in-memory public-field headers, so an encoding alias
  such as a hash-KES offset shifted by 2^32 or a moved ML-DSA `vk`/`sig`
  boundary must not reuse a passed check; issue #308), the commitment, the
  Merkle depth and slot index, the nonce, the KES construction, the
  certificate's Ed25519 key and KES key, the relative KES period and slot
  offset, the KES parameters, and, for a short-form header, the three anchor
  fields `hashkes::verify_slot` reads (period, public seed, bottom root; the
  rest of the anchor was checked when it was registered). `apply_block_with`
  computes the same digest from the state it actually has. It skips the
  three checks only on an exact match, which means the same deterministic
  checks already passed on the same inputs. On a miss it runs them as
  `apply` does. Only `preverify` creates entries, and only for checks that
  passed. All other rules, and the order in which errors are reported,
  are unchanged: `apply_block_with` accepts and rejects exactly the blocks
  `apply_block` does, with the same errors.
- **Measured** (`examples/sync.rs`, `bench/results/parallel-sync.md`):
  2,000 headers at Cardano mainnet parameters on a 4-core cloud VM. With
  anchored hash KES the rate goes from about 15,500 headers per second in
  order to about 35,000 on 4 threads (×2.3). With full hash KES it goes
  from 8,300 to 21,900 (×2.7). Every header's check was reused. The in-order
  pass that remains costs about 4 µs per header, which caps the speed-up
  as cores are added. At catch-up batch scale — 4,000 anchored headers on a
  16-core desktop CPU, threads 1/2/4/8 — scaling still improves at 8
  threads (×3.8–3.9) but the ~4.2 µs/header in-order floor caps the
  speed-up near ×15 for that batch (`bench/results/preverify.md`).
- Tests: `tests/sync.rs`. A three-epoch chain with commitments and anchors
  in blocks and self-anchoring headers applies to the same tip and nonce
  state at 1, 2 and 4 threads, reusing every check. A tampered signature
  fails at the same block with the same error. A cache built against
  another state is never used. An empty cache is plain `apply`.
  `tests/preverify_cache_alias.rs` pins the two encoding aliases above:
  each encodes and hashes identically to a valid header, `apply` refuses
  it, and `apply_with` now refuses it with the same error while the exact
  header still hits. The strict wire decoder only builds canonical forms,
  so this was the in-memory cache contract, not a peer-wire acceptance.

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
security parameter; Cardano mainnet: 2,160). A *slot tie* — two valid blocks
for the same slot on the same parent — is broken by leader output: the
numerically smaller iVRF leader output wins, so the winner does not depend
on which block a node happened to receive first. An exact tie (the same
output on both blocks, as with one pool's equivocated blocks at one slot)
keeps the current chain, as does any other equal-length fork: switching on
every equal-length fork was tried first and the simulator showed it
tripling honest rollbacks in the default run (59 → 180, chain 333 → 328
blocks) as nodes flip-flopped between forks a single longer block would
have settled. The slot-only rule still costs rollbacks against the old
first-seen rule (see the table below: honest 59 → 75, grinding 33 → 79,
all of them 1 block deep, with common-prefix outcomes and adversary shares
essentially unchanged) — that is the measured price of making slot battles
resolve by output rather than by arrival order, which an adversary who
influences delivery order could otherwise pick the winner of. Reading a
header's leader output for the tie-break changes no state (issue #331):
the body is unauthenticated — only the pool and its commitment are checked
before the proof — so the epoch nonce is resolved non-mutatingly, with the
same semantics as the finalisation `apply` runs (a finalised epoch reads
the map, the next folds the live accumulator, later epochs fold the
cleared one, inside the commitment horizon). Before the fix the query
finalised epochs and cleared the accumulator on the ledger it was handed,
so a crafted future-epoch header with a failing proof could fix a later
nonce before the current epoch's remaining blocks fed it (Measured;
`tests/leader_output_query.rs` pins the bad-proof header leaving the
ledger untouched, valid outputs matching the mutating finalisation at
past, current, next and several-ahead epochs, and the horizon refusal).
Limits: in-memory API hardening — the one in-repo caller already computed
the output on a throwaway clone, so no chain-selection or simulator number
moves, and the owner-invoked `nonce_for` finaliser the apply and forge
paths depend on still advances state by design.

Duplicate identity in the store is exact, not the header hash alone
(issue #385, the #308/#314 sibling): the header encoding the hash
commits to is not injective over in-memory public-field headers (a
hash-KES offset past `u32`, an ML-DSA vk/sig boundary shift), and
identical body bytes can carry a different registration list (a
commitment's encoding folded into a certificate's unframed cold
signature), so a hash-only shortcut reported submissions a fresh
store refuses as `Duplicate` once the genuine entry was stored. Only
the exact header — and, for a block, a losslessly framed digest of
the exact body it was stored from, never the payload itself —
shortcuts, which needs no parent state and so survives pruning; a
different submission sharing the hash is validated on its own merits,
keeps its own error if it fails (`PrunedParent` when the parent state
is gone), and is a `Duplicate` without rewriting the stored entry if
it passes, since descendants may already have been validated against
that entry (Measured; `tests/chain_duplicate_alias.rs`). Limits:
in-memory API hardening — the strict wire decoder only builds
canonical forms, no wire or hash byte changes, and no chain-selection
or simulator number moves; the mempool's direct `include_block` still
has no ledger to validate against and keeps #314's first-record rule,
with the simulator calling it only after the store accepts.

**Genesis density rule (bootstrap only).** A node syncing from scratch
cannot trust length alone: an adversary can present a long chain that is
sparse in the slots right after the fork. `ChainStore::adopt_genesis`
therefore implements Ouroboros Genesis's density rule as an explicit
bootstrap decision, separate from the online rule above: two chains are
compared from their fork point over the `s` slots that follow it (`s` =
the stability window, 3k/f), the chain with more blocks in that window
wins, and a density tie goes to the longer chain; a full tie keeps the
current chain, and adoption still refuses a rollback deeper than `k`.
Adoption also never switches away from the finalized block (issue
#197): the candidate must descend from it, as `add` and
`adopt_heaviest` already require — vacuous at bootstrap, where the
finalized block is genesis, and binding only on a store that has
already finalized a block. Unit tests pin the behaviours (a
shorter-but-denser chain is adopted over a longer sparse one, a
density tie falls back to length, adoption respects `k`, and a
denser chain that would leave the finalized block is refused while a
descendant of it is still adopted). The rule's effect is additionally measured
directly, at ChainStore scale, in `bench/results/genesis-density.md`
(issue #174): deterministic bootstrap scenarios under two ledger seeds
compare the online rule's choice against `adopt_genesis` on real forged
headers, with hand-built branch shapes and windows chosen from the forged
slots rather than the stability window — a denser-shorter chain adopted
when `k` allows it and refused when it does not, a density tie falling back to length, a full tie
keeping the current chain, the rollback boundary exactly at `k` (and one
block deeper), and an honest chain where both rules agree. That
measurement is selection among chains the node already holds, not
candidate-chain discovery, and not the rule at stability-window scale.
Labelled honestly: this is the selection
rule a syncing node applies to chains it already holds — the network
simulator's nodes still sync by the online longest-chain rule, so no
simulator number in this section measures the density rule's effect,
and the bootstrapping *protocol* (how a fresh node obtains candidate
chains) is out of scope for the prototype.

**State pruning (settled states).** Storing the ledger state after
every block grows without bound, so `ChainStore::prune_settled` drops
the state of every *ancestor of the tip* that is more than `k` blocks
behind it: no online switch can roll back past such a block, so its
state can never be needed to validate a block on a chain the online
rule might adopt. Side-branch states are all kept — a side branch can
still become the tip through the finality gadget or the density rule
— and no switch lands on a stateless tip: `adopt_genesis` and
`adopt_heaviest` refuse a stateless candidate with a silent `false`,
and `finalize` checks its switch destination
(`FinalizeError::PrunedTarget`; a pruned ancestor of the tip still
finalizes. Issue #204, addressed: the error is argued unreachable
under the store's current invariants — blocks are never removed, and
a state is dropped only for an ancestor more than `k` behind the
then-tip, which stays stored as a deeper descendant, so the longest
chain through any target ends at a live-state block. The argument is
pinned and stress-checked (not proved) by the direct pin and
randomized sweep in `tests/chain_pruned_target.rs`; the check
stays as a fail-closed guard). The
header/parent skeleton is kept, so ancestry, heights, rollback
accounting and the density rule above still resolve for pruned
blocks, and the genesis state is kept (one state, not per-block
growth). A block whose parent's state was pruned is rejected with a
dedicated error (`PrunedParent`) rather than validated against the
wrong state — safe, because any chain through that parent would roll
back more than `k`. Unit tests pin the boundary on both sides
(exactly-`k`-behind states stay live and a fork from one still
validates and switches; older states are dropped and children on them
are rejected). Labelled honestly: pruning is an explicit operator
call, so the simulator does not call it by default and the default run
never measures it. An opt-in control (`prune=<slots>`, issue #200) makes
every node call `prune_settled()` on a cadence; measured at
`Params::small()` (k = 20, seed 0, counts aggregated over 10 node
stores), pruning dropped 2,440–2,830 of 3,601 stored blocks' states
(honest) and 1,681–2,011 of 2,657 (30% withhold, 0 releases — not a
deep-reorg test), with every outcome line identical to the matched
control, including `fin=1` cells (2,270 / 1,638 finalizations, safety
held, none forcing a rollback), tip states intact at run end, and zero
counted `PrunedParent`/`PrunedTarget` refusals
(`bench/results/settled-pruning.md`; Measured, not a storage proof).
Peras under pruning is now measured too (issue #208, same file):
matched `peras=1` cells (honest, 30% equivocate, 30% coordinate) are
outcome-identical with `prune=300`/`prune=1200` after stripping the
prune-gated lines, with the same counted-refusal zeros — but the
certification-time boost switch fired 0 times in every cell, control
included, because votes target a block behind each voter's own tip,
so a boost-driven `adopt_heaviest` switch onto or refused by pruned
territory remains unmeasured in the simulator (the unit-suite sweep
exercises plain `adopt_heaviest` under pruning).
The tip-state invariant it relies on is argued in the `chain.rs` docs,
not machine-checked (still a Gap); the `PrunedTarget` reachability
question is addressed above (issue #204) — argued from the same
invariants and stress-checked, not proved either.

**Peras certificates (`src/peras.rs`).** A Peras certificate with
post-quantum votes: hash-KES votes for one block point in one round, bound
to Cardano's chain id and the Peras tag (`src/profile.rs`), with the 3/4
quorum checked exactly (528 KB full, 272 KB short at 500 seats), or a
Telescope certificate proving more than `n_f` seats voted (128 KB short at
`n_f` = 250, 184 KB at 300; `bench/results/chains.md`). Gap: which `n_f`
Peras's safety argument tolerates is not settled here. The 500-seat
arithmetic of what `> n_f` guarantees against the exact quorum — honest-vote
floors, the conflicting-certificate bound, the prover's `n_p`, fast-path
attainability — is mapped in `docs/vote-aggregation.md` (issue #145); no
`n_f` is adopted.

**Peras weight (fast settlement, opt-in).** Ouroboros Peras answers slow
settlement not with a finality gadget but with *weight*: a block a quorum
of voters certifies counts extra in chain selection, so a certified chain
is hard to displace long before it is `k` deep. `ChainStore` implements
the selection half of that design: `record_boost` notes a certificate a
node has observed, `chain_weight` sums length + boosts along a chain,
and both `add` and the explicit `adopt_heaviest` follow the *heaviest*
chain, still bounded by the finalized block and the `k` rollback limit.
With no boosts recorded, weight is exactly length and every number below
is reproduced bit for bit — Peras is a layer on the rule above, not a
replacement for it. Boosts are sticky (a certificate once seen is not
un-seen), so weight switching does not flip-flop the way the
unrestricted leader-output rule did. The simulator's `peras=1` mode runs
the voting half with the repo's hash-KES votes: every pool votes each
round for the block `vdepth` behind its tip, a block whose exact-target
votes reach 3/4 of stake (Peras's quorum; the finality gadget uses 2/3)
is certified with a boost of 15 (the CIP-140 example value), and a node
that observes no quorum in a round enters a 3-round cooldown in which it
neither votes nor certifies. Simplifications, stated plainly: no
committee sortition (with 10 pools the committee is everyone), support
counts votes for the exact target block only, rounds are evaluated at
the next round boundary, and certificates are not carried in blocks — a
node's boost view is exactly the certificates its own delivered votes
formed.

Extreme operator parameters do not wrap these rules (issue #294):
`chain_weight` is exact in `u128` (a `u64::MAX` boost used to panic in
debug and wrap a certified chain below its unboosted length in
release), pruning compares depth by subtraction (k = `u64::MAX` prunes
nothing, where the old addition wrapped and pruned the tip's state
too), a density window past the last slot covers every descendant,
the public rollback/pruning counters saturate, and
`praos_stability_window` returns `None` when `3k/f` does not fit `u64`
instead of a wrapped window. Breaking API changes: `chain_weight`
returns `Option<u128>` and `praos_stability_window` returns
`Option<u64>`. This is operator-parameter hardening, not evidence a
peer can set an honest node's k or boost; in-repo values (k = 20 or
2,160, boost = 15) are unchanged, so no number below moves.

Unknown hashes fail closed too (issue #301): `density_after` returns
`Option<u64>` — `None` for an unknown tip or fork or a fork that is
not an ancestor of the tip, where it used to panic on the
stored-block map or silently count a stored non-ancestor fork from
the chain start — and `is_ancestor` is false when either hash is
unknown (genesis no longer counts as an unknown hash's ancestor).
The class sweep found no other unguarded stored-block lookup reaching
a bad hash. Unknown hashes do reach selection code in practice:
netsim vote blocks can be missing from the receiving node's store and
are filtered through `is_ancestor` (there the target is a stored
non-genesis block, so the old code already returned false for a
missing vote block; the genesis-ancestor case was the public API).
Stored-chain counts are unchanged.

Eligibility is judged before weight (issue #335): `adopt_heaviest`
used to pick the global heaviest finalized descendant and then refuse
it for a pruned tip state or a rollback beyond `k`, so a too-deep
boosted chain masked a shallower chain the node could actually switch
to. Selection now filters finalized descendant, present tip state, and
rollback at most `k` before the maximum, keeping the weight/length/hash
ordering. All 11 Peras simulator cells behind the numbers below
(honest seeds 0–2, 30% withhold seed 0, 30% coordinate seeds 0–2, 20%
withhold seeds 0–2, 20% coordinate seed 0; pools=10 epochs=3 delay=2)
were rerun pre/post with byte-identical stdout, so no number below
moves.

Measured on the default configuration below (seed 0, 30% adversary where
present): all-honest Peras records 1,460 certificates across honest nodes
and the tip chain ends at weight 2,513 against length 323, with the
chain outcome unchanged (75 rollbacks, common prefix held). Against the
private-chain attack the outcome is likewise unchanged (39 rollbacks,
adversary 0% — that attack already fails at 30% without Peras, so this
configuration cannot show a Peras gain there). The decisive case is the
coordinating equivocator: **Peras does not rescue it.** Honest nodes
record only 4 certificates in the whole run (792 cooldown entries):
each network half plus the adversary's equivocated vote for that half's
branch sums to roughly 65% of stake, short of the 75% quorum on *either*
branch, so the fast path stays off and the protocol falls back to plain
Praos — exactly the behaviour Peras's own analysis predicts above its
25%-adversary fast-path threshold (at 30%, only the <50% fallback
guarantee applies). Common prefix at depth 20 is violated identically
(seed 0: 6,400 disagreeing slots, adversary share 47.3%; seeds 1 and 2
repeat it — 6,396 and 6,659 disagreeing slots, shares 44.7% and 45.7%,
4 certificates each). Labelled: this closes
the Peras question for the *settlement* weakness measured in §8a's
tables as "not the fix at 30%, by the design's own terms".

**Peras settlement latency (the regime it claims).** The simulator now
measures settlement latency directly: a block is *settled* at the first
slot where every honest node holds it with at least `settle` (20)
blocks on top of it, and *cert-settled* under `peras=1` at the first
slot where every honest node holds it and each node's own view has it
either that deep or carrying a certificate boost. Latency is that slot
minus the block's own slot, averaged over the final honest chain's
blocks (the last 20 are unsettled by construction at run end in every
configuration, plain runs included). In the regime Peras claims —
adversary below 25%, honest nodes converging on one chain — the fast
path pays as designed (3 epochs, depth 20): all-honest, depth-only
mean latency 450.2 slots (median 455) falls to 272.6 (median 310)
with certification, and 146 of 323 final-chain blocks are cert-settled
before reaching depth (seeds 1–2: 412.7→249.1 and 434.7→265.1, 162
and 153 early). Against a 20% private-chain adversary the gain holds:
551.7 (median 552) → 306.0 (median 168), 130 blocks early (seeds 1–2:
555.7→307.6 and 524.9→309.2, 132 and 129 early); outcomes are
otherwise unchanged (common prefix held, adversary share 0%). The
boundary is the network, not just the stake: a 20% *coordinating*
equivocator still splits the honest nodes into halves whose branches
each reach only ~60% of stake with the adversary's equivocated vote —
under the 75% quorum — so only 54 certificates form, 6 blocks are
cert-settled early (mean 671.8 → 626.7), and common prefix at depth 20
is violated anyway (4,001 disagreeing slots, seed 0). Labelled: the
latency gain is measured for converging networks inside Peras's
claimed regime; certification is not a partition defence at any stake
measured here, and "cert-settled" is this simulator's operational
definition (depth-or-boost in every honest view), not a proof that a
certified block can never be displaced — chain selection still bounds
every switch by `k`.

**Finality latency (the gadget's regime).** The same metric now runs
under `fin=1`: a block is *fin-settled* at the first slot where every
honest node's finalized block is that block or a descendant of it.
In the converging regime the gadget pays far more than Peras's
certificates, because a 2/3 vote needs only a few rounds (20 slots
each, vote depth 2) where depth-20 settlement needs ~450 slots of
chain growth (3 epochs, depth 20): all-honest, depth-only mean
latency 450.2 slots (median 455) falls to 60.3 (median 52) under
finalization, and every one of the 319 fin-settled final-chain blocks
was finalized before reaching depth (seeds 1–2: 412.7→55.6 and
434.7→58.5, 353 and 331 blocks, all early). Finalization also settles
blocks depth cannot reach by run end (319 of 323 fin-settled against
303 depth-settled, seed 0). Against a 20% private-chain adversary the
gain holds: 551.7 (median 552) → 70.6 (median 61), 257 blocks early
(seeds 1–2: 555.7→70.4 and 524.9→66.7); against a 30% plain
equivocator, 621.2 → 77.3, 230 early. Finality safety held in every
run in this sweep (no two honest nodes ever finalized conflicting
blocks). The partition boundary differs from Peras's in kind, not
just degree: a 20% *coordinating* equivocator leaves each half short
of the gadget's 2/3 as well (the larger half plus the adversary's
equivocated vote sums to ~64%), so neither half can finalize its own
branch — finalization stalls at the fork (only the pre-split prefix
fin-settles for every honest node: 82, 8 and 125 of ~250 final-chain
blocks across seeds 0–2, means 211.6 / 53.8 / 316.6) and finality
safety still holds, but common prefix at depth 20 is violated anyway
on the unfinalized suffix (4,001 disagreeing slots, seed 0): the
gadget pins what it finalizes, it does not make the two halves
converge. At 30% coordinating, only 3 pre-split blocks fin-settle
(seed 0) and safety still holds; the known safety break remains the
45% case in the test suite, where both halves pass 2/3 with the
adversary's help and finalize conflicting branches. Labelled:
"fin-settled" is this simulator's operational definition (every
honest node has finalized a descendant), the latency gain is measured
for converging networks, and under partition the gadget trades
Peras's silent fast-path shutdown for an explicit stall — safety
kept, liveness lost — while the underlying Praos split is untouched.

**Network simulation** (`src/bin/netsim.rs`, `Params::small()`: 10 pools,
3 epochs of 2,400 slots, f = 1/20, k = 20, stability window 3k/f = 1,200
slots; blocks arrive 2 slots after they're forged). Common prefix is checked
on **every slot**, at depth `settle` (default `k`): no honest node may roll
back more than `settle` blocks, and every honest chain minus its last
`settle` blocks must be a prefix of every other honest chain.

Default run (`seed=0`, depth 20, nodes refuse rollbacks deeper than 20):

| Scenario | Honest rollbacks (deepest) | Common prefix at 20 | Adversary share of honest chain |
|---|---|---|---|
| All honest | 75 (1 block) | held | n/a |
| 30% private-chain attack | 39 (1 block) | held | 0% (stake 30%) |
| 30% equivocating | 549 (2 blocks) | held | 32.5% (stake 30%; 114 equivocations, see below) |
| 30% coordinating equivocation (`cross=200`) | 27 (1 block) | **VIOLATED** | 47.3% (stake 30%; 91 equivocations, see below) |
| 30% grinding the nonce | 79 (1 block) | held | 29.1% (stake 30%) |

**The private-chain attack** (`mode=withhold`, the default mode) forks from
its best tip, extends a private chain while ignoring honest blocks, and
releases it once it is longer than every honest chain *and* honest nodes
would have to roll back at least `target` blocks to follow it. It restarts
when it falls 3 blocks behind. Released blocks arrive in one slot, so it
also has a network advantage. Blocks it never releases are lost, so a
failed attack costs it its whole share, as in the 30% row.

To show the harness can detect a broken run, the sweep below lets nodes
roll back up to 40 blocks (`k=40`), so a violation of the `settle` depth is
observed rather than refused. Four seeds each (`seed=1..4`); a range is
min to max:

| Adversary stake | Depth 6: runs where common prefix held | Depth 20: runs where it held | Adversary share of honest chain (depth 20) |
|---|---|---|---|
| 0% | 4 of 4 | 4 of 4 | n/a |
| 20% | 2 of 4 | 4 of 4 | 0% |
| 30% | 0 of 4 | 3 of 4 | 0% to 9.9% |
| 45% | 0 of 4 | 0 of 4 | 34.6% to 59.0% |
| 60% | 0 of 4 | 0 of 4 | 79.4% to 99.1% |

What this shows, and what it doesn't:

- The simulator now detects violations. A majority attacker breaks common
  prefix at any depth tried, and `tests/netsim.rs` checks that a 60% attacker
  breaks it at depth 6 while an honest network keeps it.
- Settlement depth has to grow with the adversary's stake and the network
  delay, as the Praos analysis says. With a 2-slot delay, depth 6 does not
  survive a 20% attacker, and depth 20 failed once in four runs against 30%
  (a 21-block reorg). That is why mainnet uses k = 2,160, not tens of blocks.
  Nothing here says Praos's bounds hold for Tesseract with these parameters;
  that needs the security argument of §10, not a simulator.
- Near half the stake, the attacker's share of the chain exceeds its stake
  (up to 59% at 45%), so chain quality fails too.
- Rule 7.1 under real forks: registrations ride in blocks and land only on
  branches that carry them. The stability window is 1,200 slots (about 60
  blocks) against a rollback limit of 20, so a registration that counts has
  settled deeper than any reorg nodes accept.

The equivocating adversary (`mode=equivocate`) forges two different blocks
for every slot it leads, which requires a cloned KES key state, since the
hash KES refuses to sign one slot twice. It shows each half of the network a
different one, and gossip shows everyone both a few slots later. The rival
block carries the same registrations in reverse order plus a payload the
original does not have — blocks have an opaque payload field standing in
for transaction data, committed by the body hash like the registrations —
so the two bodies differ in every slot the adversary leads, not only while
a registration is in flight. (An earlier version of this mode could only
vary the registration order, and since the mempool drains on inclusion it
almost never fired: 0 equivocations in the default run.) Now it fires on
every led slot: 114 equivocations in the default run, 112 and 140 with
`seed=1` and `seed=2`. Common prefix held in all three. The equivocator's
share of the honest chain is 32.5% (30.8% and 36.5% with the other seeds)
against its 30% stake, and honest nodes roll back 549 to 668 times (at most
3 blocks deep) against 75 in an all-honest run: it costs the network churn,
not safety, at this stake. An earlier version reported 3.0% (0.4%): the
adversary's own node never received its twin's rival, so after its first
lost race it kept forging on a branch nobody followed. Its node now stores
both of its blocks. That is one adversary shape at one stake level, not a
bound on equivocation.

The coordinating equivocator (`mode=coordinate`) is that smarter shape.
It splits the network into two halves by node index and, for every slot
it leads, forges one block on *each half's own current tip* — so each
half keeps building on the adversary's branch for that half — and it
times the release of its own blocks: a block reaches its own half after
the normal 2-slot delay and the other half only after a further `cross`
slots. (Honest gossip is unchanged; honest blocks built on a twin are
simply unusable by the other half until the twin itself arrives.) The
`cross` window is the adversary's assumed network capability, and the
result depends on it sharply (default run, `seed=0`):

| `cross` | Honest rollbacks (deepest) | Common prefix at 20 | Adversary share |
|---|---|---|---|
| 20 slots | 362 (4 blocks) | held | 35.5% (131 equivocations) |
| 50 slots | 279 (8 blocks) | held | 36.3% (129 equivocations) |
| 200 slots | 27 (1 block) | **VIOLATED** | 47.3% (91 equivocations) |

At `cross=200` common prefix at depth 20 was violated in all three seeds
tried (0, 1, 2): the halves' pruned chains disagreed for 6,396–6,659 of
the 7,200 slots, and the adversary's share of the reported honest chain
was 44.7–47.3% against its 30% stake. The violation is a *persistent
split*, not a deep reorg — the deepest single rollback across the three
seeds was 8 blocks (1 in the default seed): once the halves diverge,
the slot-tie rule cannot heal them (the twins carry the *same* leader
output, so neither ever wins the tie), each half keeps its own branch,
and neither ever rolls back onto the other within the run. At shorter windows the
fork heals, but at a cost the plain equivocator never imposed: hundreds
of rollbacks and an adversary share above its stake. One adversary
shape, one stake level, one delay model — not a bound on equivocation,
and the 200-slot cross-release capability is an assumption, not a
measurement of any real network. §8c maps a cited slashing result
(arXiv:2609.30509): it gives no general guarantee once a rational
coalition reaches its coordination threshold, but it does not compute
that threshold here or decide whether slashing would deter a rational
counterpart of this 30% fixed-strategy shape.

**Mempool and re-submission** (`src/mempool.rs`): registrations reach block
bodies through a mempool. A pool submits a registration once; the first
block to carry it drains it; if that block is rolled back, the registration
is re-broadcast, unless the same registration also landed on the chain that
replaced the block (the equivocating twin case). A re-submitted commitment
that misses rule 7.1's settlement window is still lost. No default run
above needed a re-submission. (The equivocate delay=6 figures an earlier
draft quoted here — 10 re-submissions across 96 rollbacks — no longer
reproduce on current main under either mempool model: the shared-mempool
binary at 56a9161 already reports 0 re-submissions and 628 rollbacks in
that scenario, a drift from the PR #71-era simulator changes. At seed 1
the same scenario does exercise the path: 18 re-submissions, 2 of them
recovered by the submitting pool's own node, common prefix held.)
The simulator's mempools are per node (issue #76): a submission enters
the submitting pool's own node mempool and gossips to peers after the
network delay, a node's mempool records a carrying block only when the
block enters that node's own chain, and only a node whose chain lost
the block re-broadcasts it. The two recovery scenarios above were
re-measured side by side against the shared-mempool binary
(bench/results/per-node-mempools.md): every outcome figure is
unchanged; the late scenario's re-submission is now a real re-queue by
the one node that held the carrying block, where the shared mempool's
was pending-presence only.

A gossip-layer eclipse of one pool's node (`eclipse=<pool>`, issue
#79; bench/results/gossip-eclipse.md) leaves both scenarios' chain
outcomes unchanged — the eclipsed pool carries its own registrations
in its own blocks, and its own node performs the re-queues that
peers performed under gossip (2 of pool 1's registrations in the
equivocate scenario, 0 gossip deliveries) — but combined with
`late=` it removes the recovery path entirely: the withholder's
timely carrying block existed only because gossip had delivered the
commitment to it, and eclipsed, the commitment never lands at all
(0 re-queues; the pool's 50 epoch-2 blocks invalid, as under `miss=`).

The KES period-anchor path has a per-node delivery model too
(`anchors=relay`, issue #87; bench/results/anchor-eclipse.md): at the
period boundary the next-period anchor enters the submitting pool's
own mempool and gossips to peers through the registration path, and a
forger carries only the anchors its own node holds. `aeclipse=<pool>`
cuts that pool's anchors from leaving its own node (registration and
block gossip untouched). Measured: the relay control reproduces the
default global-anchor model's chain outcomes in an honest run, the
equivocate recovery scenario and the late scenario — the honest run
byte-identical, the other two identical in chain length, rollbacks,
common prefix and settlement, with intermediate counters differing
(the delayed per-node delivery changes which blocks carry which
anchors). As first measured, the eclipse starved the eclipsed pool in
the honest and equivocate scenarios — a header is validated against the
state before the carrying block's own registrations apply, so once the
pool's only anchor carriers strand on a rollback every header it forges
is invalid for want of its own anchor and is never published — while the
late scenario's chain outcome was unchanged: the pool's own blocks keep
carrying its anchors inside their bodies, and peers' rollback re-queues
of them are not cut. Self-anchoring headers (§7b) remove the lockout:
with them the eclipsed pool keeps its control output in all three
scenarios ([9, 18, 10], [6, 9, 6], [42, 48, 0]), no forgery is invalid
for want of an anchor, and the honest chain, rollbacks, settlement and
adversary share match the relay control
(bench/results/anchor-eclipse-fix.md).

Registration gossip is optionally a relay rather than a single hop
(issue #95; bench/results/multi-hop-gossip.md): netsim `hops=<h>` lets
a registration advance one hop per delay step — the originating send
(epoch-boundary submission or rollback re-gossip) is hop 1, and a
recipient of a hop-k delivery with k < h re-sends it, arriving
`delay` slots later at its own peers. A node forwards a registration
it received at most once per propagation, keyed on the mempool's
registration identity; a rollback re-gossip starts a fresh propagation
with a fresh hop budget. Relay sends take the same recipient rule as
originating sends, so `fanout=<f>` bounds them too and `eclipse=<pool>`
still cuts both directions. Measured: every chain-level outcome —
chain length, common prefix at depth 20, pool-1 blocks per epoch,
invalid forgeries, rollbacks, settlement, adversary share — is
unchanged at h = 1, 2, 3 in the honest, late, equivocate-recovery and
eclipse+fanout=2 scenarios. What moves is the recovery traffic: in a
fully connected mesh the relay copies are duplicates the mempool
dedupes, while under `fanout=2` the re-submission load the bound
leaves behind (41 vs 18 in the unbounded control) falls to 10 and 9 at
h = 2 and 3 as relay generations reach nodes the direct send missed.
The re-submission counts that do move — late 1 → 0 at h=2, equivocate
18 → 1 at h=3 — are reported at the smallest h where they change; the
mechanism (relay raises the number of nodes holding a registration at
rollback time, so the re-queue is not needed) is conjectured, not
instrumented. With `hops` absent, or h = 1, no re-send ever fires:
output is byte-identical to the single-hop model, regression-pinned.

The grinding adversary (`mode=grind`) prices each block it leads before the
nonce cutoff: its next-epoch iVRF key is already committed (rule 7.1) and
its stake already snapshotted (rule 7.0), so it can only choose whether its
nonce contribution counts. It dropped 36 blocks and finished just under its
stake share (29.1%). In this configuration the greedy one-block-at-a-time grinder
does not pay; that is one strategy at one stake level, not a bound on
grinding in general.

The lookahead-aware adversary (`mode=lam`, threat model A7, issue #65)
computes its withholding from its own known epoch schedule instead of a
fixed heuristic: once the epoch nonce is fixed it enumerates its own
leader slots, and weighted interval scheduling picks the non-overlapping
set of withholding segments (fork at one own slot, release at a later
one) with the highest expected displaced honest blocks, publishing
honestly outside segments. Measured on the default configuration above
(`bench/results/lam-withholding.md`, seeds 0–2 at each stake): at 30%
stake it finished above its stake in all three seeds (31.0%, 34.0%,
31.5%; 29–32 segments per run) against the private-chain baseline's
0.0%, 0.0% and 18.5%; at 20%, above stake in two of three (22.0%,
19.3%, 25.2%); at 5%, within noise of its stake (6.5%, 4.3%, 4.7%) —
Cai's 5% headline is not reproduced in this model. Common prefix at
depth 20 held in all nine LAM runs: at these parameters the edge is a
chain-quality effect, not a settlement break, and its cost shows up as
honest rollbacks (123–159 at 30%, against 75 all-honest). Two labels:
the plan prices honest production at its expected rate — a documented
adaptation of Cai's mapping, not his exact optimal strategy — and the
baseline comparison is not floor-symmetric (the private-chain attacker
is all-or-nothing and usually scores 0%, while LAM's floor is honest
publication), so LAM's margin over *its own stake* is the
like-for-like figure.

These are tests of the implementation, not security proofs.
Partial-release selfish-mining variants beyond the LAM plan above, and
adaptive corruption, are future work.

### 8b. Finality gadget with post-quantum votes (`netsim fin=1`)

A GRANDPA-style gadget on top of chain selection, used to test the voting
rule that §9 needs for Midnight and that Peras-style settlement needs for
Cardano.

The portable weighted-certificate verifiers (Peras plain, short and
Telescope; GRANDPA full and short) fail closed on a malformed committee
before counting votes (issue #290): exactly one weight per seat, a nonzero
total, and a sum that fits `u64`, else `BadCommittee`. Before this, a zero
total certified an empty Peras certificate and an empty GRANDPA
justification, a truncated weights vector dropped seats from the quorum
denominator, and a wrapping sum shrank it. Weights remain the verifier's
own input, so this is boundary hardening, not evidence an attacker can
rewrite an honest ledger's committee; every in-repo weighted committee uses
weight 1 per seat, so no published number moves. The signing wrappers apply
the same checked total before touching the key (issue #353), so a malformed
committee cannot spend a forward-only one-time KES key on a Peras vote or
GRANDPA precommit every verifier would refuse; an individual zero weight
stays valid.
The certificate parameters themselves fail closed the same way (issue
#304): ALBA/Telescope `u = 0`, Telescope `n_p = 0`, and a zero full-cert
quorum are refused by prove, verify, search and the wire decoders — before
this an empty certificate passed vacuously and `n_p = 0` panicked on the bin
modulo. The choosers never emit these values, so no published number moves.
The choosers' own loop bounds survive extreme caller caps too
(issue #306): an infeasible ALBA request at `r_cap = u32::MAX` returns
`None` instead of saturating its retry doubling into an endless loop,
and the Telescope chain-length bound saturates instead of overflowing
`8 * n_p`. Ordinary chosen parameters are unchanged. The Telescope
scan also ends where it provably can (issue #375): it jumps to the
first chain length the soundness skip admits instead of walking the
skipped prefix (the whole saturated bound when `n_f / n_p` rounds to
1 in `f64`), returns `None` once even `q = 1` needs more starts than
the cap — a longer chain succeeds no oftener — and refuses a zero
start cap, which a zero reliability target used to slip past into a
one-start `Some`. The pruned scan is checked against the old one over
a grid, with ordinary parameters unchanged; that is not a work
bound, since a request that stays feasible at the cap for very many
chain lengths still scans them. The Telescope
search itself allocates nothing sized by those dimensions either
(issue #357): bins are sparse, keyed only by the bins seats occupy,
and the path grows as the chain does, so a hand-built huge `n_p` or
`u` no longer panics on a dense preallocation before any work —
with the ordinary search order, chain and work count unchanged. That
is not a work bound: a chain that actually survives many steps still
costs that work. The search is iterative too (issue #363): an
explicit stack replaces one call frame per chain step, so a
hand-built chain that survives 100,000 steps returns instead of
aborting on stack overflow, again with the search order, chain and
work count unchanged — and still not a work bound. The success
model returns at those dimensions too (issue #367): at most 100,000
chain steps it is the direct iteration exactly, and past that a
Fatou-coordinate jump computes the huge chain's small probability
instead of looping `u` times, checked against direct iteration at
feasible large `u`; values up to 100,000 steps, including the
pinned chosen controls, are unchanged. The search admits only seats
its chain can reference too (issue #372): a chain seat is a 2-byte
wire reference, so seats past `u16::MAX` are filtered out rather
than searched — a committee past 65,536 seats otherwise got `Some`
certificates the verifier refused and the encoder could not write,
in the plain and both Peras Telescope forms. Filtered, not refused
whole, so one unreferenceable vote does not cost a certificate the
in-range votes can still make; the verifier already refused every
such certificate, so this is builder/verifier consistency; no
measured committee is anywhere near the bound, so no published
number moves.
The ALBA lottery tail allocates nothing sized by the caller either
(issue #379): the binomial tail used to build a factorial table of
`n + 1` floats, so a huge hand-built `n` panicked on capacity overflow
and `n = usize::MAX` wrapped the length to zero, while the failure
probability taken as `1 - exp(tail)` was NaN whenever rounding put the
exponential above 1 — already at p = 1/2, `u = 1`, `n = 50` — so the
chooser refused feasible parameters and a zero-bit request revealed
297 votes instead of 1. The smaller side of the mode is now summed
directly from an allocation-free term seed (a ratio product for a small
side, the Stirling series in Kullback-Leibler form otherwise) with a
geometric stopping bound, the failure comes from the lower tail itself,
and the rounded integer threshold never exceeds the bisected
probability. Checked against the old table over a grid and against exact
integer tails, with every published lottery `u` and round count
unchanged; that is not a work bound, since a `u` near the mode of a huge
`n` still sums on the order of the standard deviation in terms and the
chooser still scans `u` upward. The Telescope model helpers keep the
formula's meaning at hand-built degenerate fields too (issue #381): no
starts or a filter that never passes is -inf soundness and certain
failure, `u = 0` drops the ratio term, no adversarial seats is -inf, no
bins against positive seats is the vacuous +inf bound with a chain that
never succeeds — no NaN from any public combination, checked over a
2,880-point grid, with ordinary and chosen values unchanged.
Zero divisors and empty sessions fail closed the same way (issue #312): a
committee with `rounds_per_period = 0` is refused by cast, both vote
verifiers and `anchor_for` through one checked position helper, spending no
one-time key; an AURA session with no authorities or `turns_per_period = 0`
has no author or key position, so sealing and header checks refuse it; and
`kes_period_of` returns `None` for a zero period length. The plain-`u64`
epoch/slot accessors keep their `params_sane` nonzero-length precondition
rather than inventing epoch 0. Hand-built public-field configs only — decoded
genesis was already sanity-checked — so no published number moves.

- **Votes.** Every `round` slots (default 20), each pool signs a real
  hash-KES vote (`src/vote.rs`) for the block `vdepth` blocks behind its tip
  (default 2). Votes gossip with the block delay, and every recipient
  verifies them.
- **Finalization.** A node finalizes the highest block whose voters hold more
  than 2/3 of stake, among the last three rounds' votes. A vote for a block
  counts for all its ancestors. Each seat's first vote in a round counts;
  a later verified vote for a different block in the same round increments
  the equivocation counter, but the simulator does not retain the pair as
  portable evidence.
- **Effect on chain selection.** The node's chain then never leaves the
  finalized block. `ChainStore::finalize` switches to the longest chain through
  it if needed, and a longer branch that does not contain it is kept aside
  (`Added::ConflictsWithFinal`).
- **What is checked.** Finality safety, on every slot: no two honest nodes
  hold conflicting finalized blocks.
- **Adversary.** Under `mode=coordinate` the adversary also equivocates its
  votes. Each half of the network gets a vote for its own branch, the second
  signed by a cloned vote key, because the hash KES refuses a second vote in a
  round. The other half sees each vote only after the `cross` window.

Results, 10 pools, 3 epochs:

| Run | Finality safety | Finalized height, honest nodes (min / max) | Longest honest chain |
|---|---|---|---|
| no adversary | held | 319 / 319 | 324 |
| coordinate, 30% | held | 3 / 243 | 245 |
| coordinate, 33–39%, seeds 0 and 1 | held | 0–5 / 250–268 | 254–270 |
| coordinate, 41% and 45%, seeds 0 and 1 | **VIOLATED** | 224–247 / 266–276 | 269–279 |

What the numbers show:

- **The threshold is the stake arithmetic.** The adversary is pool 0, and the
  nine honest pools split 4 (even indices) against 5 (odd). A half finalizes
  its own branch once its honest stake plus the adversary's passes 2/3. For
  the smaller half, `4/9 (1 - a) + a > 2/3` needs `a > 0.40`, and the
  violations start exactly there.
- **Below the threshold** the larger half finalizes its branch and the smaller
  half stalls (min finalized height 0–5): a loss of liveness, never of
  safety.
- **Against the theory.** GRANDPA's bound is 1/3 of stake for an adversary
  that splits the honest stake evenly. This network's uneven split is why the
  break comes at 40% here and not at 1/3. The even split itself is measured
  below (issue #196).

Even split, 11 pools, 3 epochs (the adversary is pool 0, so the ten honest
pools split 5 against 5 by node-index parity; full table in
bench/results/even-split-edge-196.md):

| Run | Finality safety | Finalized height, honest nodes (min / max) | Longest honest chain |
|---|---|---|---|
| coordinate, 30% and 33%, seeds 0 and 1 | held | 5–32 / 5–32 | 234–265 |
| coordinate, 1/3 and above (to 40%), seeds 0 and 1 | **VIOLATED** | 226–258 / 228–266 | 232–268 |

- **The even-split break lands at the 1/3 bound.** Each half finalizes its
  own branch once `(1 + a)/2 > 2/3`, i.e. `a > 1/3`, and the runs flip
  between 33% (held) and 1/3 (violated) on both seeds. At exactly 1/3 the
  simulator still violates: honest-stake truncation leaves per-half support
  3 stake units above 2/3 of the actual total, so the simulator's edge sits
  a hair below the real-arithmetic bound, by exactly the computed margin.
- **Below the even-split edge, both halves stall together** (min finalized
  height equals max in every run: the shared prefix finalizes, then neither
  half reaches 2/3) — a symmetric liveness loss, unlike the uneven split
  above, where the larger half keeps finalizing.
- **Without an adversary**, finality trails the tip by about 5 blocks (vote
  depth 2 plus the round and gossip delay).

Gaps:

- Votes go to everyone, and nothing re-broadcasts, so a stalled half never
  catches up. GRANDPA's round structure (prevote, precommit) and catch-up
  messages are not modelled.
- Finalization uses full votes, not an ALBA certificate: 10 pools are far too
  few for ALBA at 128 bits.
- There is no retained equivocation-evidence bundle and no slashing for
  the counted later different-block votes. See §8c for the cited mapping
  (arXiv:2609.30509): its result is conditional on a rational coalition
  reaching a coordination threshold that is not computed for the 41% and
  45% runs above, so it decides neither that slashing would close them nor
  that it would fail to.

### 8c. Equivocation evidence and slashing — what arXiv:2609.30509 does and does not show

Issue #140. A labelled mapping, not a mechanism: this section adopts no
slashing design, parameter or economic claim (those are Kyle gates), and it
changes no Measured number or label elsewhere in this spec. Its only job is
to separate the paper's conditional result from the measured runs:
algorithmic slashing alone gives no general economic-security guarantee
at or above the paper's coordination threshold, while whether slashing
would deter rational counterparts of Tesseract's measured coalitions —
whose position relative to that threshold is uncomputed — remains
unmodelled.

**The source (Cited).** Hao Chung and Chen-Da Liu-Zhang, "Too Late to
Slash: Coordinating a Risk-Free Equivocation Attack" (arXiv:2609.30509,
cs.GT/cs.CR, v1 2026-09-24, https://arxiv.org/abs/2609.30509). The model,
as stated in the paper: validators are honest or rational — rational means
utility-maximising, with no prior over types (§3.1). Def 2.1 is a general
evidence-and-slashing mechanism whose penalty takes effect only when a
transaction invoking it executes in a finalized block; the concrete
baseline in §3.1 is narrower, a validator's signatures on two individually
valid, conflicting blocks in the same context. For a fixed strategy space,
the monopoly threshold q_M is the smallest coalition weight that can with
probability one jointly finalize every conflicting pair and include or
exclude specified transactions (Def 2.2; computational variant,
Remark 2.3). The coordination threshold q_coord is that threshold for the
paper's restricted admissible strategy space (§3.1), not automatically the
same number for another strategy space. Registration signs only a
statement of intent — no double-signing evidence and no baseline
collateral — and coordination aborts below q_coord and activates at or
above it (§3.2). Under a timely-execution assumption (Assumption 3.2),
Theorem 3.3 gives an ex post Nash equilibrium for every type profile:
utility 0 below q_coord and ε for any modelled ε > 0 at or above it; on
prescribed play no rational validator is slashed during the modelled
interval, and a nonempty at-or-above-threshold rational set attacks and
completes its required full-stake withdrawals (negligible-error variant,
Remark 3.4). Corollary 3.5's strict incentive to join is likewise only
the at-or-above-threshold case. The extensions retain the result only
under added conditions: Theorem 4.1 needs deposits at least the other
validators' combined reporting-reward budgets and no fork at Close;
Theorem 4.4 needs honest-stake safety and collateral D ≥ 2ε, in an
equal-weight setting with unlinkable accounts and stated timing
assumptions. The authors' own scope limits (§1.1): an idealised
construction requiring a monopoly-threshold coalition, with more
consensus power than needed merely to violate safety; slashing may still
be useful against honest but careless operators; social slashing is out
of scope; no deployable attack is intended. Token toxicity is not
modelled (§1.2).

**Mapping to §8a (Praos-style block equivocation).** Point by point:

- **The equivocation shape — Cited correspondence, different adversary
  model.** §8a's `mode=equivocate`/`mode=coordinate` forges two
  conflicting blocks per led slot (a cloned KES state, since hash KES
  refuses a second signature); the paper's baseline evidence is signatures
  on two individually valid, conflicting blocks in the same context
  (§3.1), though the simulator builds no such evidence object. But the
  simulator's adversary is a
  fixed-strategy Byzantine shape with no utility and no stake at risk,
  while the paper's is a rational maximiser choosing among admissible
  strategies. The paper's equilibrium neither describes nor predicts the
  measured runs, and the measured runs do not test the equilibrium.
- **Stake at risk and slashing — Gap.** Tesseract uses stake weights, but
  states no bonded amounts, builds no block-equivocation evidence object,
  and has no slashing or penalty path; the
  repo does not state Cardano's or Midnight's economic rules, so none are
  assumed here. The paper's entire result is conditional on a slashing
  mechanism existing (Def 2.1); Tesseract instantiates none.
- **Risk-free solicitation — Gap.** The paper's key step: intent
  registration is risk-free (no evidence), so rational validators can learn
  whether enough others will join before any equivocates (§3.2). The
  simulator's coordinate mode pre-splits the network by node index and a
  `cross` window — coordination is assumed, never revealed risk-free. No
  counterpart channel exists in the repo.
- **The coordination threshold — Gap; the §8a violation's position is
  uncomputed.** The §8a `cross=200` result (common prefix violated in all
  three seeds, adversary share 44.7–47.3% against 30% stake; Measured,
  under an assumed 200-slot cross-release capability) shows one adversary
  sustaining conflicting branches, but q_coord is defined via joint
  finalization of every conflicting pair plus inclusion and exclusion of
  specified transactions for a fixed strategy space (Def 2.2, §3.1), and
  no such threshold is computed for Tesseract's parameters. The 30% run
  therefore cannot be placed below, at or above it. The violation is
  Measured under an assumed capability, not an equilibrium outcome.
- **Censorship and withdrawal — not applicable.** The paper's coalition
  censors stake-confiscating transactions and withdraws in the modelled
  episode (§3.2). Tesseract has no penalty transactions to
  censor and no stake-withdrawal path; nothing in the repo corresponds.
- **What follows for a reader — Cited.** At or above q_coord, Theorem 3.3
  and Corollary 3.5 deny a general deterrence guarantee for algorithmic
  slashing in the paper's model. Below q_coord the prescribed coordination
  aborts before equivocation; the paper does not claim a successful
  attack, a profit, or a failure to deter there. The §8a results must
  therefore be cited neither as closable by adding slashing nor as proven
  unclosable by it: the threshold and any rational response are
  unmodelled. The paper changes no Measured number here.

**Mapping to §8b (GRANDPA-style vote gadget).** Point by point:

- **The evidence — analogy and Gap.** §8b retains a seat's first vote in a
  round and counts a later verified vote for a different block; it does not
  retain the pair, and a different block need not be on a conflicting
  branch. The hash-KES one-time guard is the first line of defence
  (`src/vote.rs`). Def 2.1 is general enough that a designed mechanism
  could define vote evidence, but the paper's §3.1 baseline is signatures
  on two conflicting blocks, so two votes are not that baseline evidence
  as stated. Section 2.1 gives a BFT quorum certificate as a possible
  finality certificate, not a requirement or an instantiation of this
  gadget.
- **The §8b gap — Cited limit, not a Tesseract outcome.** The missing
  evidence bundle and slashing path are the kind of mechanism the paper
  bounds, but only conditionally: Theorem 3.3 says algorithmic slashing
  alone does not guarantee economic security proportional to bonded stake
  if rational weight reaches q_coord, and Theorems 4.1 and 4.4 add the
  conditions stated above. It does not show that adding slashing would
  fail for the measured 41% and 45% coalitions, whose position relative
  to q_coord is uncomputed, nor that it would succeed.
- **Threshold arithmetic — not applicable as an equality.** §8b's measured
  safety breaks at 41% and 45% adversary stake are the 2/3 quorum
  arithmetic of the vote rule under an uneven honest split (Measured,
  §8b table; no continuous 41–45% range was measured). The paper's
  q_coord is a minimum weight for joint equivocation plus transaction
  inclusion and exclusion in its strategy space (Def 2.2, §3.1). Related
  quantities, different definitions; no numerical equivalence or ordering
  is claimed.
- **Rational vs Byzantine — Gap.** netsim's `mode=coordinate` adversary is
  a fixed strategy; the paper's equilibrium requires rational validators
  choosing among admissible strategies under a utility function (§3.1,
  §3.3). The repo models stake weights, but no validator utility or bonded
  amounts.
- **Timely coordinated execution — Gap.** Assumption 3.2 (prescribed
  transactions finalize on time on every branch) is a premise of Theorem
  3.3; nothing in the repo tests or instantiates it.

**Applicability limits.** The paper is about economic security under
algorithmic slashing, not consensus safety: every Measured number,
parameter and label in §8a and §8b stands unchanged. The mapping is
model-level — the paper leaves the network abstract and covers
synchronous, partially synchronous or asynchronous instantiations only
when they satisfy its stated properties, with thresholds that may depend
on the network model (§2.1). Its thresholds and assumptions are not
Tesseract's parameters (10 pools, f = 1/20, k = 20 are simulator objects,
not the paper's). The paper's own limits apply with it (Cited, §1.1):
idealised construction, monopoly-threshold coalition required, social
slashing out of scope, no deployable attack intended; the authors still
allow slashing a role against honest but careless operators, and token
toxicity is not modelled (§1.2). Any slashing
mechanism, penalty amount, deposit or economic parameter for Tesseract or
Midnight would be a design choice — a Kyle gate — and this section adopts
none. Research-seat note: issue #138 records the same source.

## 9. Midnight

Midnight is a Substrate-based partner chain. It uses AURA (round-robin block
production) and GRANDPA (finality votes). Block producers come from
governance-chosen validators and registered Cardano SPOs, and at the time of
writing only permissioned validators produce blocks.

- **Block production.** AURA's leader schedule is public, so it does not need a
  VRF; the seal's signature is what must change. Tesseract's iVRF would add
  *private* leader selection, which protects leaders from targeted
  denial-of-service attacks.
- **Seals (`src/aura.rs`).** The seal, the header's last digest item, is a
  hash-KES signature over `bind(chain, MidnightAura, [pre_hash, slot])`,
  and Substrate's header checks stay: seal popped before hashing, exactly
  one AURA slot digest, slot within the clock's drift and above the
  parent's, author `slot mod n`. The key position is the author's turn
  `(slot - first_slot) / n`: period `turn / turns_per_period`, one-time key
  `turn mod turns_per_period`, so the key signs each turn once and refuses a
  second block for a slot. Seals are anchored (§7b): an author's first
  block of a period on a branch carries the full signature, which records
  the period anchor in the branch's AURA state, and its other blocks of the
  period carry the per-turn half; the full form once the anchor is on the
  branch (`AnchorAlreadyOnChain`) and the short form before it (`NoAnchor`)
  are refused, so each header has one valid seal per branch. Measured
  (`bench/results/aura-seals.md`, 1,024 turns x 64 periods): 845 B headers
  (1,527 B with a full seal, one in 1,024), against 186 B with sr25519 and
  2,542 B with ML-DSA-44; 56 µs to check a short seal, 126 µs a full one.
- **Finality is the hard part.** A GRANDPA commit carries signatures from 2/3 of
  validators. With ML-DSA-44 that is about 2.4 KB per vote with no aggregation:
  roughly 240 KB for 100 validators. Tesseract's route, measured: hash-KES
  votes (1,408 B, or 726 B with per-period anchors) and an ALBA Telescope
  certificate, about 134 KB at 500 seats (`docs/vote-aggregation.md`). The
  voting rule itself, with equivocating votes, is simulated in §8b.
- **Justifications (`src/grandpa.rs`).** A post-quantum GRANDPA
  justification keeps Substrate's structure (round, commit, precommits,
  `votes_ancestries` as SCALE-encoded, BLAKE2b-256 Substrate headers) and
  its verification rules (`verify_with_voter_set`: set id, target, known
  voters, signatures, ancestry with heights, the
  `total - (total - 1) / 3` threshold, no unused headers), with each
  precommit a hash-KES vote bound to the chain id, set id and round. Two
  deliberate differences: a voter appearing twice is rejected (the KES
  one-time key already refuses a second precommit in a round), and the
  ancestry walk starts at the commit target. The wire form
  `encoded_len` states is now decoded strictly in `src/wire.rs`
  (issue #195, §6a): round, set id, target, counted precommits and
  counted length-prefixed ancestry headers, under a caller-supplied
  cap — the layout is the prototype's own and has not been checked
  against a running Midnight node. Measured
  (`bench/results/chains.md`): 54 KB (short precommits) or 99 KB (full)
  at 100 authorities, against 255 KB for ML-DSA-44 inside Substrate's
  `SignedPrecommit` and 9 KB for Ed25519 today; 4–7 ms to verify.
- **Shared operators (`src/profile.rs`).** Midnight's producers include
  Cardano SPOs, who would also vote in Peras. Every vote signs a point bound
  to its chain (genesis hash) and protocol, and each (chain, protocol, key
  epoch) gets its own vote key derived from the operator's master secret:
  one WOTS+ one-time key must never sign both a Peras vote and a GRANDPA
  precommit, and GRANDPA's prevote and precommit, both cast every round,
  get separate keys too.

## 11. Migration: classical, hybrid, then checkpointed PQ-only

### The route, and why

Kyle asked for the most effective route to quantum resistance and left the
technical calls to us. Here is the route this prototype implements, with the
reasoning.

1. **Hash-based cryptography wherever it fits.** Leader election (iVRF), block
   signing (WOTS+ KES) and pool cold keys (SLH-DSA) rely on nothing but hash
   functions. Hash functions are the best-understood post-quantum assumption:
   Grover only halves their security, and nothing better is known after decades
   of study. In consensus, keys are used a bounded number of times on a known
   schedule (once per slot, a few times a year), which is exactly what stateful
   hash-based signatures need.
2. **ML-DSA (FIPS 204) where hash-based schemes don't fit.** Wallets and
   transactions sign unpredictably often and from many devices, so stateful
   one-time keys are a liability there, and SLH-DSA signatures (7.8 KB+) are too
   large for every transaction. ML-DSA-44 is the NIST standard Cardano's own
   drafts use. It is outside this repo (ledger layer), but the consensus layer
   must not block it.
3. **A hybrid era: classical AND post-quantum credentials, both verified.** This
   protects against two independent failures. If a quantum computer arrives,
   the PQ signature still has to verify. If a flaw is found in a young PQ scheme
   or in our own hash-KES code, the classical signature still has to verify.
   Requiring both (AND, not OR) is what gives that protection. An OR would be
   only as strong as the weaker scheme. It costs 64 bytes per header.
4. **A checkpointed PQ-only cutover.** Once classical signatures are considered
   breakable, anything signed only classically can be forged. Headers from the
   hybrid era stay safe because their PQ signatures still bind them. Headers
   from the classical era (all of today's history) don't. So the hard fork that
   ends the hybrid era names a checkpoint: a block at or after the last
   classical-only block, bound to the era schedule. Every node rejects any chain
   that doesn't contain exactly that block at that height. A quantum attacker
   can then forge old classical signatures but can't use them to replace history.
5. **Open research item: post-quantum vote aggregation.** Per-block signatures
   are solved above. Committee votes (Peras, Leios, Mithril, Midnight's GRANDPA)
   are not: no PQ scheme yet aggregates to BLS-like sizes. See
   `docs/signature-choice.md`.

### Scheme ids and the era schedule (`src/scheme.rs`)

This follows the crypto-agility rule from Kyle's UMBRA project
(Kshot3000/UMBRA, docs/ARCHITECTURE_CRITIQUE.md §6): every signed object carries
its parameter-set id, ids are immutable, and verifiers never negotiate.

| id | Era | Ed25519 | KES |
|---|---|---|---|
| 0x01 | Classical | required | none |
| 0x02 | Hybrid | required | hash WOTS+ |
| 0x03 | PQ-only | forbidden | hash WOTS+ |
| 0x04 | Hybrid | required | ML-DSA-44 |
| 0x05 | PQ-only | forbidden | ML-DSA-44 |
| 0x06 | Hybrid | required | hash WOTS+, anchored (§7b) |
| 0x07 | PQ-only | forbidden | hash WOTS+, anchored (§7b) |

- The registry is append-only. A new combination gets a new id, and an
  unknown id is rejected.
- `Params::era_schedule` maps slots to **scheme ids** (so to eras and the KES
  construction together). The id a header must carry is a pure lookup in it
  (rule 5): there is no separate node-local KES setting. Relabelling a hybrid
  header as PQ-only to drop its classical signature fails, and so does the reverse.
- The schedule is validated when built: it starts at slot 0, slots strictly
  increase, every id is registered, eras never go backwards, all entries
  use one KES construction, and no entry repeats the id already in force
  (issue #386). An invalid schedule is an error, not a panic, and a
  redundant entry is refused whole rather than silently dropped, so the
  entries stay what the caller passed. The repeat used to be accepted: it
  changed no slot's scheme while changing the schedule hash, the checkpoint
  value bound to it and the genesis encoding, so one schedule had several
  identities, and a 256-entry redundant schedule was accepted by the
  constructor and refused by the genesis encoder's 1-byte era count
  (Measured, failing-first: `tests/era_schedule_canonical.rs` — a repeat in
  each era and position is `RedundantEntry`, a non-consecutive return stays
  `EraGoesBackwards`/`MixedKes`, the plain schedule keeps its exact hash,
  checkpoint value and encoding, a hand-assembled redundant genesis is
  refused by the decoder the WASM light client uses, and every four-id
  sequence over today's registry is invalid, so no valid schedule passes
  three entries or reaches the era count). Limits: this removes a redundant
  spelling of a configuration; it authenticates neither the schedule nor a
  checkpoint, and a registry that grows a fourth reachable entry must
  revisit the count.
- Every registry entry also names its cold-key scheme (SLH-DSA-SHA2-128s for
  all of 0x01 to 0x07), so ids keep fixed meanings if a second cold scheme is
  ever added.
- Operational certificates are bound to one scheme id (and carry the classical
  key for eras that need one). A certificate issued for the hybrid era can't be
  used after cutover, so pools register a PQ-only certificate before it.
- The checkpoint value commits to the era schedule's hash, which covers every
  `(slot, scheme id)` pair. Nodes that disagree about any part of the schedule,
  the KES construction included, can't agree on the checkpoint.
- Rule 9 is checked in the one header-validation path (`Ledger::apply_inner`),
  so it binds the store, a ledger applied to directly, the parallel sync path
  and the WASM light client alike — the checkpoint rides in the encoded
  genesis, so a light client carries it whether or not it checked it. It used
  to live only in `ChainStore`, and every other path accepted a chain through
  the wrong block at the checkpoint height (Measured, failing-first:
  `tests/eras.rs`, `cutover_checkpoint_binds_every_apply_path_not_only_the_store`
  — direct `apply` returned `Ok` before the fix; every public apply path and
  the store now refuse with `CheckpointMismatch` and leave the tip unmoved,
  the named block still applies, and a later-height checkpoint binds only its
  own height). Block numbers are sequential, so no chain reaches past the
  height unchecked. Limits: one checkpoint, configured in the parameters —
  nothing here distributes, updates or authenticates it, and a node started
  from state already past the height is not re-checked.

### Prototype simplifications

- Cardano's classical hot key is a Sum6 KES over Ed25519, which is forward
  secure. The prototype uses a plain Ed25519 key per operational certificate.
  The classical era here exists to test migration, not to model today's
  security exactly.
- Leader election uses the hash-based iVRF in every era. On Cardano, the
  classical era's ECVRF would be swapped for the iVRF at the start of the hybrid
  era, which needs its own commitment-registration lead time (rule 7.1).

## 12. Open problems and known gaps

- **Registrations are carried in blocks.** A block body is a list of
  registrations (an iVRF commitment or an operational certificate) plus an
  opaque payload standing in for transaction data, and the header's body
  hash commits to both. Applying a block applies
  its registrations, in order, timed from the block's slot — so rules 7.0
  and 7.1 work from the slot a registration lands in, a registration exists
  only on the branch of the block that carries it, and a rollback that
  abandons the block abandons the registration with it. Registrations never
  affect the carrying block itself: it is validated against the state
  without them (commitments then bind from the next block, and an OC only
  becomes current after its activation delay, §7a), and a registration that fails validation
  (a late commitment, a bad operational certificate) invalidates the whole
  block rather than being half-applied. The network simulator now moves
  registrations this way too; the old apply-to-every-branch path is gone.
  A genesis pool entry is all-or-nothing the same way (issue #333):
  `GenesisPool::apply` clone-swaps like the ledger apply paths, so a
  refused registration leaves neither the pool nor its stake behind and
  a corrected retry is not met by `DuplicatePool` (Measured;
  `tests/genesis_pool_atomic.rs`).
- **Commitment registrations are unauthenticated (Gap, issue #175).**
  `Registration::Commitment { pool, epoch, commitment }` carries no
  signature or other credential binding it to the pool it names, and
  `register_commitment` checks only rule 7.1 timing, the commitment
  horizon, and that the pool is known, then records the root first-wins.
  The other registration kinds are bound to their pool: an OC must verify
  under the pool's cold key (§7a), and a period anchor under a KES key one
  of the pool's anchored-scheme certificates certifies (§7b). Pinned end to end
  (`tests/registrations.rs`): an attacker pool's early block carries a
  bogus epoch-2 root naming a victim pool, the victim's genuine commitment
  then lands on time in its own block on the same branch and is accepted
  but ignored, and the victim's epoch-2 header is refused
  (`BadLeaderProof`); where the genuine root lands first, the same pool and
  iVRF key validate. Scope: the prototype has no transaction or
  authentication layer (§1 puts transaction signatures out of scope) and
  nothing here states that one authenticates registrations, so this is a
  Gap in the prototype as coded, not a claim about a real Cardano
  transaction layer. Closing it is a design decision, DECISION NEEDED, and
  no mechanism is adopted here: a ledger/transaction witness would need
  its pool binding, replay domain, rollback handling, and
  consensus/ledger interface specified; a cold-key signature per epoch
  brings the offline SLH-DSA-128s key into a recurring ceremony (or needs
  pre-signed commitments) at 7,856 B a signature; a delegated
  hot/registration credential needs its own scope, expiry,
  rotation/revocation, activation, and compromise rules, since a stolen
  one could burn future epochs first-wins; and hash-KES WOTS+ offsets are
  one-time and tied to periods, slot offsets, and persisted high-water
  state, so they are not a free general signing key. Whatever is chosen
  must bind at least the pool, target epoch, root, and a
  registration-specific domain, answer replay across branches, eras, and
  key rotations, and say whether a conflicting authenticated registration
  is refused rather than silently ignored.
- **Vote certificates (prototype).** `src/vote.rs`: one-vote-per-round hash-KES votes and two ALBA certificates (lottery, and Telescope), keyed by seat so a seat cannot grind them. Short votes check against a period anchor keyed by public key (issue #319) registered once per KES period (first valid anchor wins), which halves vote size. Measured sizes and what a certificate does and does not prove are in `docs/vote-aggregation.md`. Gap: union-bound soundness argument only, no machine-checked proof. Wired into a finality round in the simulator (`netsim fincert=1`, 2026-12-09): a block finalizes only behind a verified Telescope certificate built from one round's exact-target votes. Measured on the PR #49 scenario (`bench/results/finality-cert.md`): indistinguishable from the full-collection tally in the honest and 20% private-chain regimes (same finalized heights, fin-settled means within 0.2 slots, ~3% less evidence per finalization at 10 seats — the 500-seat compression does not appear at this scale), but under a 30% coordinating-equivocator partition it stalls at the pre-split prefix (1,655 of 1,678 proofs failed; the tally path finalizes one half's branch), because a partitioned branch draws only its own half's exact-target votes, below the lottery's assumed n_p. Simulator wiring at toy parameters (model soundness −64 bits at 10 seats), not a finality design adoption. The ShortVote variant (`netsim finsv=1`, 2026-12-09) builds the same certificate from short votes checked against per-seat period anchors registered at startup: outcomes identical to the full-vote certificate in every measured scenario (including the partition stall, 1,655 of 1,678 proofs failed), evidence per finalization ~6.5 KB vs ~12.5 KB at 10 seats. Descendant support (`netsim findesc=1`, 2026-12-09; `bench/results/finality-desc.md`): the certificate counts a round vote for a block or any descendant toward that block (GRANDPA's rule, and the tally's), each ballot carrying the block it signs (`vote::Support`), with Telescope hashes keyed by the target so a seat cannot grind its choice of descendant. With stake-proportional committee seats (`netsim seats=40`: model soundness −128 bits) it finalizes exactly what the tally finalizes in all nine measured scenarios, honest through 45% coordinating (0 of 24,605 proofs failed), including the tally's own safety break at 41% and 45%: a certificate is evidence for the tally's decision, not a stronger rule. The exact-target partition stall above was mostly a one-seat-per-pool artefact (a 30% adversary is one seat, so seat-counting certificates and the stake-weighted 2/3 trigger disagree): at 40 stake-proportional seats the exact-target certificate also finalizes the larger half's branch, at a cost (20% coordinating: 135 finalizations against 253, mean latency 317.8 against 211.6 slots) that descendant support removes. Short-vote descendant certificates are ~20–25 KB per finalization at 40 seats against ~49–52 KB for the round's full vote collection. Drift recorded: the exact-target 30% partition figures above (heights 2–6) predate PR #78; on main 91ffeba the same run gives heights 2–162 (1,625 of 1,658 proofs failed), bisected to that change. Justifications (issue #88, `src/justification.rs`): each descendant certificate ships the distinct headers from its ballots' blocks back to the target, and `netsim findesc=1` verifies every certificate from those headers alone (the verifier hashes each one and follows `prev` links), never from its own store: decisions, latency and safety are identical in all 20 measured runs, 0 of 32,350 proofs failed, and justifications average 0.02–0.13 headers per finalization (37–261 B) except at 20% coordinating (1.29, at most 14, 2.5 KB).
- **Peras certificate threshold (`src/peras.rs`).** The exact form checks
  Peras's 3/4 quorum exactly; the Telescope form proves only that more than
  `n_f` equal-weight seats voted. Which `n_f` Peras's safety argument
  tolerates is unsettled — a protocol decision, DECISION NEEDED. The 500-seat
  arithmetic of what `> n_f` does and does not guarantee against the exact
  quorum (honest-vote floors, the conflicting-certificate bound, the prover's
  `n_p`, fast-path attainability, against the exact form's α < 1/2
  intersection bound) is mapped in `docs/vote-aggregation.md` (issue #145);
  no parameter adopted.
- **Header size.** 2,280 B with hash KES, 1,598 B with the anchored scheme (§7b: the period half of the KES signature is registered once per pool per period; issue #33). Further savings would need a smaller one-time signature (WOTS+ with w = 256, `bench/results/wots-w256.md`) or FN-DSA (Falcon) leaves; today's Praos header is about 1 KB.
- **Hash KES is unreviewed code.** WOTS+ and the tree are hand-written. Before production, replace them with a vetted XMSS/LMS library or get them audited. Persistent `last_signed` state now exists (`HashKesState` in `src/hashkes.rs`): a caller checkpoints the key's period and highest signed offset, persists the checkpoint *before* releasing each signature (write-ahead — a checkpoint lost in a crash re-opens the slots signed since it), and restores from it on startup, so a restarted forger cannot re-sign a slot and reuse a WOTS+ one-time key. Corrupt or out-of-range checkpoints are rejected rather than silently restoring an earlier state. The storage layer now exists (`src/checkpoint.rs`): a forger built with `Forger::restored` attaches a `CheckpointStore`, persists the checkpoint to disk *before* releasing each signature (atomic — temp file, flush, rename — so a crash mid-write leaves the previous checkpoint intact), and restores from it on startup. On Unix the directory is synced after the rename for every path spelling, a bare relative filename included, and a parent directory the store itself creates is synced into its own parent first (issue #401, trace-observed either side of the fix; the fsync itself is not unit-observable, so the pins are the path resolution and the created-ancestor computation). A signature whose checkpoint cannot be persisted is not released: block production stops rather than risk a restart re-signing the slot. The forger's record binds that state to the public key of every KES key the pool has held, in adoption order, with the current counter and start period (issue #233); no secret is persisted, a restarted pool supplies the current key's seed and is refused unless it derives the record's current key, and a bare identity-less state is refused rather than upgraded by guessing. Rotating persists the successor and its fresh state together. The guarantee covers process crash/restart against the live store, not backup, filesystem, or VM-snapshot restore: an image rolled back to an older *valid* checkpoint is indistinguishable from a current one (the record carries key identity and history but no timestamp, monotonic counter, or chain anchor, and rolls back whole with the image), and in the pinned test the restored forger re-signs both same-period slots released after the rolled-back point, each over a body distinct from its original release (Measured; `tests/checkpoint.rs`). That test does not measure a rollback across a period boundary (issue #158, Hermes' lane). The chosen primary defense is now an external monotonic anchor (Kyle's decision, 2026-12-10; `src/anchor.rs`, issue #219): state outside the restorable image binding the pool to every hash-KES public key ever enrolled for it, in order, plus the current key's highest key-relative (period, offset) ever reserved, atomically advanced write-ahead (signer-scoped since issue #233; a per-key mark alone cannot say whether a key is new) — a forger built with `Forger::restored_with_anchor` reserves the position before creating the signature, releases nothing when the anchor refuses or is unavailable, and never signs at or below the high-water mark. At startup the anchor is authoritative: an anchor ahead of the local checkpoint (the rollback case) fast-forwards the key to the mark, a local record rolled back past a rotation reconciles the current key from the anchor alone, and an unavailable, wrong-pool, or history-mismatched anchor, a supplied key that is not the anchor's current key, a local history that is not a prefix of the anchor's, or a local checkpoint ahead of the anchor fails closed with no forger. Rotation enrolls the successor on the same anchor in one atomic write-ahead operation that refuses every key in its history and every stale clone, and only the current key may reserve; a rotation refused before enrollment (local history, certificate preflight on a ledger copy, unavailable anchor) mutates nothing and does not poison a correct retry, while a successful enrollment is a safe burn a restart reconciles. There is deliberately no rotation onto a new anchor, which could not say a key is new. A rotation seed that regenerates a KES key the pool has already held is refused before the ledger, anchor, or checkpoint is touched (issue #224: before the fix, reusing a rotation seed with a fresh empty anchor enrolled for the same public key reset the checkpoint and re-signed a released slot over a different body, Measured by probe; the pin now covers current-key reuse and rotate-away-and-back, and issue #233 carried the history across restart and clones as above; the failing-first probe re-signed a released slot after a cross-restart A→B→A). No central service is required: the `SignerMonotonicAnchor` trait is implementable by a separate signer, a TPM/HSM monotonic counter, or an append-only witness. Measured (`tests/monotonic_anchor.rs`, against the in-memory reference adapter kept alive across a simulated rollback of only the local file): same-period and cross-period rollbacks re-open nothing and future signing works, an unavailable anchor releases and records nothing, wrong-key and unsafe-mismatch startups are refused, and two cloned signers racing one slot produce exactly one release. Measured for key history (`tests/kes_key_history.rs`, separate forger instances and local stores sharing the in-memory model, not separate operating-system processes or a production adapter): restart from the local record refuses A→B→A and both earlier seeds, a stale clone can neither reuse the successor, enroll a rival, nor sign with the old key, concurrent clone rotations produce exactly one winner, an image rollback to before a rotation re-opens neither key, unavailable and mismatched histories fail closed, a committed enrollment with nothing persisted locally burns the old key and reconciles on restart, and fresh keys and normal signing still work. Limits (Gap): the trait and reference adapter do not prove any production adapter's atomicity, durability, or separation from the image — the in-memory model provides no rollback protection at all if restored with the process; anchoring is opt-in per forger (the simulator and unanchored forgers keep only the crash/restart guarantee, and the pinned rollback test above still measures that path); vote, AURA, and GRANDPA hash-KES keys are not wired to an anchor — a Gap that stays one — and what a restore re-opens on those three paths is now pinned per path (Measured; `tests/kes_restore_exposure.rs`, `bench/results/kes-restore-exposure-223.md`): as coded none of the three consults a checkpoint or an anchor, so the restore they can experience is a fresh key from the same seed, which resets the in-memory no-reuse guard — a re-sign of a different message at an already-released (period, offset) is released on all three paths, and both signatures verify under each path's signature verifier (for GRANDPA, the exact signature-check closure `GrandpaJustification::verify` uses, not a full justification; on AURA, the same-branch refusal of the second seal for one slot is branch slot ordering, not the key guard, and a fresh branch state accepts the re-signed seal); local history alone is rollback-erasable and a storeless forger's history is in-memory only — and what that re-opens on the block forger's rotation path is now pinned (Measured; `tests/kes_cross_restart_seed_reuse.rs`, issue #231): a fresh storeless forger from the same pool seed holds only its initial key, so its rotation to a previously used rotation seed is not refused, and it re-signs the exact (period, offset) the earlier forger released, over a different body, both signatures verifying under the rotated key — where the same forger in-process refuses the re-rotation (`KesKeyReused`) and the re-sign; separate forger instances on separate ledgers stand in for separate processes, as in the key-history pins above; recovery from a lost anchor has no history to check a key against and is not built; the C ABI's per-key anchor callback (`ffi/`) carries no key history; anchored rotation switches at once and burns the old key on enrollment, so enrolling at operational-certificate activation rather than registration is not modelled; and a malicious holder of an exportable key can sign around any anchor software consults — that threat needs non-exportable keys or signing through the anchor, neither implemented here. `tests/checkpoint.rs` pins: a restarted forger refuses to re-sign a released slot (a fresh key from the same seed would re-sign it), a crash before persistence re-opens only the unsigned slots, the ML-DSA scheme writes no checkpoint, a corrupt or out-of-range checkpoint fails loudly, and an image-style rollback of the checkpoint file re-opens the offsets released after it.
- **OC activation delay (implemented).** A registered OC becomes current
  `opcert_activation_delay` slots after the slot it landed in (§7a); until
  then the previous OC stays current. Genesis OCs are current at once.
  Counters must increase past both the current and any pending OC. A newer
  registration replaces a pending one that never took effect, and queues
  behind one already due (issue #286). Tests pin the edges:
  pre-activation new-key headers are stale and old-key headers validate,
  post-activation the reverse, the same delay applies on the branch
  that carried the registration only, a due certificate a newer
  registration lands on top of (at its activation slot exactly, no header
  from the pool in between) still validates its headers — with preverify
  guessing the same certificate, and under the anchored scheme against
  the anchor registered while it was pending — and one replaced a slot
  before activation never takes effect.
- **Forks.** Chain selection exists (§8a), and registrations are
  branch-local now (see the first item above): a branch that never included
  a commitment's carrying block cannot use that commitment. Re-submission
  is modelled (§8a): a mempool (`src/mempool.rs`) holds each registration
  from submission until a block carries it, and re-broadcasts it when the
  carrying block rolls back, unless it landed on the surviving chain.
  The simulator's mempools are per node (issue #76): a submission enters
  the submitting pool's own node mempool and gossips to peers after the
  network delay; a node's mempool records a carrying block only when the
  block enters that node's own chain, and only a node whose chain lost
  the block re-broadcasts it. Measured (bench/results/per-node-mempools.md):
  the PR #26 and PR #56 recovery scenarios hold under per-node mempools
  with every outcome figure unchanged — the late scenario's re-submission
  is now a real re-queue by the one node that held the carrying block,
  where the shared mempool's was pending-presence only. A gossip-layer
  eclipse is also modelled (issue #79): netsim `eclipse=<pool>` cuts
  that pool's node off from registration gossip in both directions
  (block delivery is unaffected, so a registration still reaches every
  node inside a block body). Measured (bench/results/gossip-eclipse.md):
  in an honest run and in the equivocate recovery scenario the chain
  outcome is unchanged — the eclipsed pool's own blocks carry its
  registrations and its own node re-queues them after its own
  rollbacks, where with gossip the re-queues came from peers — but in
  the `late=` scenario the eclipse is decisive: the commitment never
  leaves the pool's own node, the pool leads no slot in the window,
  nothing ever carries or re-queues it, and the pool is starved for
  the epoch exactly as under `miss=`. Peer selection is now modelled
  too (issue #90): netsim `fanout=<f>` bounds each gossip send to at
  most `f` peers, picked deterministically from the run seed, and the
  measured outcomes (bench/results/partial-gossip.md) are that the
  honest, late and equivocate-recovery outcomes above survive fanout
  2 and 3 unchanged — deliveries fall with the bound and re-queue
  counts shift in either direction, but no commitment that landed
  under unbounded gossip fails to land and no pool is starved.
  Adversarial peer selection is now modelled too (issue #113): netsim
  `fanoutadv=<f>` keeps the same bound, but the `f` recipients are the
  ones that minimise distinct new holders of the gossiped registration
  (peers whose pending set already holds it first, then index order;
  no random draws, so runs stay reproducible). Measured
  (bench/results/adversarial-fanout.md): the control columns reproduce
  the uniform fanout figures exactly, and in the honest, late and
  equivocate-recovery scenarios at f = 2 and f = 3 every chain-level
  outcome is unchanged — pool 1 forges [9, 18, 10] and [6, 9, 6],
  chain length, rollback and equivocation shares identical, common
  prefix held in every run; what moves is recovery traffic, in both
  directions depending on the scenario (down in the honest run: fewer
  holders when carrying blocks roll back; up in equivocate recovery:
  different holders at rollback time). The adversary's knowledge is
  now strengthened too (issue #124): netsim `fanoutknow=<f>` ranks
  recipients by full local knowledge — settled holders (a block on
  the peer's own chain already carries the registration) first, then
  peers with a copy already in flight, then pending-set holders,
  then index order. Measured
  (bench/results/adversarial-fanout-knowledge.md): the full-knowledge
  report is byte-identical to the pending-only report (apart from
  the rule line) in the honest, late and equivocate-recovery
  scenarios at f = 2 and f = 3, and also under relay gossip
  (`hops=3`), the configuration where the settled and in-flight
  classes actually fire (13 settled and 186 in-flight rankings in
  the counted run; in the single-hop scenarios the settled class
  never fires and the in-flight class almost never, because a
  second send of an identity happens only after its first copies
  have landed). No chain outcome and no traffic figure moves: the
  pending-only preference was already worst-case for this gossip
  channel in the scenarios measured.
  Registration gossip is optionally a relay too (`hops=<h>`, issue
  #95): a registration advances one hop per delay step, each node
  forwarding a registration it received at most once per propagation;
  measured (bench/results/multi-hop-gossip.md), every chain-level
  outcome is unchanged at h = 1, 2, 3 in the honest, late,
  equivocate-recovery and eclipse+fanout=2 scenarios, and the
  re-submission counts that move are reported at the smallest h where
  they change. The anchor path is modelled too (issue #87): under netsim
  `anchors=relay` each pool's next-period anchor enters its own node's
  mempool at the period boundary and gossips to peers through the
  registration path (so `fanout=` and `eclipse=` apply to it), and a
  forger carries only the anchors its own node holds;
  `aeclipse=<pool>` then cuts that pool's anchors from leaving its own
  node (registration and block gossip untouched). Measured
  (bench/results/anchor-eclipse.md): the relay control reproduces the
  global model's chain outcomes in an honest run, the equivocate
  recovery scenario and the late scenario; before self-anchoring
  headers the eclipse starved the eclipsed pool in the honest and
  equivocate scenarios ([2, 0, 0] and [1, 0, 0] honest-chain blocks per
  epoch instead of [9, 18, 10] and [6, 9, 6], 0 anchor gossip
  deliveries, 36 and 30 invalid forgeries never published) — a header
  is validated before the carrying block's registrations apply, so once
  the pool's only anchor carriers strand on a rollback its headers
  could never validate again — while the late scenario's chain outcome
  was unchanged. With self-anchoring headers (§7b;
  bench/results/anchor-eclipse-fix.md) the eclipsed pool keeps its
  control output in all three scenarios and the chain outcomes match
  the relay control. Still idealised: fanout recipients are chosen
  from live simulator state, but registration gossip now has an
  explicit candidate peer set (issue #122; `topo=ring:<k>` /
  `topo=rand:<deg>` over the default mesh —
  bench/results/gossip-topology.md: chain outcomes identical in all
  four scenarios, gossip traffic topology-bound, re-submissions
  moving with the #102 suppression dynamics), selection within the
  candidate set is uniform unless a fanout flag is set, the
  pending-only adversarial preference (`fanoutadv=`) sees only
  pending-set membership while the full-knowledge preference
  (`fanoutknow=`, issue #124) also sees in-flight and settled
  knowledge — and changes no outcome or traffic figure in any
  scenario measured (bench/results/adversarial-fanout-knowledge.md),
  gossip is single-hop by default and relay forwarding is once per
  propagation (no epidemic re-forwarding), and every send still
  arrives after the same delay. Topology and pending-only adversarial
  selection composed are measured too (issue #134;
  bench/results/combined-gossip-cuts.md): across the 30 honest and
  equivocate combined-vs-topology-only pairs, the recorded chain length,
  rollback, per-epoch, prefix and adversary-share figures were unchanged,
  while gossip deliveries and re-submissions moved; block propagation
  remained topology-free, so this does not measure a topology-bound block
  channel. That channel is now modelled for honest runs too (issue
  #162; netsim `blocktopo=ring:<k>` / `blocktopo=rand:<deg>`, the same
  adjacency construction and run nonce as `topo=`, registration gossip
  left at its default — bench/results/block-topology.md: absent and
  `blocktopo=mesh` reproduce the default model byte-identically, and
  in the ring:1 / rand:3 cells at seeds 0 and 1 the common prefix at
  depth 20 held while the honest chain shortened against each seed's
  own control (296/296 vs 323; 295/336 vs 357) and rollbacks rose
  (259/124 vs 75; 249/115 vs 71, deepest observed 3); the adversary
  modes publish and release blocks on their own paths and are not
  modelled — a ring/rand `blocktopo=` with `adv>0` exits 2, and votes,
  global anchors and the eclipse/fanout cuts are not topology-bound
  block channels either). The rollback rise is now decomposed by
  counters (issue #177; bench/results/block-topology-arrival.md): in
  the same four topology cells, late arrivals account for 74.8–83.9%
  of the recorded rollbacks, tie-break wins 11.6–24.3% and stale-tip
  forgeries 0–4.4%, with a residual bucket of 0 — the split sums to
  the store-reported total exactly in every cell — while arrival
  delays (mean 4.3–6.6 slots, max 7–11 over first-accept copies) grow
  with hop count. The stale-tip mechanism #162 conjectured is real
  but minor in these cells; the decomposition is measured for these
  honest cells only, with the finality/boost rollback paths not
  exercised. The one
  configuration that matrix left out is measured too (issue #144;
  bench/results/rand3-f1-cell-144.md): `fanoutadv=1` at `topo=rand:3`
  changed none of the checked recorded chain figures in its six honest /
  equivocate seed cells, while pool-1 deliveries fell and re-submissions
  rose at every seed; block identities, convergence timing, per-send
  recipients and a global invalid total were not recorded. Two pools
  eclipsed at once are now measured too (issue #100;
  bench/results/two-pool-eclipse.md): `eclipse=<p1>,<p2>` and
  `aeclipse=<p1>,<p2>` cut both pools simultaneously, and in the
  honest, equivocate-recovery and late scenarios every chain outcome
  and each eclipsed pool's own figures match the single-pool runs —
  the only pool starved (the late pool, 0 blocks in its missed epoch)
  was already starved by the single-pool cut; what changes is
  recovery traffic (total re-submissions 18 → 10 in the equivocate
  registration run, 40 → 44 in the anchor run), not outcomes. The two
  gossip cuts combined are measured too (issue #105;
  bench/results/eclipse-fanout-combined.md): with `eclipse=1` and
  `fanout=2` together, the eclipsed pool's own figures equal its
  eclipse-only figures exactly in the honest, equivocate-recovery and
  late scenarios and every chain outcome is unchanged — the cuts
  overlap on the eclipsed pool's deliveries rather than compounding;
  the only non-additivity is recovery traffic (the equivocate
  scenario's all-pool re-submission total is 41 under both, vs 18
  eclipse-only and 22 fanout-only, a feedback through the re-gossip
  path). The pending set is bounded
  (`MAX_PENDING` = 1,024) with a stated eviction policy: on overflow
  the oldest pending registration that is not a rollback re-broadcast
  is evicted first, a fresh submission is refused when every pending
  entry is a re-broadcast, and a re-broadcast that finds only
  re-broadcasts evicts the oldest of them (FIFO among equals), so a
  pool's only recovery path is never the first thing the bound
  discards. Capacity 0 in the library is a true zero, never clamped
  to 1 (issue #347): nothing queues, a refused rollback re-broadcast
  is counted as refused (not fresh, not already pending) and its
  record is consumed, and netsim refuses `pending=0` outright, since
  a pressure measurement with no queue measures nothing. Measured, not merely stated (bench/results/pending-pressure.md,
  issue #93): across the honest, late-recovery and equivocate-recovery
  scenarios at bounds 2 through 1,024 the simulator never evicted a
  re-broadcast and never refused a fresh submission — every eviction
  that occurred fell on unprotected fresh submissions — and bounds of
  16 and above reproduce the default report byte-identically with zero
  evictions. Below 16 the outcomes degrade through fresh evictions
  rather than through the recovery path: registrations are evicted
  before they are carried, re-submission throughput falls (18 → 5 in
  the equivocate-recovery scenario at bound 2), own-node recoveries
  vanish (2 → 0), and invalid blocks rise, while the common prefix at
  depth 20 holds at every bound — the bound's casualty is liveness,
  not safety. What remains an implementation choice rather than a
  proof: the queue-full-of-re-broadcasts paths (refuse fresh; FIFO
  among equals) never fired at simulator scale and are pinned only by
  unit tests; fee-based eviction stays out of scope (fees are out of
  scope); and gossip delivery is unbounded by default, bounded only
  when `fanout=<f>` is set (issue #90). Also still
  idealised: a commitment re-submitted after rule 7.1's
  window has closed is lost — the pool does not lead in that epoch
  (pinned by a simulator test: netsim `late=<pool>:<epoch>` submits
  10 slots before the deadline, the carrying block is rolled back
  after the window closes, the mempool re-submits the commitment, and
  it never lands again — the pool's blocks that epoch are invalid
  against the parent state and never published, while a pool whose
  commitment survived forges normally).
- **Proof of the iVRF in the Praos model.** The ePrint paper proves its
  security for Algorand-style election. The assumption-by-assumption map to
  Praos's dynamic-stake, semi-synchronous setting is written in
  `docs/ouroboros-pq.md` §4.6: of nine assumptions, five are Cited or Proven
  (uniqueness from the paper, also proven for this encoding; honest-key
  pseudorandomness Cited; adversarial-key unpredictability and leader privacy
  Proven in the classical random-oracle model under rules 7.0/7.1; independent
  leader/nonce outputs Proven in the ROM) and four remain **Gap** — the
  quantum (QROM) version of adversarial-key unpredictability, the
  nonce-grinding counting bound redone for iVRF outputs, and the model-fit of
  the rule 7.0 stake snapshot and the rule 7.1 per-epoch key rotation. A
  formal proof is still needed; the composition remains a conjecture
  (whitepaper Conjecture 9).
- **Key storage.** Pools must keep the iVRF tree or seed per epoch, and register a
  commitment every epoch. Missing a registration means not producing blocks
  in that epoch — pinned by a simulator test (netsim `miss=<pool>:<epoch>`
  never submits that pool's commitment; its blocks that epoch are invalid
  against the parent state and never published, while a registered pool
  forges normally).
- **Side channels.** The ML-DSA crate signs in constant time per attempt.
  The repo's own secret-handling paths have had a code-level end-to-end
  review — `docs/side-channel-review.md` (issue #83): no secret-dependent
  control flow found; the absence of secret zeroization was recorded as a Gap
  (F3). Its recommendation is applied: every type holding key material
  (`HashKesSecret`, `KesSecret`, `IvrfKey`, `ColdKey`, `Forger`) zeroes it on
  drop, both KES `evolve`s zero the old chain value before replacing it, and
  per-call period secrets live in `Zeroizing` wrappers; `tests/zeroize.rs`
  checks each type, and the dependencies' private keys, at compile time.
  Copies the compiler or allocator made earlier, and anything already in
  swap or a core dump, are out of reach. Measurement-based (cache/timing)
  analysis remains out of scope.
