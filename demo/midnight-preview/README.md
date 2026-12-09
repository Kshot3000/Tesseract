# Tesseract WOTS+ on Midnight Preview

**What this demo is:** a Midnight (Compact) contract that verifies a
Tesseract WOTS+ one-time signature inside a circuit, plus a registration flow
for post-quantum key commitments modelled on `docs/SPEC.md` §7a. It is meant
to show that Tesseract's hash-based primitive can execute on Midnight's
actual stack.

**What it is not:** it does not deploy Tesseract consensus, and it does not
make Midnight post-quantum. Midnight's proof system and wallet keys stay
classical (finding F3). Midnight Preview is a testnet; this demo uses test
funds only and never touches mainnet.

Tracking issue: [#126](https://github.com/Kshot3000/Tesseract/issues/126).

## Status

| Step | State |
|---|---|
| WOTS+ reference with a SHA-256 instance (`src/wots.rs`), test vectors | done |
| Contract layouts and logic agree with the Rust reference (`npm run crosscheck`) | done: all 5 vectors, all 256 byte values, checksum extremes |
| Contract source (`contract/tesseract_wots.compact`) | written, **not yet compiled** |
| Compile with compactc 0.37.0, generate keys, measure proving time and transaction size | **blocked**: running the downloaded compiler and proof server needs your permission in this environment |
| Deploy to Preview; land a registration and a WOTS+ verification | **blocked**: this environment cannot reach Preview's RPC or indexer, and the wallet seed has not been provided |
| Transaction links | none yet: **no transaction has been submitted** |

Nothing below this line claims a measured on-chain number. Every cost in
"Cost" is computed from the contract's source; it is labelled as computed,
not measured.

## Findings

**F0. There was no `src/wots.rs`.** WOTS+ lived privately inside
`src/hashkes.rs`. It is now `src/wots.rs`, public and generic over the hash.
`hashkes` delegates to it. A pinning test (`hashkes::keys_and_signatures_are_pinned`)
fixes Tesseract's keys and signatures to the bytes they had before the move.

**F1. Compact has no BLAKE2b, so byte-for-byte agreement with Tesseract's
keys is impossible today.** Tesseract hashes with BLAKE2b-256. Compact's
standard library offers `persistentHash`/`persistentCommit` (SHA-256),
`transientHash`/`transientCommit` (field-native, not stable across
upgrades), `keccak256` and `sha512`. It has no BLAKE2b,
and its lack of bitwise operators rules out writing one in Compact at any
reasonable cost. The contract therefore verifies `wots::Sha256`: the same
construction, parameters, framing, domain tags and addresses as Tesseract's
WOTS+, with SHA-256 in place of BLAKE2b-256. The vectors in
`vectors/wots-sha256.json` are what the contract must agree with, and it does
(see the cross-check). `vectors/wots-blake2b.json` holds the same cases under
Tesseract's real hash, for comparison. For Tesseract keys to verify on
Midnight unchanged, Midnight would need a BLAKE2b native, or Tesseract would
need a SHA-256 parameter set. This is a design decision for both projects,
not something this demo can settle.

**F2. Verification is a large circuit.** A WOTS+ verification is 35 chains of
up to 15 hash steps. A circuit cannot skip work, so all 525 steps are
computed and the right ones selected. Computed from the source:

| Hash | Input bytes | SHA-256 blocks | Count | Blocks |
|---|---|---|---|---|
| chain step `thF` | 116 | 2 | 525 | 1,050 |
| compress (35 ends) | 650 | 11 | 1 | 11 |
| message digest | 110 | 2 | 1 | 2 |
| key commitment | 69 | 2 | 1 | 2 |
| **`verifyWots` total** | | | | **1,065** |

`registerPqKey` hashes one 64-byte input (2 blocks). Whether a 1,065-block
SHA-256 circuit fits a single Midnight transaction (key generation, prover
memory, proving time, proof and transaction size) is the main open
measurement. Midnight documents no numeric circuit-size limit; an
unrelated 100,000-element hash failed key generation with the zkir process
killed. If `verifyWots` does not fit, the fallback is to split verification
across transactions (chains in groups, ends accumulated on the ledger, a
final compress). That fallback is not written yet, and it will be reported as
a constraint, not hidden.

**F3. Midnight's proof system is classical.** The contract proves "this
WOTS+ signature verifies" with Midnight's zk-SNARK, which rests on
elliptic-curve assumptions. A quantum adversary able to break those could
forge the proof without a valid signature. On Midnight today, the WOTS+
check is therefore attested by a non-post-quantum proof, and the
transaction is paid for and authorised by classical wallet keys. The demo
shows the primitive runs. It does not give post-quantum security end to end.

**F4. Registration cannot use Tesseract's cold signature.** SPEC §7a
accepts an operational certificate iff the pool's SLH-DSA cold signature
verifies. Verifying SLH-DSA in Compact would cost thousands more hash
blocks per registration. Instead, a registrant here is
`persistentHash(pad(32, "tesseract/demo/registrant"), secret)` for a secret
its wallet holds (Midnight's derived-identity pattern), proven by the same
classical SNARK. The counter and activation-delay rules of §7a are kept:

* a registration's counter must exceed both the current and the pending
  key's counter;
* a new key becomes current only `activationDelay` seconds after a time
  `notBefore` that must be later than the block's time, so no registrant can
  shorten the delay;
* until then the previous key stays current.

The delay is in Midnight block-time seconds, not Tesseract slots.

**F5. The one-time property is enforced on the ledger.** Signing two digests
with one WOTS+ key lets anyone forge. `verifyWots` records the digest each
key commitment has verified. A second, different digest under the same key
is refused. Registering a fresh key with a higher counter is the way to sign
again. This mirrors how Tesseract never reuses a one-time key, but here it
is a contract rule, not a property of a key-evolving scheme. The demo
verifies a single WOTS+ one-time key, not a full hash-KES signature with
its Merkle paths.

**F6. The signature stays private.** The signature is a private input of the
proof. The ledger records only the registrant, the message, the digest and
that the check passed. That is a property Tesseract's own chain does not
have, where signatures are in headers.

## Layout

```
contract/tesseract_wots.compact   the contract (not yet compiled)
scripts/crosscheck.mjs            circuit-by-circuit model over compact-runtime's persistentHash
vectors/wots-sha256.json          what the contract must agree with (from examples/wots_vectors.rs)
vectors/wots-blake2b.json         the same cases under Tesseract's BLAKE2b
```

## Reproduce

```sh
cargo run --release --example wots_vectors   # regenerate vectors (deterministic)
cd demo/midnight-preview
npm ci
npm run crosscheck
```

`crosscheck` models each circuit of the contract with the exact tuple types
it hashes and computes every hash with `@midnight-ntwrk/compact-runtime`
0.22.0's `persistentHash`, the same function a compiled circuit uses. It
agrees with the Rust reference on all five vectors: two valid signatures, a
tampered signature, a wrong message and a wrong slot offset. It does not
replace compiling the contract, and it cannot catch a Compact type error.

## Toolchain (Preview, per Midnight's compatibility matrix)

compact CLI 0.5.3, compiler 0.37.0 (language 0.29.0), compact-runtime
0.22.0, midnight-js 6.0.0, wallet SDK 2.0.1, proof server matching ledger 9.
Preview was relaunched as a new chain on 7 November 2026. A wallet funded
before then may hold no tDUST on the new chain.

## Safety rules for this demo

* Preview testnet only, test funds only.
* No seed phrase, private key or wallet file is ever committed, printed or
  stored in this repository. The deployment scripts will read the wallet
  seed from an environment secret at run time. `.gitignore` excludes `.env`.
* The secrets in `examples/wots_vectors.rs` are fixed test seeds, published
  on purpose. They are not keys of any kind.
