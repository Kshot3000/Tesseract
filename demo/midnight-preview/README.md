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
| Contract layouts and logic agree with the Rust reference (`npm run crosscheck`) | done: all 6 vectors, all 256 byte values, checksum extremes |
| Contract compiles with compactc 0.37.0 (`compactc --skip-zk`) | done |
| Local execution of the compiled contract (`npm run simulate`) | done: all 30 checks pass |
| Split contract (14 transactions, largest circuit k=19): compiles, `npm run simulate:split` | done: all 38 checks pass (the 30 above, run through the 14 steps, plus 8 on sessions and groups) |
| Split contract proving keys | done: 238 s, peak 5.1 GB; sizes in F2 |
| `registerPqKey` proving keys | done: k=13 (4,186 rows); prover key 11,278,778 B, verifier key 2,121 B |
| `verifyWots` proving keys | **not produced.** k=23 circuit (~8.4M rows); see F2 and F7. Handed to a local machine |
| Proof time and size, split contract (`npm run prove-local:split`) | done, every circuit and all 12 groups: each proof 5,420 B; `registerPqKey` 1.3–1.5 s, `beginVerify` 18–24 s, `verifyChains` 76–80 s per group, `finishVerify` 19–23 s (`results/local-proving-split.json`) |
| Proof time and size, `verifyWots` | not measured: no keys (F7 predicts it cannot be proven with this stack) |
| Deploy to Preview; land a registration and a WOTS+ verification | **done with the split contract** (`npm run demo:split`): deploy, registration and a 14-transaction verification, all 16 `SucceedEntirely`; see "On Midnight Preview" |
| One-transaction `verifyWots` on Preview | not done: no keys (F2, F7) |
| Field-hash contract (F8): compiles, `npm run vectors:field`, `npm run simulate:field` | done: the circuits agree with `src/wots-field.ts` on all 6 cases; all 30 checks pass |
| Field-hash `verifyWotsField` proving keys and proofs | done: k=17, prover key 180,529,074 B; proof 18.7–24.5 s, 5,420 B (`results/local-proving-field.json`) |
| Many-time field-hash key, a tree of 2^10 keys (F9): `vectors:tree`, `simulate:tree`, proving | done: the circuits agree with `src/wots-tree.ts` on 9 cases; all 41 checks pass; one k=17 proof in 19.8–24.8 s (`results/local-proving-tree.json`) |
| Tesseract's bottom-tree size, 2^17 keys (F10): `native`, `vectors:tree17`, `simulate:tree17`, proving | done: native trees in 812–818 s on 4 cores, every node rechecked; the circuits agree on 9 cases; all 41 checks pass; one k=17 proof in 19.3–23.9 s (`results/local-proving-tree17.json`) |
| Bottom-tree-size key on Preview (`npm run demo:tree17`) | **done**: one registration, then leaves 7 and 131,071 verified in one transaction each, 9,645 B and 9,640 B, 19.1 s and 19.4 s of proving; all 4 transactions `SucceedEntirely` |
| Many-time key on Preview (`npm run demo:tree`) | **done**: one registration, then two signatures (leaves 7 and 8) verified in one transaction each, 9,645 B and 18.6 s of proving apiece; all 4 transactions `SucceedEntirely` |
| Field-hash verification on Preview (`npm run demo:field`) | **done in one transaction**: 9,646 B, 19.5 s of proving; all 3 transactions `SucceedEntirely`; see "On Midnight Preview" |

Everything here was measured with compactc 0.37.0 and proof server 9.0.2 in
a cloud session (4 vCPU, 16 GB RAM), except the cost table at the top of F2,
which is computed from the contract's source.

## On Midnight Preview

On 10 December 2026, `npm run demo:split` deployed the split contract,
registered the "valid" vector's one-time key commitment, waited out the
activation delay, and verified that vector's signature in 14 transactions.
Afterwards the contract's ledger read `verifications = 1`, with
`lastDigest` equal to the Rust reference's digest
(`e662589c63c90aec139e361b87514040`). The public indexer independently
places `finishVerify` in block 476178. Full record:
`results/preview-run-split.json`.

Contract address: `2862f6d296512835c2ea169cee4e01adbaedc863cc75f8f57b70e4b46c917152`

| Transaction | Block | Proof (s) | Size (B) | Transaction id |
|---|---|---|---|---|
| `deploy` | 475860 | none | 12,526 | `00d0535278c8b7e141c135701ed735faa327fc46067e1d6600c97cc513eea2ca67` |
| `registerPqKey` | 475864 | 1.5 | 9,406 | `008577c40c85fb18ab7e712f4ae4d8ab2232141fd432585cecdd489b92988f222c` |
| `beginVerify` | 475980 | 17.7 | 10,677 | `000bff3ac50499c738fff6587fb304390846594fb3853a4fe339bb385a88734006` |
| `verifyChains[0]` | 475996 | 76.5 | 9,583 | `004cd51d240eff3fc749e97b69833c8f95e1aed56bc7ee4b861f90f6a918eb8d66` |
| `verifyChains[1]` | 476012 | 77.3 | 9,583 | `004d408a79ff59c7c51609ac534c9077ed9f24d67b80a6f64f9b8c771c2746a2bd` |
| `verifyChains[2]` | 476028 | 75.6 | 9,583 | `00eb240ebfd15e47b2540be8883975df7df2c9376fb9ecc5e379773dc0e835ad98` |
| `verifyChains[3]` | 476044 | 74.5 | 9,583 | `00ceeac08bd5a55c67093c2ffc945feda48ac51f08b8a30f3f321b7211c1d6703e` |
| `verifyChains[4]` | 476060 | 74.9 | 9,583 | `00d6afb7874626e076f4b9bf8ddac2d460fedd0a044febe4aca63c8d8891c5b7cc` |
| `verifyChains[5]` | 476076 | 76.0 | 9,583 | `00ca56912d631c2341d21c8730401a77f7419904b9380c8c1dd6fd1d41cf3fa1eb` |
| `verifyChains[6]` | 476092 | 73.4 | 9,583 | `0063f13726a3c061cb6a8ee2a82e74551253808ec4876dffa6a4cec6c5e2378383` |
| `verifyChains[7]` | 476108 | 74.7 | 9,583 | `0006c6e468e2726f4cbfe6722da563292afbe927d5f5c6998dcfbb3d4e70f130c8` |
| `verifyChains[8]` | 476124 | 77.5 | 9,582 | `008448f89f0d7555b92eb6ce59ef6fcacd03b6492102373aa99fafd178cac16310` |
| `verifyChains[9]` | 476140 | 76.3 | 9,583 | `00e5e0a12f3a65ac8a8d0af08d3258b3feced43bfa1445aa540f49b2c5bf019132` |
| `verifyChains[10]` | 476156 | 74.2 | 9,583 | `00e07b6cf9138c6ee53687afd442cf96d3c7e9aa878a85322f373d0f311d6575ba` |
| `verifyChains[11]` | 476172 | 72.9 | 9,568 | `009cb33a1e22501e6f257e337d81176966a3fab8afd8f6cb011962c3561c053224` |
| `finishVerify` | 476178 | 18.0 | 12,526 | `00c8757ec10b201db77cab5e8ae48841b32d0342afa07a620ccd12652801887447` |

Size is the finalized transaction as submitted, proof and fee balancing
included. The indexer's raw transactions for `deploy`, `beginVerify` and
`finishVerify` have the same sizes; `deploy` and `finishVerify` are both
12,526 B by coincidence (their proven parts are 9,271 and 9,249 B). A
deploy carries no proof. The ids can be looked up on the Preview explorers
(preview.midnightexplorer.com, midnight-preview.subscan.io,
explorer.1am.xyz).

One verification costs 14 transactions, 138,183 B on chain and 939 s of
proving on this machine (12 groups at 73–78 s, `beginVerify` 18 s,
`finishVerify` 18 s). It took 20 minutes from the first proof to the last
block. The ledger also kept the 35 chain ends between steps, as F2 says.
Registration is one transaction of 9,406 B with a 1.5 s proof.

The run did not submit a tampered signature: in the split contract only
`finishVerify` can refuse one, after 13 paid transactions. Local execution
of the same compiled contract refuses it (`npm run simulate:split`).

**The field-hash contract (F8), in one transaction.** On the same day,
`npm run demo:field` deployed `tesseract_wots_field`, registered the field
vectors' "valid" key commitment and verified that vector's signature with
one `verifyWotsField` transaction. Afterwards the ledger read
`verifications = 1`, with the same `lastDigest`. Full record:
`results/preview-run-field.json`.

Contract address: `f7a0812efcc5b86c0a30df8bc40e40f251255645512da2ecf9d0aa2f7871ae4f`

| Transaction | Block | Proof (s) | Size (B) | Transaction id |
|---|---|---|---|---|
| `deploy` | 480191 | none | 8,168 | `00e023ac688d8d85bee108f7e080da1c63e3a670b8d06ef8326e0a3f53e4dbf270` |
| `registerPqKey` | 480195 | 1.8 | 9,399 | `003150591cdd77da76f7e5af3645242ee15077ce7582bd1d9bf07fa1c7bd127f3a` |
| `verifyWotsField` | 480313 | 19.5 | 9,646 | `004eecf4c1fd7cc4f89118deb5362c41c72be84b8f16991a6aab7a3a1e41065104` |

One verification: 1 transaction, 9,646 B and 19.5 s of proving, against
14 transactions, 138,183 B and 939 s for the split contract. The key is a
different one, with the catches F8 lists. This run checked its tampered
signature before the key was active, so the local refusal it records is
the activation rule's (`registrant has no active key yet`), not the
signature check's; `demo` now makes that check after activation, and
`npm run simulate:field` checks the signature refusal.

**The tree contract (F9): one registration, two signatures.**
`npm run demo:tree` deployed `tesseract_wots_tree` and registered the root
of the period-0 tree, one transaction for 1,024 one-time keys. After the
activation delay it verified two signatures under that one registration:
leaf 7 on the demo message, and leaf 8 on the same message at offset 8.
Afterwards the ledger read `verifications = 2`, with `lastDigest` equal to
leaf 8's Rust reference digest (`1fd33b7f00980f72ff0de18b0853956c`). The
tampered signature, checked once the key was active, was refused in local
execution by the signature check itself (`signature does not verify under
the registrant's active key`). Full record: `results/preview-run-tree.json`.

Contract address: `05e5d6e1e446de81dc964d02baa8ada30d0301a633bf748028ce09c38a046721`

| Transaction | Block | Proof (s) | Size (B) | Transaction id |
|---|---|---|---|---|
| `deploy` | 480501 | none | 8,167 | `00a17fe7477ea26fa0e0df29b38f45439c9d1780ba29a76bf2e98586f3888c39c9` |
| `registerPqKey` | 480505 | 1.6 | 9,399 | `00827e09a1a33480b00db5129af93ae6080e3d67c23453f9a16720f2851f54c39d` |
| `verifyWotsTree`, leaf 7 | 480623 | 18.6 | 9,645 | `00228159a8e08f9309162d94f3052efc7d39269779e867a1cf79af99dd0441cf71` |
| `verifyWotsTree`, leaf 8 | 480629 | 18.6 | 9,645 | `00936d5b9200dd929c9ce7965d775e9069dbd16b797a17a8500bd04e4fe199a3bf` |

**The bottom-tree contract (F10): one registration, leaves 7 and
131,071.** `npm run demo:tree17` deployed
`tesseract_wots_tree17` and registered the root of the period-0 tree of
2^17 keys. After the activation delay it verified leaf 7 on the demo
message, then leaf 131,071, the tree's last, on the demo's own message
(`last of 131,072 one-time keys`): two transactions under one
registration, 9,645 B and 9,640 B, with 19.1 s and 19.4 s proofs. The
ledger then read `verifications = 2`, with `lastDigest` equal to the
expected `406a4881e515ad3d142a978715950a83`. The tampered signature was refused in local
execution by the signature check. Full record:
`results/preview-run-tree17.json`.

Contract address: `1e7dbc79d4629e2eafa3f08fc67fb18e53ca89f31aab3065a0058ce02d40445e`

| Transaction | Block | Proof (s) | Size (B) | Transaction id |
|---|---|---|---|---|
| `deploy` | 481251 | none | 8,165 | `00fe07b868dc8e52e04d772a55e5d42c145f6b69fc8824c658b690868fbb502538` |
| `registerPqKey` | 481255 | 1.5 | 9,399 | `008b364c1569b68e3253eac82c32746e5ce16ba528ff3658562d568c294b2ed308` |
| `verifyWotsTree` (leaf 7) | 481373 | 19.1 | 9,645 | `00aa9aba2dd01570f5339558dc715cbd9d0827a8b83493de75436f8ee16638f462` |
| `verifyWotsTree` (leaf 131,071) | 481380 | 19.4 | 9,640 | `00988666b83f2899bb9881044d37432487f565f6f71e7fe9fe9a096a8ef348bf58` |

A 57-second video of this run, in the project site's style, is on the
site's Midnight section (`site/media/tesseract-midnight-preview.mp4`). Its
transaction ids, blocks, sizes and proof times come from
`results/preview-run-split.json`; the soundtrack is synthesized by
`video/music.mjs`, with no samples. To render it again (needs ffmpeg and
the pre-installed Playwright):

```
node video/render.mjs ../../site/media/tesseract-midnight-preview.mp4
node video/render.mjs --stills /tmp/stills    # one PNG per section, to check layout
```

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

`registerPqKey` hashes one 64-byte input (2 blocks).

Measured with compactc 0.37.0:

| Circuit | ZKIR instructions | `persistent_hash` ops | Circuit size |
|---|---|---|---|
| `registerPqKey` | 80 | 1 | k=13, 4,186 rows |
| `verifyWots` | 38,060 | 528 | k=23 (public parameters `bls_midnight_2p23`, 1,610,613,124 B) |

`zkir-v3` supports public parameters up to k=25, so `verifyWots` is in
range but near the top: 2^23 rows, against 2^13 for registration. On a
4 vCPU, 16 GB cloud session, `compactc` spent about 40 minutes of
single-core work before downloading the k=23 parameters. The operating
system then killed `zkir-v3` (exit -9), 2,564 s into the compile. The
sampled peak was 10.9 GB, but a second `zkir-v3` process (a mock compile
started to read the circuit size) was running for part of that time, so
this run does not settle whether key generation fits in 16 GB. A clean
re-run reached 5.7 GB in its first 100 s and was stopped when the work was
handed to a persistent machine. The ledger may cap circuit size too; that
is unmeasured until a deploy carries the verifier key. Also note that
`compactc` deletes its outputs when key generation fails, leaving only
`zkir/*.bzkir`. Re-run with `--skip-zk` to restore the contract module.

**The split verification (`contract/tesseract_wots_split.compact`).** The
same check, spread over 14 transactions so that no circuit is larger than
k=19:

1. `beginVerify` computes the message digest and its 35 digits, and opens a
   session of 12 chain groups.
2. `verifyChains`, once per group g = 0..11, takes the signature values of
   chains 3g..3g+2 as private inputs, walks each chain to its end, and
   records the 3 ends. The last group's third slot is padding: chain 35
   does not exist, its digit is 15, so no hash step is selected, and
   `finishVerify` ignores it.
3. `finishVerify` compresses the 35 ends, checks the key commitment against
   the registrant's key in force, applies the one-time rule (F5) and records
   the verification.

The checks, digits and chain addresses are `verifyWots`'s, so a signature
passes all 14 steps iff it passes `verifyWots`. Two things differ. The 35
chain ends become public in the ledger between steps. They are the public
key's values (`wots::public_key` computes the same 35), not the
signature's, so this reveals nothing the public key does not, and the
signature values stay private. And a verification is not atomic. A session
belongs to the caller that opened it, so no one else can overwrite its
groups (`npm run simulate:split` checks this, along with every
`verifyWots` rule).

Measured with compactc 0.37.0 (a chain costs about 157,000 rows; the
circuit around them about 12,600):

| Circuit | Circuit size | Prover key | Key generation (all circuits) |
|---|---|---|---|
| `beginVerify` | k=17, 73,259 rows | 180,422,392 B | |
| `verifyChains`, 3 chains | k=19, 484,107 rows | 721,532,281 B | 238 s, peak 5.1 GB |
| `finishVerify` | k=17, 84,962 rows | 180,372,592 B | |
| `verifyChains`, 5 chains (first version) | k=20, 799,127 rows | 1,443,024,741 B | 670 s, peak 10.1 GB |

Every verifier key is 2,121 B. The first version used 7 groups of 5 chains
(9 transactions). Its keys generated, but its proof did not fit (F7), so
the groups are now 3 chains.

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
that the check passed. The split contract also records the 35 chain ends
while a verification is open. Those are public-key values, not signature
values (F2). That is a property Tesseract's own chain does not have, where
signatures are in headers.

**F7. Proving is bounded by memory, and by Midnight.js below 1 GiB of
prover key.** Two limits, measured on a 4 vCPU, 16 GB cloud session with
proof server 9.0.2:

* *Midnight.js cannot send a prover key over about 1 GiB.* It sends the
  circuit's prover key to the proof server in every `/prove` request and
  builds that request in 32-bit WebAssembly (`createProvingPayload`). With
  stand-in keys, 1,024 MiB builds and 1,280 MiB fails with `RuntimeError:
  unreachable`. The 5-chain `verifyChains` key (1.34 GiB) failed this way.
  `src/large-key-proving.ts` builds the same request outside WebAssembly. It
  checks the result is byte-identical to `createProvingPayload`'s on keys up
  to 2^30 bytes (`npm run selftest:large-key`), and `npm run prove-local`
  uses it for keys at or over 1 GiB. The 3-chain circuits' keys are under
  1 GiB, so the Preview run uses Midnight.js unchanged.
* *The proof server's memory grows with k.* Proving one 5-chain group (k=20)
  with the request built as above, the proof server passed 14.6 GB and the
  kernel killed it. A 3-chain group (k=19) proved alone in 86.6 s with a
  peak of 9.06 GB, so the groups are 3 chains. With the client running
  beside it, the proof server must have that memory free.

* *Midnight.js cannot read a prover key over 2 GiB.* Its
  `NodeZkConfigProvider` loads keys with `fs.readFile`, which refuses files
  over 2 GiB (`ERR_FS_FILE_TOO_LARGE`, Node 22.23.5). No key in this demo
  reaches that; a k=23 key would. `src/large-key-loader.ts`
  (`LargeFileZkConfigProvider`) serves the same directory and delegates to
  `NodeZkConfigProvider`, except a prover key of 2 GiB or more, which it
  reads in chunks and puts through Midnight.js's own integrity check (size
  and SHA-256 against compactc's manifest, default mode `require`).
  `prove-local` and `demo` use it. `npm run selftest:large-key-loader`
  checks it on a synthetic bundle with a random key of 2.2 GiB
  (`LOADER_TEST_BYTES` sets the size), and it passed at 2.2 GiB and at
  4.4 GB, past 2^32:
  `NodeZkConfigProvider` refuses the key; the loader returns it byte for
  byte; a flipped byte and an unlisted key are refused; and the whole
  `/prove` request, built and sent by `src/large-key-proving.ts`, reaches a
  stand-in proof server intact (4,400,004,798 B). At 4.4 GB that took 24 s
  to load and verify, 40 s to load, build and send, and peaked at 13.7 GB
  of memory. Node's own `crypto` hash also refuses inputs over 2 GiB, so
  any code hashing a key must do it in chunks; Midnight.js's check uses a
  pure-JavaScript SHA-256 and does not hit this.

Prover keys double with each k (11 MB at k=13, 90 MB at 16, 180 MB at 17,
722 MB at 19, 1.44 GB at 20). Extrapolated, `verifyWots`'s k=23 key would be
about 11.5 GB: past both Midnight.js limits above, and its proof would need
far more memory than k=20's, on the order of 100 GB if proof-server memory
also doubles per k. That is an extrapolation, not a measurement. Proving it
would take a machine with that memory, plus `src/large-key-loader.ts` and
`src/large-key-proving.ts`, which both scripts already use; that path is
tested to 4.4 GB of key, not to 11.5 GB. It is why this demo verifies on
Preview with the split contract.

**F8. Over Midnight's field hash, the whole check fits in one
transaction, but the key is not Tesseract's and may not outlive an
upgrade.** Almost all of F2's cost is SHA-256 in a circuit. Compact also
offers Keccak-256 and `transientHash`, a hash built for circuits whose
output is a field element of BLS12-381's scalar field. One 15-step chain,
compiled each way with compactc 0.37.0 (the same fold as `chainEnd`):

| Chain hash | k, one chain | Prover key |
|---|---|---|
| SHA-256 (`persistentHash`) | 17 | 180,392,281 B |
| Keccak-256 (`keccak256`) | 16 | 88,087,940 B |
| `transientHash` | 10 | 889,304 B |

`contract/tesseract_wots_field.compact` verifies a WOTS+ signature whose
35 chains and key compression run over `transientHash`
(`contract/wots_field_core.compact`). The message digest, the digits, the
checksum, the registry and the one-time rule are the SHA-256 instance's,
and the commitment a registration publishes is the SHA-256 of the key's
root, so the registry is unchanged. `verifyWotsField` is one **k=17**
circuit with a 180,529,074 B prover key: the size of the split contract's
`beginVerify`, against k=23 for `verifyWots`. Proven locally, it takes
18.7 to 24.5 s and one 5,420 B proof (`results/local-proving-field.json`),
against 14 proofs and 939 s for the split contract. On Preview it verified
in one transaction of 9,646 B with a 19.5 s proof (block 480313, "On
Midnight Preview").

Keys and signatures come from `src/wots-field.ts`, which computes the
chains with compact-runtime's hash builtins, independently of the
contract's circuits. `npm run vectors:field` signs the shared cases
(same secret, key addresses, messages, and the Rust reference's digests)
into `vectors/wots-field.json` and checks that the contract's pure
circuits compute the same values; `npm run simulate:field` runs the 30
checks of `npm run simulate` against them. All pass.

Three catches:

* *It is a different key.* A field-hash key is a third parameter set,
  neither Tesseract's BLAKE2b nor F1's SHA-256. Its signature is 35 field
  elements, about 1,120 B against 560 B, and no Tesseract code outside this
  demo produces or checks it.
* *`transientHash` may change.* compact-runtime's documentation says it
  "is not guaranteed to persist between upgrades" and "should not be used
  to derive state data". A registered public key is exactly such state. If
  Midnight changes the hash, every key registered under it stops
  verifying and must be registered again. That loses liveness, not
  safety: a forgery still needs an attack on the new hash. Using this in
  earnest needs Midnight to commit to the hash for this purpose, or keys
  tagged with the hash version they were made under.
* *It is less studied.* The hash is algebraic, over the field (Midnight's
  runtime bundles a Poseidon implementation). Hash-based signatures rest on
  the hash alone, and algebraic hashes have had far less cryptanalysis,
  classical or quantum, than SHA-256 or BLAKE2b. The proof is also still
  Midnight's classical SNARK (F3).

So the field hash is the cheap way to check a post-quantum signature
inside Midnight, and the SHA-256 split contract is the conservative one.

**F9. Over the field hash, one registration can cover 1,024 signatures,
at no extra proving cost.** A WOTS+ key signs once, so F8's contract needs
a registration per signature. Tesseract's hash KES (`src/hashkes.rs`)
puts its one-time keys under a Merkle tree and publishes the root.
`contract/tesseract_wots_tree.compact` does the same over `transientHash`.
It registers the root of a tree of 2^10 WOTS+ keys. Leaf j is the key at
key index j, and node (level, i) hashes its children under the address
[layer, period, level, i], as `hashkes::Tree` does. `verifyWotsTree`
checks a signature at offset j and its 10-step authentication path to
the registered root. Each step's parent index must be the child's halved,
so the path pins the leaf's position. The one-time rule is per leaf: each
leaf signs one digest, keyed by the tree's commitment and the offset.

The 10 levels cost 10 more field hashes: `verifyWotsTree` is still one
k=17 circuit (prover key 180,536,243 B), proven locally in 19.8 to 24.8 s
(`results/local-proving-tree.json`). The cost moves off chain. Building a
tree is 1,024 key generations, about 575,000 field hashes: 101 to 104 s
on 4 cores here, through compact-runtime's JavaScript builtins at about
0.7 ms a hash. `src/wots-tree.ts` builds it, independently of the
circuits. `npm run vectors:tree` checks the circuits against it on 9 cases
(`vectors/wots-tree.json`), and `npm run simulate:tree` runs the 30
checks of `npm run simulate` plus these:
- a second leaf verifies with no new registration;
- a used leaf refuses a second digest, even after rotating back to its tree;
- a wrong sibling is refused;
- parent indices that do not follow from the offset are refused.

All 41 pass. On Preview, one registration was followed by two
verifications, of leaves 7 and 8, each one transaction of 9,645 B with an
18.6 s proof ("On Midnight Preview"). F8's catches all apply. Tesseract's own bottom tree has 2^17
leaves at mainnet parameters, 7 more levels in the circuit. Off chain,
that is about 128 times this build, which only a native implementation of
the hash would make practical (F10).

**F10. A tree of Tesseract's bottom-tree size, 2^17 keys, fits the same
circuit, and a native build of Midnight's hash makes it in under 14
minutes.** `contract/tesseract_wots_tree17.compact` is F9's contract at
height 17: one registration covers 131,072 signatures, as many as one
period of Tesseract's hash KES. The 7 extra levels are 7 more field
hashes, and `verifyWotsTree` stays one k=17 circuit (prover key
180,541,166 B), proven locally in 19.3 to 23.9 s
(`results/local-proving-tree17.json`).

Off chain, a key costs 561 field hashes (35 chain starts, 525 chain steps
and the compression), so the tree is about 74 million. Through
compact-runtime's JavaScript builtins, at about 0.7 ms a hash, that would
be some 3.6 hours on 4 cores here (128 times F9's build; not run).
`native/` is a small Rust builder over Midnight's own crates: the Poseidon
of `midnight-circuits` 7.3.0, as `midnight-transient-crypto` 3.1.0's
`transient_hash` calls it, the version `onchain-runtime-v3` 3.1.2 runs. It
makes no output that `transient_hash` would not, with two shortcuts: the
round precomputation, which `transient_hash` redoes on every call, is
done once, and the sponge state after a chain step's fixed prefix (tag,
public seed, layer, period, key) is computed once per key, so a step is 2
permutations instead of 5. A chain step costs 40 µs, against 134 µs for a
`transient_hash` call. On 4 cores the 2^10 tree takes 6.4 s (16 times
faster than JavaScript) and each 2^17 tree 812 to 818 s.

The builder is not trusted. `wots-tree-native selfcheck` compares the
sponge with `transient_hash` on inputs of every length up to 80 and on
chain steps. `npm run vectors:tree17` recomputes all 131,071 nodes above
the leaves in JavaScript and rederives 7 leaves (the first two, 7, 8, one
mid-tree and the last two) from the secret: 94 s per tree. Built natively,
the 2^10 vectors come out byte-identical to F9's. At height 17 the second
signature is by the tree's last leaf, 131,071, which only a path through
all 17 levels reaches. Its message is the demo's own (`last of 131,072
one-time keys`), and its digest comes from a `node:crypto` copy of
`wots::message_digest` that is first checked against the Rust reference's
6 digests. `npm run simulate:tree17` runs F9's 41 checks; all pass. On Preview, one
registration was followed by two verifications, of leaf 7 and the last
leaf, each one transaction of about 9.6 KB with a 19 s proof ("On
Midnight Preview").

For comparison, Tesseract's own BLAKE2b bottom tree takes 14.3 s on one
core of this machine (`cargo run --release --example bench`, "Hash KES:
build period tree"). This one takes 812 to 818 s on four, about 3,250
core-seconds, some 230 times more. Once a period (36 hours at mainnet parameters),
about 14 minutes on 4 cores fits, but the field hash is the costly part
of a Midnight many-time key, off chain as well as on.

## Layout

```
contract/tesseract_wots.compact   the contract: registration and one-transaction verifyWots (k=23)
contract/tesseract_wots_split.compact  the same check over 14 transactions (largest circuit k=19)
contract/tesseract_wots_field.compact  registration and one-transaction verifyWotsField over transientHash (k=17, F8)
contract/tesseract_wots_tree.compact  the same under a tree of 2^10 one-time keys: one registration, 1,024 signatures (k=17, F9)
contract/tesseract_wots_tree17.compact  the same at height 17, Tesseract's bottom-tree size: 131,072 signatures (k=17, F10)
contract/wots_core.compact        WOTS+ circuits, included by all four contracts
contract/wots_field_core.compact  WOTS+ chains and key compression over transientHash (F8)
contract/pq_registry.compact      registration and the shared ledger, included by all four contracts
scripts/crosscheck.mjs            circuit-by-circuit model over compact-runtime's persistentHash
vectors/wots-sha256.json          what the contract must agree with (from examples/wots_vectors.rs)
vectors/wots-blake2b.json         the same cases under Tesseract's BLAKE2b
vectors/wots-field.json           the same cases with field-hash chains (from src/vectors-field.ts)
src/wots-field.ts                 field-hash WOTS+ off chain: keys, signing, verification (F8)
src/vectors-field.ts              writes vectors/wots-field.json and checks the circuits against it
vectors/wots-tree.json            field-hash signatures with authentication paths (from src/vectors-tree.ts)
vectors/wots-tree17.json          the same under the 2^17 trees, the second signature by the last leaf (F10)
src/wots-tree.ts                  a tree of field-hash keys off chain: leaves, nodes, paths (F9)
src/vectors-tree.ts               writes vectors/wots-tree(17).json and checks the circuits against it
native/                           native tree builder over Midnight's Poseidon; checked, not trusted (F10)
src/simulate.ts                   local execution of the compiled contract: every rule, no network
src/demo.ts                       the Preview run; writes results/preview-run.json (-split, -field, -tree, -tree17)
src/prove-local.ts                proof time and size per circuit, no network; results/local-proving(-split, -field, -tree, -tree17).json
src/large-key-proving.ts          /prove requests for prover keys over 1 GiB (F7)
src/large-key-loader.ts           loads prover keys over 2 GiB, with Midnight.js's integrity check (F7)
src/contract.ts                   picks the contract: DEMO_VARIANT=single (default), split, field, tree or tree17
src/sync.ts                       sync the Preview wallet and print its balances
src/config.ts                     Preview endpoints; refuses any chain but "Midnight Preview"
src/keys.ts, src/wallet.ts        wallet from an environment secret (after Midnight's Node.js wallet guide)
src/measure.ts                    proof timing and transaction-size recording
src/witnesses.ts                  the registrant secret, kept in the encrypted private state store
video/                            the run as a video: scene.html (frames), music.mjs (soundtrack), render.mjs
```

The vectors are six cases: two valid signatures under different keys, a
tampered signature, a wrong message, a wrong slot offset, and a genuine
second signature by the first key (`reuse-same-key`), which the contract
must refuse because that one-time key has already signed.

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
agrees with the Rust reference on all six vectors. It does not replace
compiling the contract, and it cannot catch a Compact type error.

Compile and simulate (needs `compactc` 0.37.0: the "tesseract" cloud
environment's setup script installs it, checksum-pinned, from Midnight's
GitHub release):

```sh
npm run compile      # managed/tesseract_wots: contract module, keys, zkir
npm run simulate     # every contract rule, locally, no network

npm run compile:split     # managed/tesseract_wots_split (about 4 minutes, 5 GB)
npm run simulate:split    # the same rules, plus sessions and groups

npm run compile:field     # managed/tesseract_wots_field (under a minute)
npm run vectors:field     # vectors/wots-field.json, checked against the circuits
npm run simulate:field    # the same rules, field-hash signatures (F8)

npm run compile:tree      # managed/tesseract_wots_tree (under a minute)
npm run vectors:tree      # vectors/wots-tree.json: builds two trees, about 2 minutes each on 4 cores
npm run simulate:tree     # the same rules plus the tree's own (F9)

npm run native            # native/: the tree builder (Rust), then its self-check
npm run compile:tree17    # managed/tesseract_wots_tree17
npm run vectors:tree17    # vectors/wots-tree17.json: two 2^17 trees, about 16 minutes each on 4 cores
npm run simulate:tree17   # the same 41 checks at height 17 (F10)
```

`tesseract_wots` and `tesseract_wots_split` include the same
`wots_core.compact` and `pq_registry.compact`. Moving that code out of
`tesseract_wots.compact` left its ZKIR byte-identical.

Proving and the Preview run need Midnight's proof server, pinned to the
version the compatibility matrix gives for ledger 9, on localhost:6300. It
downloads public proving parameters from `srs.midnight.network`. In a cloud
session, where outbound traffic goes through the session's proxy:

```sh
dockerd > /tmp/dockerd.log 2>&1 &
docker run -d --name proof-server --network host \
  -e HTTPS_PROXY="$HTTPS_PROXY" -e NO_PROXY=localhost,127.0.0.1 \
  -v /root/.ccr/ca-bundle.crt:/etc/ssl/certs/ca-certificates.crt:ro \
  midnightntwrk/proof-server:9.0.2
npm run prove-local        # proof time and size per circuit; nothing submitted
npm run prove-local:split  # the split contract's circuits, every group
npm run prove-local:field  # registerPqKey and verifyWotsField (F8)
npm run prove-local:tree   # registerPqKey and verifyWotsTree (F9)
npm run prove-local:tree17 # the same at height 17 (F10)
```

The proof server's memory is the limit (F7): a k=19 `verifyChains` proof
peaks at about 9 GB in the proof server, beside the client's own copies of
the 722 MB key. If the container's parameter downloads fail after a session
restart (its proxy settings are fixed when it is created), recreate it, and
mount the host's parameter cache so it needs no download:
`-v ~/.cache/midnight/zk-params:/var/cache/midnight/zk-params`.

The Preview run (testnet only) also needs the Preview wallet's secret in
the environment:

```sh
export WALLET_MNEMONIC=...            # from a secret store; never in a file here
export PRIVATE_STATE_PASSWORD=...     # encrypts midnight-level-db/
npm run sync                          # balances only
npm run demo                          # deploy, register, wait, verify; results/preview-run.json
npm run demo:split                    # the same with the split contract; results/preview-run-split.json
npm run demo:field                    # the field-hash contract (F8); results/preview-run-field.json
npm run demo:tree                     # one registration, two leaves verified (F9); results/preview-run-tree.json
npm run demo:tree17                   # the same at height 17: leaves 7 and 131,071 (F10); results/preview-run-tree17.json
```

`demo:split` submits 16 transactions: deploy, register, `beginVerify`, 12
`verifyChains` and `finishVerify`. Interrupted, it resumes with
`CONTRACT_ADDRESS`: it continues an open session on the same digest and
skips groups already verified.

`demo` checks over RPC that the node is `Midnight Preview` before it builds
a wallet. It shows a tampered signature refused in local execution, before
any proof or fee. Then it waits out the activation delay (60 s by default,
`ACTIVATION_DELAY_SECONDS`) and verifies the valid signature on chain. It
records each transaction's id, block, proving time and serialized size.

## Running on a local machine (handoff)

For running the demo on a persistent machine instead of a cloud session.
The cloud-proxy flags in "Reproduce" are not needed here. A persistent
machine also keeps the state that a cloud container loses between runs.

**Needs:** Linux x86-64 (for another platform, take the matching asset
from the same Compact release), Node.js 22.12 or later, Docker, git, about
2 GB of disk for the k=23 public parameters, and as much RAM as possible.
`verifyWots` is a k=23 circuit, and its key generation was killed on a
16 GB machine (F2). Give it 24 GB or more if the machine has it. Key
generation runs mostly on one core and takes about 40 minutes before it
reaches the memory-heavy step. If it is killed with 24 GB or more, record
that as the finding. Even if its keys generate, F7 predicts the proof will
not on a small machine: the key should be about 11.5 GB, beyond what
Midnight.js can read or send (`prove-local` and `demo` load and send such
keys themselves, tested to 4.4 GB), and the proof server needed 9 GB at k=19
and over 14.6 GB at k=20. Before proving, run `LOADER_TEST_BYTES=12000000000
npm run selftest:large-key-loader` (needs about 40 GB free and 12 GB of
temporary disk) to check the key path at that size. Record where it stops.
The split contract (`npm run compile:split`, `prove-local:split`,
`demo:split`) is the path that runs on a 16 GB machine.

```sh
git clone https://github.com/Kshot3000/Tesseract && cd Tesseract
git checkout ccr-900e87f3-nbyo3d          # until the demo is merged to main

# Compact compiler 0.37.0, checksum-pinned (the same steps as the cloud setup script)
curl -fsSL -o /tmp/compactc.zip https://github.com/midnightntwrk/compact/releases/download/compactc-v0.37.0/compactc_v0.37.0_x86_64-unknown-linux-musl.zip
echo "883166d4f9aff4eca22173728335d6697dc5ff00ca447892905b57d903391f27  /tmp/compactc.zip" | sha256sum -c -
mkdir -p ~/.local/compactc-0.37.0 && unzip -oq /tmp/compactc.zip -d ~/.local/compactc-0.37.0
export PATH="$HOME/.local/compactc-0.37.0:$PATH" && compactc --version   # 0.37.0

# Proof server 9.0.2 (ledger 9), reachable from this machine only
docker run -d --name proof-server -p 127.0.0.1:6300:6300 midnightntwrk/proof-server:9.0.2

cd demo/midnight-preview
npm ci
npm run crosscheck     # model vs Rust vectors; no compiler needed
npm run compile        # managed/tesseract_wots, with proving keys
npm run simulate       # every contract rule, locally
npm run prove-local    # proof time and size; results/local-proving.json
```

**The wallet.** Use the Preview *testing* wallet only: its phrase must
control nothing on mainnet. Put the secret in the shell environment from
a secret store or password manager, never in a file in this repository:

```sh
export WALLET_SEED=...              # hex seed, or WALLET_MNEMONIC=... for a phrase
export PRIVATE_STATE_PASSWORD=...   # 16+ characters, 3 of 4 character classes
npm run sync                        # tNIGHT and DUST balances only
npm run demo                        # deploy, register, wait, verify
```

If the wallet holds tNIGHT but no DUST yet, `demo` registers the tNIGHT for
DUST generation and waits until it has enough to pay fees (5 DUST by
default; `FEE_BUDGET_SPECK`).

**State to keep on the machine.** Back up `midnight-level-db/` (encrypted
with `PRIVATE_STATE_PASSWORD`). It holds the demo's registrant secret and the
deployed contract's maintenance key. Without it, a later run cannot act as
the same registrant, and it deploys and registers afresh. `wallet-state-*.json`
only speeds up syncing. All of these are git-ignored.

**Resuming.** If a run stops after its registration has landed, start it
again with `CONTRACT_ADDRESS=<address from results/preview-run.json>`. It
attaches to that contract, skips a registration that is already there, and
continues to the verification.

**Hand back.** Commit `results/preview-run.json` and
`results/local-proving.json`, which hold no secret: transaction ids,
blocks, times, sizes. Then put the transaction ids and the measured
numbers in "Status" and in issue #126. Label them as measured on Preview,
with the machine they were proven on.

### On Windows with WSL

Run everything inside WSL, following Midnight's Windows setup guide: WSL 2
with an Ubuntu distribution (`wsl -l -v` shows VERSION 2), and Docker
Desktop on the WSL 2 backend with integration turned on for that Ubuntu
distribution. Then:

* **Work in the Linux filesystem.** Clone into `~` inside Ubuntu, not under
  `/mnt/c`, so builds are not slowed by the Windows filesystem and git
  leaves Linux line endings alone. Use the Linux `x86_64` compiler asset
  above. Install Node.js 22.12 or later inside Ubuntu: the Windows Node.js
  is not on the WSL path.
* **Give WSL enough memory.** WSL 2 gets only part of the machine's RAM by
  default, and Docker Desktop's containers share it. `verifyWots` key
  generation was killed on a 16 GB machine, and the proof server needs a
  comparable amount to prove it. Before compiling, raise the limit in
  `%UserProfile%\.wslconfig` to as much as Windows can spare, then run
  `wsl --shutdown` and reopen Ubuntu. Stop the proof server while keys are
  being generated:

  ```ini
  [wsl2]
  memory=24GB
  ```
* **Docker from the Ubuntu shell.** With Docker Desktop running, the
  `docker run ... -p 127.0.0.1:6300:6300 ...` line above works as written,
  and `http://127.0.0.1:6300` is reachable from Ubuntu. If `unzip` is
  missing, run `sudo apt-get install -y unzip`.
* **Keep the secret in WSL.** Set `WALLET_SEED` / `WALLET_MNEMONIC` and
  `PRIVATE_STATE_PASSWORD` in the Ubuntu shell session only. Don't put them
  in a Windows-side file, especially in a synced folder such as OneDrive.
  `midnight-level-db/` lives in the Ubuntu checkout; back it up from there.

## Toolchain (Preview, per Midnight's compatibility matrix)

compiler 0.37.0 (language 0.29.0), compact-runtime
0.22.0, midnight-js 6.0.0, wallet SDK 2.0.1, proof server 9.0.2 (ledger 9).
Preview was relaunched as a new chain on 7 November 2026. A wallet funded
before then may hold no tDUST on the new chain.

## License

The demo is Apache-2.0, like the rest of the repository (`LICENSE` at the
root). Its npm dependencies keep their own licenses. Most are MIT or
Apache-2.0. A few are GPL-3.0 and come in through the Midnight SDK:
`@substrate/connect`, `@substrate/connect-*`, `smoldot` (with the Classpath
exception) and `@subsquid/*`. `npm install` fetches them, and they are not
committed here. Anyone who ships a bundle of this demo has to meet those
packages' terms. The native builder's crates, Midnight's included, are
Apache-2.0, MIT or similar.

## Safety rules for this demo

* Preview testnet only, test funds only.
* No seed phrase, private key or wallet file is ever committed, printed or
  stored in this repository. The deployment scripts will read the wallet
  seed from an environment secret at run time. `.gitignore` excludes `.env`.
* The secrets in `examples/wots_vectors.rs` are fixed test seeds, published
  on purpose. They are not keys of any kind.
