# Parallel header pre-verification for sync (SPEC §7c)

Measured 2026-12-09 in a Linux cloud container with 4 vCPUs (shared VM, so
the timings are noisy; each row is the best of 5 runs), release build:

    cargo run --release --example sync -- reps=5
    cargo run --release --example sync -- kes=hash reps=5

Setup (not timed): two pools forge an honest chain of 2,000 blocks at Cardano
mainnet parameters (432,000-slot epochs, 129,600-slot KES periods), inside
the first KES period of epoch 0. The run is then applied to the genesis state
in two ways. The first is in order, one block at a time (`apply_block`).
The second runs the leader-proof and signature checks ahead on n threads
(`preverify_blocks`), then applies in order, reusing them (`apply_blocks`).
Both end at the same tip; the example asserts it.

## Anchored hash KES (scheme 0x07, 1,598 B headers)

| path | total | headers/s | µs/header | speed-up |
| --- | --- | --- | --- | --- |
| in order, one core | 129.2 ms | 15,483 | 64.6 | 1.00 |
| pre-checked, 1 thread | 135.2 ms | 14,791 | 67.6 | 0.96 |
| pre-checked, 2 threads | 90.7 ms | 22,049 | 45.4 | 1.42 |
| pre-checked, 4 threads | 57.3 ms | 34,916 | 28.6 | 2.26 |

Breakdown on 4 threads: the pre-check takes 44.1 ms and the in-order pass
8.1 ms. Every header's check was reused (2,000 of 2,000).

## Full hash KES (scheme 0x03, 2,280 B headers)

| path | total | headers/s | µs/header | speed-up |
| --- | --- | --- | --- | --- |
| in order, one core | 242.4 ms | 8,253 | 121.2 | 1.00 |
| pre-checked, 1 thread | 249.0 ms | 8,031 | 124.5 | 0.97 |
| pre-checked, 2 threads | 156.6 ms | 12,767 | 78.3 | 1.55 |
| pre-checked, 4 threads | 91.2 ms | 21,923 | 45.6 | 2.66 |

Breakdown on 4 threads: the pre-check takes 79.8 ms and the in-order pass
10.3 ms. Every header's check was reused (2,000 of 2,000).

## Reading the numbers

- The in-order single-core rates match the earlier per-header figures
  (`bench/results/wots-verify.md`: 56 to 60 µs with the anchor cached, 0.11 to
  0.13 ms for a full hash-KES verify) plus a few µs of non-cryptographic
  validation per header.
- On one thread the cache costs 3 µs per header: the digest of each check's
  inputs, computed once ahead and once in order.
- The speed-up stays below the thread count for two reasons. First, the
  in-order pass (about 4 to 5 µs per header: chain linkage, the leader
  threshold, the nonce fold, state updates) is serial. Second, on this VM
  a spawned thread ran about 30% slower than the calling thread on the
  same work (165 ms against 128 ms for the pre-check alone), as measured
  while building this; the calling thread therefore takes a share itself. On idle dedicated cores the speed-up
  should be closer to n. The serial pass caps it at roughly 16 to 24 times
  the single-core rate, about 190,000 to 250,000 headers per second.
- At Cardano's rate of about one block every 20 s, a year of chain is about
  1.6 million headers. Checked in order on one core, that is 100 s (anchored)
  or 190 s (full hash KES); on 4 of these cores, 45 s or 72 s
  **[Estimate, from the rows above]**. Block bodies, transaction validation
  and disk are not included. They dominate real sync and are outside this
  repository.
- Only headers are measured. Ed25519 checks (hybrid schemes) are pre-run
  the same way but are not in these two runs.
