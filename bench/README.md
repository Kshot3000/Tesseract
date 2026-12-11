# Signature benchmark

Benchmarks the post-quantum signature candidates (ML-DSA, FN-DSA/Falcon, SLH-DSA), an Ed25519 baseline and a hash-based Merkle VRF, then models header and vote-certificate sizes at Cardano scale. The write-up and recommendation are in [`docs/signature-choice.md`](../docs/signature-choice.md).

Native prerequisites: CMake, a C compiler, and libclang/clang — `oqs-sys` builds vendored liboqs from source and bindgen needs libclang (Debian/Ubuntu: `apt-get install libclang-dev clang cmake build-essential`). CI's `sigbench` job installs these and runs fmt/clippy/tests on every PR (issue #259); it runs no benchmark, so no number here comes from a CI runner. That job is pinned to ubuntu-24.04: under ubuntu-26.04's libclang 21, the bindgen 0.71.1 required by `oqs-sys` 0.11.0 generates a 1-byte `OQS_SIG` against the header's 88 and the bindings do not compile, so a newer libclang may need an `oqs` upgrade first.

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
