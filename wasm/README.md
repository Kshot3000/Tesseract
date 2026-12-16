# Tesseract light client for WebAssembly

A verify-only build of Tesseract for `wasm32-unknown-unknown`. It rebuilds a
chain's genesis ledger from public data and validates blocks one at a time
with the same `Ledger::apply_block` a full node runs, in a browser or in
Node. It holds no secret and cannot sign.

Research prototype, testnet parameters only (see the repository's
[NOTICE](../NOTICE)).

## What it checks

Each block, against the chain as it stands:

- the parent hash, block number and slot order;
- the iVRF proof against the pool's on-chain commitment and the epoch nonce,
  and the leader check against the pool's stake snapshot;
- the hash-KES signature (a full signature, or an anchored slot half
  against a registered period anchor) under the KES key of the pool's
  current operational certificate;
- the body hash and every registration the body carries (commitments,
  operational certificates under the SLH-DSA cold key, period anchors).

A block is applied whole or not at all: it is validated on a copy of the
state and kept only if every check passes. `Ledger::apply_block` applies a
block's header before its registrations; a full node never sees the
difference because `chain::ChainStore` validates on a copy of the parent's
state, and the light client does the same. The test suite has a block with
a valid header and a bad registration to pin this.

## What it does not do (yet)

- **No fork choice or rollback.** It follows one chain. A host that sees a
  fork has to pick a branch itself and reopen from genesis to switch.
  Exposing `chain::ChainStore` is the next step.
- **No networking.** The host fetches the genesis and the blocks.
- **The genesis is trusted.** Whoever supplies `genesis.bin` chooses the
  pools and their keys. Pin its hash out of band, as Cardano nodes pin
  their genesis hash.
- **Every block from genesis.** There is no checkpoint or certificate to
  start from, so a client validates the whole chain. Starting from a
  post-quantum stake certificate is the open research item in
  [`docs/vote-aggregation.md`](../docs/vote-aggregation.md).
- **Not measured on a phone.** The timings below are from desktop Chromium
  and Node on a server core.

## Interface

Plain `extern "C"` exports over linear memory, with no imports and no
generated glue: any WebAssembly host can call them.
[`js/tesseract.mjs`](js/tesseract.mjs) wraps them for JavaScript:

```js
import { load, splitBlocks } from "./js/tesseract.mjs";

const lc = await load(await (await fetch("tesseract_wasm.wasm")).arrayBuffer());
const chain = lc.openChain(genesisBytes);      // throws if the genesis is refused
for (const block of splitBlocks(blocksBytes)) {
  const r = chain.apply(block);                // { ok, code, error }
  if (!r.ok) throw new Error(r.error);         // the chain is unchanged
}
chain.tip();                                   // { hash, blockNo, slot }
chain.nonce(epoch);                            // hex
chain.close();
```

| Export | Does |
|---|---|
| `tw_chain_open(genesis, len)` | Decode a genesis (`Genesis::encode`), verify its registrations, return a handle (null on refusal) |
| `tw_chain_apply(chain, block, len)` | Validate one block (`encode_block`) and apply it if valid |
| `tw_chain_tip(chain, out48)` | Tip hash, block number, slot |
| `tw_chain_nonce(chain, epoch, out32)` | An epoch's nonce, at most one epoch past the tip's |
| `tw_last_error(chain, out, cap)` | Why the last live-chain call was refused (null chain: why `tw_chain_open` failed) |
| `tw_chain_close(chain)` | Free the handle |
| `tw_hkes_verify`, `tw_hkes_verify_anchor`, `tw_hkes_verify_slot` | Hash-KES checks, as in the [C ABI](../ffi/README.md) |
| `tw_ivrf_verify` | iVRF proof check, returning the leader and nonce outputs |
| `tw_opcert_verify` | Operational certificate under an SLH-DSA cold key |
| `tw_alloc(len)`, `tw_free(p, len)` | Module memory for inputs and outputs (`tw_alloc` returns null for `len == 0` or an allocation that cannot be made) |

Return codes match the C ABI: `0` ok, `1` checked and refused, `-1` null
pointer, `-2` parameter out of range, `-5` does not decode.

Every non-ok chain call with a live handle sets its own `tw_last_error`
reason (issue #405). Read it after such a return: like `errno`, a successful
tip or nonce read leaves an earlier reason in place, while a successful apply
clears it. Null-chain calls and the standalone primitive checks have no handle
to store into and return a code only.

`fips204` and `fips205` pull in `getrandom`, which has no source of
randomness on `wasm32-unknown-unknown`. The module registers one that
always fails: verification needs none, and anything that would ask for it
(key generation, hedged signing) fails instead of running on a weak source.
On this target a panic aborts and traps the instance; none is expected on
any input, but a host that sees a trap must discard the instance.

## Genesis

[`src/genesis.rs`](../src/genesis.rs) holds a chain's genesis as public
data: the parameters, the genesis nonce, and for each pool its cold key,
stake, operational certificates, iVRF commitments for epochs 0 and 1 and,
under anchored hash KES, its first period anchor. `Forger::register` now
builds its entry with `Forger::genesis_pool` and applies it through the same
path, so a simulated ledger and one rebuilt from decoded bytes cannot drift
apart. `wire::decode_genesis` is strict: exact length, sane parameters
(non-zero sizes, `f` in (0, 1/2], cut-off and stability window inside an
epoch), a valid era schedule, distinct pools.

## Tests

```sh
wasm/run-tests.sh                    # Node, and Chromium if Playwright is installed
MAINNET=1 wasm/run-tests.sh          # also mainnet-size primitives (about 20 s more)
REQUIRE_BROWSER=1 wasm/run-tests.sh  # fail instead of skipping Chromium (what CI runs)
cargo test --release --manifest-path wasm/Cargo.toml   # the exports, called natively
```

`run-tests.sh` builds the module, runs the native generator
([`src/bin/vectors.rs`](src/bin/vectors.rs)) to simulate two chains (4
pools, 3 epochs at the small test parameters, one per KES construction),
and runs [`tests/suite.mjs`](tests/suite.mjs) in Node and then in headless
Chromium. Without Playwright the Chromium leg is skipped with a printed
message, so a green local run is not by itself browser evidence; CI installs
pinned Playwright and its Chromium and sets `REQUIRE_BROWSER=1`, which makes
a missing browser a failure rather than a skip (issue #247). The vectors are
generated at test time, not committed. The suite
checks, for each chain:

- every block applies, and the tip and next epoch's nonce match the native
  ledger;
- a replayed block, a block that does not extend the tip, three kinds of
  flipped byte and a truncated block are all refused, and the tip does not
  move;
- the block with a valid header and a bad registration is refused with
  the native ledger's reason, the tip does not move, and the honest next
  block still applies;
- a genesis that does not decode is refused with a reason.

With `MAINNET=1` it also checks one of each primitive at Cardano-mainnet
sizes (64 KES periods of 129,600 slots, 432,000-slot epochs), including
wrong slot, wrong index and tampered inputs: 81 checks in all. Thirteen of
them pin the JavaScript wrapper's side of the exports' C-style contract
(issue #238): a period of 2**32, a fractional or negative parameter, an
epoch of 2**64, and truncated or over-long 32-byte keys are all `ERR_PARAM`
before the module is called, where WebAssembly conversion alone would wrap
2**32 to period 0 and verify it, and a short key would be read past its
allocation. Callers using the raw exports still owe the documented pointer
and range contract themselves; the wrapper is the safe API. Six further
checks (issue #245, run with or without `MAINNET=1`) pin the wrapper's hex
codec and block-stream splitter as strict: `unhex` takes only an
even-length string of hex digits -- `parseInt` alone decoded `"-1"` as `ff`
and `"1g"`, `" 1"` and `"+1"` all as `01`, so corrupted hex silently became
bytes the caller never wrote -- and `hex`/`splitBlocks` take only a
`Uint8Array`. Verification always ran on the decoded bytes, so this was a
corrupted-input-detection defect, not a way past a cryptographic check.

## Measurements

On a 2.3 GHz Xeon server core, module 387 KiB (396,311 bytes), `opt-level = 3`
with LTO.
Chain: 348 blocks at the small test parameters, 4 pools.

| | Native | Node 22 | Chromium 158 |
|---|---|---|---|
| Validate 348 blocks, anchored hash KES (496 KiB) | 25 ms | 36 ms (103 µs/block) | 37 ms (105 µs/block) |
| Validate 348 blocks, full hash KES (660 KiB) | 36 ms | 49 ms (139 µs/block) | 45 ms (130 µs/block) |
| Hash-KES full signature, mainnet size (1,516 B) | 90 µs | 115 µs | 110 µs |
| Period anchor (694 B) | 40 µs | 51 µs | 51 µs |
| Anchored slot half (834 B) | 50 µs | 64 µs | 62 µs |
| iVRF proof, 432,000-slot epoch (641 B) | 3 µs | 11 µs | 9 µs |
| Operational certificate, SLH-DSA-128s (7,902 B) | 235 µs | 850 µs | 860 µs |

Medians of three runs. The WebAssembly columns include the wrapper's
copies in and out of module memory and, for blocks, each block's state
copy. At these rates a client validates a day of Cardano-mainnet blocks
(about 4,320 at `f = 1/20`) in roughly half a second, before download time.

The state copy stays cheap as pools grow: the ledger's pools are
copy-on-write (`Arc<Pool>`), so a copy shares every pool and a block copies
only the pools it changes. Before this change a copy cost 0.63 µs per pool
(each pool holds an ~8 KB SLH-DSA certificate), about 1.9 ms a block at
3,000 pools; it now costs 0.02 µs per pool. `chain::ChainStore`, which
copies the state for every block a full node validates, gains the same.

## Layout

| Path | What |
|---|---|
| `src/lib.rs` | The exports |
| `src/bin/vectors.rs` | Native generator for the test vectors (test keys from fixed seeds) |
| `js/tesseract.mjs` | JavaScript wrapper, no dependencies |
| `tests/suite.mjs` | The checks, shared by both runners |
| `tests/node.mjs`, `tests/browser.mjs` | Node and Chromium (Playwright) runners |
| `tests/native.rs` | The exports called natively, under `cargo test` |
| `run-tests.sh` | Build, generate, run |

## License

Apache-2.0, as the rest of the repository.
