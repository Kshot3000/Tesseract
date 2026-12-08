# Signature benchmark

Benchmarks the post-quantum signature candidates (ML-DSA, FN-DSA/Falcon, SLH-DSA), an Ed25519 baseline and a hash-based Merkle VRF, then models header and vote-certificate sizes at Cardano scale. The write-up and recommendation are in [`docs/signature-choice.md`](../docs/signature-choice.md).

```sh
cargo run --release -- --json results/my-machine.json > results/my-machine.md   # ~1 min
cargo run --release -- --quick                                                   # ~10 s
python3 model/cert_size.py results/my-machine.json
cargo test --release
```

- `src/main.rs`: size, keygen/sign/verify medians on one core, and parallel verify throughput on all cores
- `src/hashvrf.rs`: minimal indexed (Merkle-committed) VRF used only for comparison
- `model/cert_size.py`: header, certificate and key-registry model; assumptions at the top
- `results/`: results from the 4-vCPU Xeon cloud VM used for the write-up
