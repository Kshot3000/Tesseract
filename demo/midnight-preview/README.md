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
| `registerPqKey` proving keys | done: k=13 (4,186 rows); prover key 11,278,778 B, verifier key 2,121 B |
| `verifyWots` proving keys | **not produced.** k=23 circuit (~8.4M rows); see F2. Handed to a local machine |
| Proof time and size (`npm run prove-local`) | not measured yet |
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

If `verifyWots` does not fit, on key generation, on the proof server's
memory at proving time, or on chain, the fallback is to split
verification across transactions. `beginVerify` fixes the digest and its
digits. Seven `verifyChains` calls each check 5 of the 35 chains (about
150 SHA-256 blocks, roughly k=19), reading their digits from the ledger.
`finishVerify` compresses the 35 ends and compares the result with the
registered key. That keeps the signature private and the security the same,
at the cost of 9 transactions per verification. It is not written yet. If
it is needed, the README will report it as a constraint of Midnight's
current stack.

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
src/simulate.ts                   local execution of the compiled contract: every rule, no network
src/demo.ts                       the Preview run; writes results/preview-run.json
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
```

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
npm run prove-local  # proof time and size per circuit; nothing submitted
```

The Preview run (testnet only) also needs the Preview wallet's secret in
the environment:

```sh
export WALLET_MNEMONIC=...            # from a secret store; never in a file here
export PRIVATE_STATE_PASSWORD=...     # encrypts midnight-level-db/
npm run sync                          # balances only
npm run demo                          # deploy, register, wait, verify; results/preview-run.json
```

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
that as the finding, and use the split verification described in F2.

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
