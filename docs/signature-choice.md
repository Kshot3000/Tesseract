# Choosing Tesseract's post-quantum signatures and VRF

Status: recommendation, December 2026. Code and raw results are in [`bench/`](../bench).

## Recommendation in one paragraph

Use **ML-DSA-44 (FIPS 204)** as the default for block-signing KES leaves and votes, and keep **FN-DSA-512 (Falcon)** behind a feature flag as the size-optimised option once FIPS 206 is final and a constant-time signer is vetted for phones. Use the **hash-based indexed VRF** (Merkle commitment to per-slot secrets) for leader election; it is the smallest and fastest primitive measured and rests only on SHA3. Reserve **SLH-DSA-128s** for cold keys that sign rarely and are registered on chain (as in PR #4), never for anything inside a header or vote. None of these signatures can produce a Cardano-scale vote certificate small enough without **aggregation**, so certificate compression is the main open research item, not the choice of signature.

## Why, in numbers

### Measured on this machine

4 vCPU Intel Xeon (Sapphire Rapids, 2.1 GHz, shared cloud VM), liboqs 0.13 via the `oqs` crate with runtime AVX2 dispatch, `ed25519-dalek` 2 as the classical baseline. Medians; the VM is noisy, so treat differences under ~20% as noise. Reproduce with `cd bench && cargo run --release`.

| Scheme | NIST level | PK (B) | Sig/proof (B) | Keygen (µs) | Sign (µs) | Verify (µs) | Verify/s, 4 cores |
|---|---|---|---|---|---|---|---|
| Ed25519 (today's Cardano, not PQ) | – | 32 | 64 | 16.5 | 30.0 | 48.1 | 82,446 |
| ML-DSA-44 | 2 | 1,312 | 2,420 | 40.5 | 88.2 | 39.5 | 96,168 |
| ML-DSA-65 | 3 | 1,952 | 3,309 | 70.5 | 142.7 | 63.9 | 56,792 |
| ML-DSA-87 | 5 | 2,592 | 4,627 | 77.4 | 134.2 | 74.9 | 38,851 |
| FN-DSA-512 (Falcon) | 1 | 897 | 666 typ. (752 max) | 7,130 | 246.3 | 41.1 | 73,909 |
| FN-DSA-1024 (Falcon) | 5 | 1,793 | 1,280 typ. (1,462 max) | 19,858 | 493.7 | 79.3 | 37,486 |
| SLH-DSA-SHA2-128f | 1 | 32 | 17,088 | 386 | 9,312 | 967.0 | 4,219 |
| SLH-DSA-SHA2-128s | 1 | 32 | 7,856 | 28,199 | 213,174 | 464.3 | 10,721 |
| SLH-DSA-SHAKE-128f | 1 | 32 | 17,088 | 767 | 16,035 | 1,141.8 | 3,026 |
| Hash-VRF (Merkle, SHA3-256, 2^19 slots) | 1* | 32 (root) | 640 | 810,283 per epoch | 1.2 | 9.0 | 281,936 |

\* Collision resistance of a 256-bit hash gives ~128-bit classical and roughly NIST level 1–2 quantum security.

Takeaways: ML-DSA and Falcon verify as fast as Ed25519 does today, so **verification time is not the problem; bytes are**. SLH-DSA verifies 10–25× slower and is 3–25× larger than the lattice schemes. Falcon key generation is slow (7–20 ms) but happens off the critical path.

### Published numbers on other hardware

| Platform | ML-DSA-44 sign / verify | Falcon-512 sign / verify | SLH-DSA-128s sign / verify | Source |
|---|---|---|---|---|
| Apple M4 (stand-in for a current flagship phone core) | 0.16 / 0.04 ms | 0.11 / 0.02 ms | 311 / 0.32 ms | [arXiv 2505.02239, Table XI](https://arxiv.org/pdf/2505.02239) |
| Raspberry Pi 4, Cortex-A72 (stand-in for a low-end phone) | ~19× slower than M4 for ML-DSA and Falcon; ~113× slower signing for SLH-DSA | | | same, Table XIII |
| NVIDIA A100, Falcon-512 batch | – | 58,595 sign/s, 2,721,562 verify/s (20× / 30× an AVX2 CPU) | – | [ePrint 2023/399](https://eprint.iacr.org/2023/399) |
| GPU Dilithium, all levels | 10,000 signs < 32 ms, 10,000 verifies < 15 ms | – | – | [arXiv 2211.12265](https://arxiv.org/abs/2211.12265) |
| A100 vs CPU reference, Dilithium / SPHINCS+ | ~2,700× / ~2,600× (sign / verify, vs an unoptimised baseline) | – | ~4,100× / ~5,900× | [ePrint 2025/1596](https://eprint.iacr.org/2025/1596) |

So a low-end phone core verifies a Falcon-512 or ML-DSA-44 signature in well under a millisecond, and a phone can comfortably validate headers. A GPU raises **throughput** by one to two orders of magnitude, which matters for relays verifying whole certificates or mempools in bulk. It does not raise **security**: a signature is exactly as hard to forge whether it was checked on a phone or an A100. Security comes from the scheme and its parameters.

### Effect on headers, certificates and the key registry

From `bench/model/cert_size.py` (assumptions at the top of the script: 2,880 registered pools as of Nov 2026, 75% quorum, 2-byte voter index, depth-6 sum-composition KES, no aggregation). Full output in [`bench/results/cert-model.md`](../bench/results/cert-model.md).

**Header crypto** (KES signature with its Merkle path plus the VRF proof; the opcert lives on chain, per PR #4):

| Scheme for KES leaves | KES sig (B) | + VRF (B) | Total (B) |
|---|---|---|---|
| Ed25519 + ECVRF (today) | 448 | 80 | 528 |
| ML-DSA-44 | 3,924 | 640 | 4,564 |
| FN-DSA-512 | 1,755 | 640 | 2,395 |
| SLH-DSA-128s | 8,080 | 640 | 8,720 |

ML-DSA-44 fits the 5 KB header budget the prototype targets with little headroom. Falcon halves it. SLH-DSA does not fit at all.

**Vote certificate without aggregation** (committee N, quorum of signatures, verify time on 4 x86 cores):

| Scheme | N = 500 | N = 1,000 | N = 2,880 (every pool) |
|---|---|---|---|
| Ed25519 (today, not PQ) | 24 KiB, 5 ms | 48 KiB, 9 ms | 140 KiB, 26 ms |
| ML-DSA-44 | 887 KiB, 4 ms | 1.7 MiB, 8 ms | 5.0 MiB, 22 ms |
| FN-DSA-512 | 245 KiB, 5 ms | 489 KiB, 10 ms | 1.4 MiB, 29 ms |
| SLH-DSA-128s | 2.8 MiB, 35 ms | 5.6 MiB, 70 ms | 16 MiB, 201 ms |

For comparison, today's BLS designs for Peras and Leios ([CIP-140](https://cips.cardano.org/cip/CIP-0140), [CIP-164](https://cips.cardano.org/cip/CIP-164)) aggregate to a bitmap plus a ~96-byte signature. No post-quantum scheme gets close without aggregation. Published PQ aggregation results at verified 128-bit parameters are hundreds of kilobytes for a 1,024-seat committee (Lemur ~190 KB, Chipmunk re-parameterised ~237 KB). An earlier survey figure of ~20 KB for Chipmunk did not hold up against the primary sources; see `docs/vote-aggregation.md`, "Lattice spike". Verification time stays small even at the largest committee, so again the constraint is bandwidth, not CPU.

**Key registry**: ML-DSA-44 public keys for 2,880 pools take 3.6 MiB of ledger state, Falcon 2.5 MiB, SLH-DSA 90 KiB. Manageable for all.

## Scheme by scheme

**ML-DSA-44 (default).** Final standard since 2024 (FIPS 204), integer-only arithmetic that is straightforward to make constant time on any ARM or x86 core, fastest signing of the lattice options, and the widest choice of audited and formally verified implementations. Its cost is size: about 3.6× Falcon's signature plus public key. This is the safe default while the protocol is still moving.

**FN-DSA-512 / Falcon (size-optimised option).** Smallest lattice signature plus public key (~1.6 KB), so it halves header crypto and shrinks unaggregated certificates 3.6×. Two reasons not to make it the default yet: FIPS 206 is still a draft with final publication expected late 2026 or early 2027 ([status summary](https://www.encryptionconsulting.com/education-center/fn-dsa-fips-206/)), and signing samples a discrete Gaussian with floating-point arithmetic, which is a known timing side-channel risk on phone hardware without a vetted constant-time implementation. Verification is integer-only and safe everywhere, so validators can accept Falcon long before every signer is comfortable producing it.

**SLH-DSA (cold keys only).** The most conservative assumptions of the three (hash functions only), tiny public keys, but 7.8–17 KB signatures and, for the small variant, ~0.2 s signing on a server and ~25 s on a low-end ARM core. Good for a pool's cold key, which signs an on-chain certificate a few times a year. Unsuitable for headers and votes.

**Hash-based indexed VRF (leader election).** This is the Merkle-commitment construction the prototype already uses (indexed VRF, Esgin et al., [ePrint 2022/993](https://eprint.iacr.org/2022/993)): a pool commits to a root over per-slot secrets before the epoch nonce exists, and proves a slot win by revealing the secret and its path. 640-byte proofs and 9 µs verification beat every alternative, and the only assumption is a hash function. Costs: a root registration per epoch per pool, and ~0.8 s of hashing per epoch to build the tree on this Xeon (roughly 15–20 s on a Cortex-A72 class core, still trivial once per 5 days). Lattice VRFs (LB-VRF, LaV) have proofs in the kilobytes and add assumptions, so they are not worth it here. `bench/src/hashvrf.rs` is a standalone 100-line version for benchmarking; it is not a substitute for the prototype's implementation.

## On "AI attack resistance"

AI does not change the hardness of lattice or hash problems, and nothing in the literature suggests it will. Where AI realistically helps an attacker is finding implementation bugs and side channels faster. The defence is the same one this recommendation already leans on: standardised schemes, constant-time and preferably formally verified implementations, a conservative default (ML-DSA over Falcon for signing on untrusted devices), and hash-only primitives where they are cheap enough (VRF, cold keys).

## Open items

1. **Vote aggregation.** The deciding problem for Peras/Leios-style voting. Candidates: hash-based multi-signatures aggregated with a STARK, LaBRADOR-aggregated Falcon, Chipmunk. Needs its own benchmark.
2. **Phone measurements.** The ARM numbers above are from published papers. Running `bench/` on an actual Android device (`cargo ndk`) would replace the stand-ins.
3. **GPU batch verification.** Worth prototyping only for relays that verify many certificates; not needed for correctness or security.
4. **Falcon signer.** Re-evaluate once FIPS 206 is final and a constant-time (fixed-point or emulated-float) signer is available for ARM.

## Reproducing

```sh
cd bench
cargo run --release -- --json results/my-machine.json > results/my-machine.md
python3 model/cert_size.py results/my-machine.json
```

`--quick` runs in about 10 seconds with fewer iterations. The build compiles liboqs from source (`vendored`), so it needs CMake and a C compiler but no system liboqs.
