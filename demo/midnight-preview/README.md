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
| Preview run script (`npm run demo`): deploy, register, verify, record tx ids, proof times, sizes | written and typechecked against Midnight.js 6.0.0 / wallet SDK 2.0.1; **not yet run** |
| Deploy to Preview; land a registration and a WOTS+ verification | not done; handed to a local machine (see "Running on a local machine") |
| Transaction links | none yet: **no transaction has been submitted** |

No on-chain number has been measured yet. The cost table in F2 is computed
from the contract's source. The circuit sizes and key-generation results
under it were measured with compactc 0.37.0 in a cloud session (4 vCPU,
16 GB RAM).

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

Prover keys double with each k (11 MB at k=13, 90 MB at 16, 180 MB at 17,
722 MB at 19, 1.44 GB at 20). Extrapolated, `verifyWots`'s k=23 key would be
about 11.5 GB, beyond the Midnight.js limit, and its proof would need far
more memory than k=20's: on the order of 100 GB if proof-server memory also
doubles per k. That is an extrapolation, not a measurement. It is why this
demo verifies on Preview with the split contract.

## Layout

```
contract/tesseract_wots.compact   the contract: registration and one-transaction verifyWots (k=23)
contract/tesseract_wots_split.compact  the same check over 14 transactions (largest circuit k=19)
contract/wots_core.compact        WOTS+ circuits, included by both contracts
contract/pq_registry.compact      registration and the shared ledger, included by both contracts
scripts/crosscheck.mjs            circuit-by-circuit model over compact-runtime's persistentHash
vectors/wots-sha256.json          what the contract must agree with (from examples/wots_vectors.rs)
vectors/wots-blake2b.json         the same cases under Tesseract's BLAKE2b
src/simulate.ts                   local execution of the compiled contract: every rule, no network
src/demo.ts                       the Preview run; writes results/preview-run.json (-split.json)
src/prove-local.ts                proof time and size per circuit, no network; results/local-proving(-split).json
src/large-key-proving.ts          /prove requests for prover keys over 1 GiB (F7)
src/contract.ts                   picks the contract: DEMO_VARIANT=single (default) or split
src/sync.ts                       sync the Preview wallet and print its balances
src/config.ts                     Preview endpoints; refuses any chain but "Midnight Preview"
src/keys.ts, src/wallet.ts        wallet from an environment secret (after Midnight's Node.js wallet guide)
src/measure.ts                    proof timing and transaction-size recording
src/witnesses.ts                  the registrant secret, kept in the encrypted private state store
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
not: the key should be about 11.5 GB, beyond what Midnight.js can send
(`prove-local` builds such requests itself; `demo` does not), and the proof
server needed 9 GB at k=19 and over 14.6 GB at k=20. Record where it stops.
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

## Safety rules for this demo

* Preview testnet only, test funds only.
* No seed phrase, private key or wallet file is ever committed, printed or
  stored in this repository. The deployment scripts will read the wallet
  seed from an environment secret at run time. `.gitignore` excludes `.env`.
* The secrets in `examples/wots_vectors.rs` are fixed test seeds, published
  on purpose. They are not keys of any kind.
