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
cargo run --release --bin sim        # 8 pools, 6 small epochs of block production
cargo run --release --example bench  # costs and header size at Cardano mainnet parameters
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
| Hash-based KES (default) | **~2.3 KB** |
| ML-DSA-44 KES | ~4.7 KB |
| Cardano's CIP-1341 draft (ML-DSA-44, certificate in header) | ~6 KB (their estimate) |
| Today's Praos (not post-quantum) | ~1 KB |

Both fit Cardano's current 5,000-byte cap because each pool's operational
certificate is registered on chain once instead of riding in every header.
The scheme is a protocol parameter (`Params::kes_scheme`).

## Layout

| Path | What it is |
|---|---|
| [`docs/SPEC.md`](docs/SPEC.md) | The protocol: keys, leader election, block validity, randomness, security argument, open problems |
| [`docs/HARDWARE.md`](docs/HARDWARE.md) | Phones, CPUs and GPUs, and what "AI attack" resistance can and can't mean |
| `src/ivrf.rs` | Hash-based leader election |
| `src/hashkes.rs` | Hash-based KES (WOTS+ / two-layer XMSS^MT profile) |
| `src/kes.rs` | ML-DSA-44 KES, and the scheme switch |
| `src/block.rs` | Headers, operational certificates, cold keys |
| `src/ledger.rs` | The consensus rules: header validation and epoch randomness |
| `src/forge.rs` | What a stake pool runs to produce blocks |
| `src/bin/sim.rs` | Multi-pool simulator |
| `examples/bench.rs` | Costs at Cardano mainnet parameters |

## Roadmap

1. ~~Shrink headers under 5 KB~~ (done: operational certificates on chain, then hash-based KES).
2. **Exact-arithmetic leader threshold**, as Cardano does, so every node agrees bit for bit.
3. **Forks and chain selection** in the simulator, with adversarial pools (withholding, grinding, equivocation).
4. **Fix each epoch's stake distribution before its randomness exists.** Leader
   election for epoch `e` must use a stake snapshot taken before any input to
   `η_e`, as Praos does. Otherwise an adversary can grind by creating or emptying
   pools after seeing partial randomness. (From the independent review, issue #6.)
5. **Settle iVRF commitments deeply before they count.** A pool's commitment for
   epoch `e` must be buried at least `k` blocks (past the stability window) before
   `η_e` starts forming, so a short fork can't swap in a different commitment.
   (From the independent review, issue #6.)
6. **Midnight**: a post-quantum GRANDPA-style finality vote and the certificate-size problem it creates (see SPEC section 9).
7. **Hybrid mode** (Ed25519 + ML-DSA side by side) for a migration that matches Cardano's "verify old, sign new" plan.
8. **Light-client verification** on phones and in WASM.
9. Track CIP-1341 and align formats once it settles.
