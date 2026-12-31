# Tesseract

Tesseract is a research prototype of **post-quantum proof-of-stake consensus** for
Cardano-family chains (Cardano and Midnight). It keeps the structure of Ouroboros
Praos and replaces every piece of elliptic-curve cryptography that a quantum
computer would break:

| Praos today | Breaks under Shor? | Tesseract |
|---|---|---|
| ECVRF (Ed25519) for private leader election | Yes | **Hash-based indexed VRF** (Esgin et al., ePrint 2022/993) |
| KES: sum-composed Ed25519 for block signing | Yes | **Hash-based KES**: a WOTS+ one-time key per slot under a two-layer hash tree (default), or a Merkle tree of ML-DSA-44 keys (FIPS 204). Both forward secure. |
| Ed25519 cold key signing the operational certificate | Yes | **SLH-DSA-SHA2-128s** (FIPS 205, hash-based), certificate registered on chain |
| Blake2b-256 hashing | No (Grover only halves security) | Blake2b-256, domain-separated |

> **Status: research prototype. Not audited. Do not use to secure value.**

## Try it

Needs Rust 1.85 or newer.

```sh
cargo test --release                 # unit and consensus-rule tests
TESSERACT_FUZZ_ITERS=1000000 cargo test --release --test adversarial   # long fuzz of every wire decoder
cargo run --release --bin sim        # 8 pools, 6 small epochs of block production
cargo run --release --bin netsim -- adv=0.3 seed=1   # per-node chains, network delay, adversary (mode=withhold|equivocate|grind|coordinate), common-prefix check
cargo run --release --bin netsim -- fin=1 adv=0.3 mode=coordinate   # finality gadget with post-quantum votes; equivocating voter
cargo run --release --bin netsim -- kes=anchored adv=0.3   # anchored hash KES: 1.6 KB headers, period anchors carried in blocks
cargo run --release --example bench  # costs and header size at Cardano mainnet parameters
ffi/run-tests.sh                     # the C ABI, tested from C and (with ghc installed) Haskell
wasm/run-tests.sh                    # the WebAssembly light client, validating a chain in Node and Chromium
```

Results on a 2.3 GHz Xeon server core (`bench`):

| Operation | Time |
|---|---|
| Build iVRF commitment for a 432,000-slot epoch (once per epoch) | ~230 ms |
| iVRF verify (per block) | ~0.004 ms |
| Hash KES: sign / verify header | ~0.06 ms / ~0.11 ms |
| Hash KES: build a period's 2^17-leaf tree (once per 36 h, ahead of time) | ~15 s |
| ML-DSA-44 KES: sign / verify header | ~0.4 ms / ~0.09 ms |
| Full header validation in the simulator | ~0.1 ms |

Header size at mainnet parameters:

| Block-signing scheme | Header |
|---|---|
| Hash-based KES, anchored (period half registered on chain once per pool per KES period, SPEC §7b) | **~1.6 KB** (1,598 B, PQ-only era) |
| Hash-based KES (default) | ~2.3 KB (2,280 B, PQ-only era) |
| ML-DSA-44 KES | ~4.7 KB (4,693 B, PQ-only era) |
| Cardano draft CIP in CIPs PR #1341 (ML-DSA-44 KES leaf, certificate in header) | ~6 KB (their estimate) |
| Today's Praos (not post-quantum) | ~1 KB |

All stay under 5,000 bytes, the most Cardano's constitution allows for the
`maxBlockHeaderSize` parameter (guardrail MBHS-01), because each pool's operational
certificate is registered on chain once instead of riding in every header. Mainnet's
current value is 1,100 bytes, so either would still need a parameter change, but not a
change to the guardrail.
The scheme is a protocol parameter (`Params::kes_scheme`).

## Layout

| Path | What it is |
|---|---|
| [`docs/SPEC.md`](docs/SPEC.md) | The protocol: keys, leader election, block validity, randomness, security argument, open problems |
| [`docs/HARDWARE.md`](docs/HARDWARE.md) | Phones, CPUs and GPUs, and what "AI attack" resistance can and can't mean |
| `src/ivrf.rs` | Hash-based leader election |
| `src/hashkes.rs` | Hash-based KES (WOTS+ / two-layer XMSS^MT profile) |
| `src/checkpoint.rs` | Durable hash-KES checkpoint storage: atomic write-ahead save/load (SPEC §12) |
| `src/kes.rs` | ML-DSA-44 KES, and the scheme switch |
| `src/block.rs` | Headers, operational certificates, cold keys |
| `src/wire.rs` | Strict decoding of everything received from peers: total, bounded, canonical (SPEC §6a) |
| `src/ledger.rs` | The consensus rules: header validation and epoch randomness |
| `src/forge.rs` | What a stake pool runs to produce blocks |
| `src/scheme.rs` | Header scheme-id registry and era schedule (classical, hybrid, PQ-only) |
| `src/chain.rs` | Chain selection: competing branches, longest chain, rollback limit `k` |
| `src/mempool.rs` | Registration mempool: submission, inclusion, re-broadcast after a rollback |
| `src/bin/sim.rs` | Multi-pool simulator (single chain) |
| `src/bin/netsim.rs` | Network simulator: each pool runs its own node, with delays and forks |
| `examples/bench.rs` | Costs at Cardano mainnet parameters |
| [`ffi/`](ffi/README.md) | C ABI for hash KES, the iVRF, the leader check and SLH-DSA opcerts, with Haskell bindings, for a node written in another language |
| `src/genesis.rs` | A chain's genesis as public data, so any client can rebuild the genesis ledger |
| [`break-it/`](break-it/README.md) | The page at `site/break`: rewrite blocks with stolen test keys and see which the ledger refuses |
| [`wasm/`](wasm/README.md) | Verify-only light client for WebAssembly: validates every block in a browser or Node |
| [`l2/`](docs/layer2.md) | Layer 2 prototype for Cardano and Midnight: ML-DSA (post-quantum) accounts, a Cardano settlement contract with one-transaction fraud proofs, a way to Midnight and back. Test runs on Cardano Preprod and Midnight Preview only, not audited, and separate from the consensus protocol |

## Migration plan

How a chain gets from today's classical cryptography to post-quantum, in
SPEC §11 with the reasoning:

1. **Classical era** (today): Ed25519 credentials.
2. **Hybrid era**: every header carries an Ed25519 signature **and** a
   post-quantum (hash-based) signature, and both must verify. This guards
   against quantum attacks and against flaws in young PQ code at the same time.
3. **PQ-only era**: after a hard fork that names a **checkpoint** block, so
   classical-era history can't be rewritten with forged classical signatures.
4. Throughout: hash-based crypto in consensus wherever it fits (leader election,
   block signing, cold keys), and ML-DSA for wallets and transactions.

## Roadmap

1. ~~Shrink headers under 5 KB~~ (done: operational certificates on chain, then hash-based KES).
2. ~~Deterministic leader threshold~~ (done: big-integer fixed point, no floats, `src/leader.rs`).
3. ~~Forks and chain selection~~ (done: `chain.rs` and `netsim`, with private-chain, equivocation and nonce-grinding adversaries, `mode=` in `netsim`, and a per-slot common-prefix check that a majority attacker is shown to break. Partial-release selfish mining and adaptive corruption are still to do).
4. ~~Fix each epoch's stake distribution before its randomness exists~~ (done: stake
   for epoch `e` is the snapshot at the start of epoch `e - 1`, SPEC rule 7.0).
5. ~~Settle iVRF commitments deeply before they count~~ (done: a commitment for
   epoch `e` must land a stability window before epoch `e - 1` starts, SPEC rule 7.1).
6. ~~Hybrid-era headers~~ (done: scheme-id registry, era schedule, Ed25519 AND
   post-quantum signatures, checkpointed cutover; SPEC §11).
7. **Midnight**: a post-quantum GRANDPA-style finality vote and the certificate-size problem it creates (see SPEC section 9). In progress: `netsim fin=1` runs a finality gadget with real hash-KES votes. Safety held against an equivocating voter below the stake threshold and broke above it (SPEC §8b). Prevote/precommit rounds and catch-up are still to do.
8. **Post-quantum vote aggregation** for Peras/Leios-style certificates (the main open research item; see `docs/signature-choice.md`). In progress: `src/vote.rs` has hash-KES votes and ALBA lottery and Telescope certificates. Telescope over short votes (one period anchor per seat per KES period) measured at ~134 KB against 634 KB for all votes (500 seats), below the best cited lattice scheme (~190 KB) (`docs/vote-aggregation.md`).
9. **Light-client verification** on phones and in WASM. In progress: `wasm/` validates a whole chain from its public genesis in Node and Chromium at about 100-140 µs a block (`wasm/README.md`). Fork choice in the client, starting from a certificate instead of genesis, and a phone measurement are still to do.
10. Track the ML-DSA KES draft CIP (CIPs PR #1341, no CIP number yet) and align formats once it settles.
11. ~~Carry registrations in blocks~~ (done: iVRF commitments and operational
    certificates are block-body transactions, timed from the landing slot and
    local to the carrying block's branch; SPEC §12).

## License

Tesseract is licensed under the [Apache License, Version 2.0](LICENSE). See
[NOTICE](NOTICE). This covers the code, the specification and the white paper
in this repository. Dependencies keep their own licenses. The Midnight demo's
npm dependencies include a few GPL-3.0 packages that come in through the
Midnight SDK (`@substrate/connect`, `smoldot`, `@subsquid/*`). They are
fetched by `npm install` and are not part of this repository.
