### Per-block header overhead (one signature + KES path + VRF proof)

| Scheme | Sig (B) | KES sig (B) | + VRF proof (B) | Header crypto total (B) | Share of 88 KB block |
|---|---|---|---|---|---|
| Ed25519 (classical baseline) | 64 | 448 | 80 | 528 | 0.6% |
| ML-DSA-44 | 2420 | 3924 | 640 | 4564 | 5.1% |
| ML-DSA-65 | 3309 | 5453 | 640 | 6093 | 6.8% |
| ML-DSA-87 | 4627 | 7411 | 640 | 8051 | 8.9% |
| FN-DSA-512 (Falcon) | 666 | 1755 | 640 | 2395 | 2.7% |
| FN-DSA-1024 (Falcon) | 1280 | 3265 | 640 | 3905 | 4.3% |
| SLH-DSA-SHA2-128f | 17088 | 17312 | 640 | 17952 | 19.9% |
| SLH-DSA-SHA2-128s | 7856 | 8080 | 640 | 8720 | 9.7% |
| SLH-DSA-SHAKE-128f | 17088 | 17312 | 640 | 17952 | 19.9% |

### Vote certificate (no aggregation: quorum of individual signatures)

| Scheme | N=500: size | N=500: verify (4 cores) | N=1000: size | N=1000: verify (4 cores) | N=2880: size | N=2880: verify (4 cores) |
|---|---|---|---|---|---|---|
| Ed25519 (classical baseline) | 24 KiB | 5 ms | 48 KiB | 9 ms | 140 KiB | 26 ms |
| ML-DSA-44 | 887 KiB | 4 ms | 1774 KiB | 8 ms | 5109 KiB | 22 ms |
| ML-DSA-65 | 1213 KiB | 7 ms | 2425 KiB | 13 ms | 6984 KiB | 38 ms |
| ML-DSA-87 | 1695 KiB | 10 ms | 3391 KiB | 19 ms | 9765 KiB | 56 ms |
| FN-DSA-512 (Falcon) | 245 KiB | 5 ms | 489 KiB | 10 ms | 1409 KiB | 29 ms |
| FN-DSA-1024 (Falcon) | 470 KiB | 10 ms | 939 KiB | 20 ms | 2705 KiB | 58 ms |
| SLH-DSA-SHA2-128f | 6259 KiB | 89 ms | 12517 KiB | 178 ms | 36050 KiB | 512 ms |
| SLH-DSA-SHA2-128s | 2878 KiB | 35 ms | 5755 KiB | 70 ms | 16576 KiB | 201 ms |
| SLH-DSA-SHAKE-128f | 6259 KiB | 124 ms | 12517 KiB | 248 ms | 36050 KiB | 714 ms |

### On-chain key registry (one public key per registered pool)

| Scheme | Registry size |
|---|---|
| Ed25519 (classical baseline) | 90 KiB |
| ML-DSA-44 | 3690 KiB |
| ML-DSA-65 | 5490 KiB |
| ML-DSA-87 | 7290 KiB |
| FN-DSA-512 (Falcon) | 2523 KiB |
| FN-DSA-1024 (Falcon) | 5043 KiB |
| SLH-DSA-SHA2-128f | 90 KiB |
| SLH-DSA-SHA2-128s | 90 KiB |
| SLH-DSA-SHAKE-128f | 90 KiB |
