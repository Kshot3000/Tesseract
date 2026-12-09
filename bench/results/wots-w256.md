# WOTS+ Winternitz w=256 tradeoff — measured (issue #59)

Bench-only prototype: `cargo run --release --example wots_w256`
(`examples/wots_w256.rs`). The prototype mirrors the chain functions in
`src/hashkes.rs` (same domain tags, tweakable hash, secret-key derivation)
with `w` as a parameter. Production `W` in `src/hashkes.rs` is unchanged —
this packet measures the tradeoff, it does not adopt it.

Machine: AMD EPYC 9D25 (shared VM, 4 vCPUs visible, timings noisy),
x86_64 Linux, rustc/cargo 1.99.0, release build. Method: one fixed key and
128 fixed message digests, cycled; 200 sign + 200 verify iterations per
parameter set per run; verification recovers the public key from the
signature and asserts equality on every iteration. Four runs.

## Parameter sets (n = 16 bytes for both)

| | w | LEN1 | LEN2 | LEN | Signature size |
|---|---|---|---|---|---|
| production | 16 | 32 (128 bits / 4) | 3 (max checksum 32×15 = 480 < 16³) | 35 | **560 B** |
| vote-only candidate | 256 | 16 (128 bits / 8) | 2 (max checksum 16×255 = 4,080 < 256²) | 18 | **288 B** |

Sizes are LEN × n, asserted in the bench (560 and 288 exactly). The bare
WOTS+ size is what `docs/vote-aggregation.md` quotes as the slot signature;
in the full KES encoding each part additionally carries a one-byte length
prefix, for both parameter sets alike.

## Measured chain-hash counts (deterministic, identical in all 4 runs)

| | sign hashes/op | verify hashes/op |
|---|---|---|
| w=16 | 260 | 264 |
| w=256 | 2,224 | 2,365 |
| ratio | 8.6× | **9.0×** |

## Measured mean times (µs/op, per run)

| run | w=16 sign | w=16 verify | w=256 sign | w=256 verify | verify time ratio |
|---|---|---|---|---|---|
| 1 | 92.0 | 84.8 | 752.7 | 753.1 | 8.9× |
| 2 | 93.5 | 107.3 | 737.2 | 769.5 | 7.2× |
| 3 | 96.7 | 85.4 | 724.5 | 781.1 | 9.1× |
| 4 | 109.8 | 93.7 | 744.4 | 779.5 | 8.3× |

## Verdict

- **288 B is the real encoded size** at w=256 (18 chains × 16 B), down from
  560 B at w=16 — a 272 B saving per vote slot signature. Measured.
- **The "roughly 9× verification hashing" estimate holds**: the verify
  chain-hash count ratio is 9.0× exactly as counted, and measured verify
  time ratios across four runs were 7.2×–9.1× (shared-VM noise; the hash
  count is the stable figure). Measured.
- Sign cost rises by the same factor (8.6× hashes), which the original
  estimate did not mention: at these parameters a w=256 vote costs roughly
  0.75 ms to sign and to verify on this machine, against ~0.09 ms at w=16.
  Whether that is worth 272 B per vote is a protocol decision, not made here.

Label: Measured (sizes, hash counts, times on the machine named above).
Nothing here changes a production parameter.
