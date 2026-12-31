# Rewrite the chain

The code behind [`site/break`](../site/break/index.html). A visitor changes a block of a small
chain, picks what the attacker has, and the page signs that block and all later ones again with
those keys. `Ledger::apply_block`, the function a Tesseract node runs, decides which ones pass.

| The attacker has | Classical | Hybrid | Post-quantum only |
|---|---|---|---|
| No keys | Refused | Refused | Refused |
| A quantum computer: every pool's Ed25519 key | Rewritten up to the first hybrid block | Refused | Refused |
| A flaw in the hash signatures: every pool's hash KES key | Refused | Refused | Rewritten |
| Both | Rewritten | Rewritten | Rewritten |

`tests/forge.rs` checks every cell of this table, including the ledger's error.

**What it does not show.** The attacker is handed the keys; nothing here breaks Ed25519. The chain
has four pools, 34 blocks and the test parameters of `Params::small`, with each era cut to 300
slots. Leader election is hash-based in every era, so the classical era here loses less than
Cardano would: its elliptic-curve VRF falls to the same attack. The checkpoint at cutover is not
part of this chain. `tests/eras.rs` in the main crate tests it.

## Files

- `src/lib.rs`: decodes the chain, forges, and the functions the page calls.
- `src/bin/chain.rs`: makes the chain from fixed test seeds.
- `chain.bin`: that chain, which goes into the WebAssembly.
- `build.sh`: builds `site/break/break.wasm`.

After a change here, or to the ledger's rules:

```sh
cargo run --release --bin chain -- chain.bin   # in break-it/, about 15 s
./build.sh
cargo test --release
node --test ../site/tests/break.test.cjs
```

Skip the first step if the chain's format and rules are unchanged: it gives the same blocks but new
certificates, and so another `break.wasm`. CI compares `break.wasm` with a fresh build. Rust 1.100.1
gives the committed bytes; another version can give others. `rustup toolchain install 1.100.1 --target wasm32-unknown-unknown` and
`RUSTUP_TOOLCHAIN=1.100.1 ./build.sh` get them on any machine.

This crate signs with secret keys, all of them public test seeds. The verify-only light client in
[`wasm/`](../wasm/README.md) stays separate and holds none.
