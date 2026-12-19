# Tesseract C ABI, with Haskell bindings

A C interface to Tesseract's post-quantum primitives, so that a node written in another language can call them. cardano-node's crypto layer (`cardano-crypto-class`) reaches libsodium through the same kind of interface. `haskell/Tesseract/FFI.hs` binds it from Haskell, and the tests run it from C, Haskell and Rust.

**Status: research prototype, not audited, not for production.** The ABI exposes the Rust code in `src/`. It does not make that code production-ready, and no Cardano or Midnight node uses it.

## What it covers

| Area | Functions | Underlying Rust |
|---|---|---|
| Hash KES | `tess_hkes_generate`, `_restore`, `_free`, `_public_key`, `_period`, `_evolve_to`, `_checkpoint`, `_sign`, `_verify`, `_sig_len` | `src/hashkes.rs` |
| External monotonic anchor (SPEC §12, issue #219) | `tess_hkes_sign_anchored`, `tess_hkes_restore_anchored` | `src/anchor.rs` |
| Anchored hash KES (SPEC §7b) | `tess_hkes_anchor`, `_anchor_at`, `_slot_part`, `_verify_anchor`, `_verify_slot`, `_anchor_len`, `_slot_sig_len` | `src/hashkes.rs` |
| iVRF | `tess_ivrf_generate`, `_free`, `_commitment`, `_eval`, `_verify`, `_proof_len` | `src/ivrf.rs` |
| Leader check | `tess_leader_check` | `src/leader.rs` |
| Cold key and operational certificates | `tess_cold_generate`, `_free`, `_vk`, `tess_pool_id`, `tess_opcert_issue`, `_verify`, `_fields`, `_len` | `src/block.rs` (SLH-DSA-SHA2-128s) |
| Misc | `tess_abi_version`, `tess_strerror` | |

That is 36 functions in all. `include/tesseract.h` declares them, and a test checks that the header and the library export the same set and the same constants.

Every byte string crossing the boundary is a wire format from `src/wire.rs`, decoded there by a strict decoder, so a node and Tesseract agree on every encoding. The safety contract is at the top of `src/lib.rs`, in brief:
- Fixed-size buffers are exactly their stated size.
- Outputs are written only on `TESS_OK`.
- Each handle is freed once, and not while another thread is inside a call on it. Short of that a handle may be shared between threads: it carries its own lock and calls on it serialize (issue #236). The anchor reserve callback must not call back into the same handle.
- A Rust panic never crosses the boundary; it comes back as `TESS_ERR_PANIC`.

## Build and test

```sh
cargo build --release --manifest-path ffi/Cargo.toml   # libtesseract_ffi.a and .so in ffi/target/release
cargo test --release --manifest-path ffi/Cargo.toml    # the ABI against the crate, header drift, mainnet sizes
ffi/run-tests.sh                                       # the C test, and the Haskell test if ghc is installed
```

What the tests check:

- **C** (`tests/c/abi_test.c`, 168 checks), linked against the static library with `-Wall -Wextra -Werror`:
  - signing, verifying and evolving;
  - refusal of a one-time-key reuse, both directly and after a restore from a checkpoint;
  - a short buffer does not use up a slot;
  - every single-bit flip of a signature, anchor, slot half and iVRF proof is refused;
  - an anchor published ahead of time is the anchor the key later produces;
  - operational certificates with and without a classical key;
  - a monotonic anchor written in C, and the image-rollback scenario described below.
- **Haskell** (`haskell/Main.hs`, 61 checks, GHC 9.4.7): the same library through `Tesseract.FFI`, with keys freed by GC finalizers, and an anchor written in Haskell as a callback. A callback that throws counts as a refusal. Over the same 4,000 iVRF outputs it gets the same leader count as the C test (221 at f = 1/20), so both languages see identical outputs. Built `-threaded` and run at `-N1`: eight Haskell threads asking for one slot get one signature, and the key accessors run concurrent with a waiting anchor callback without deadlocking the runtime (issue #264 — every lock-taking import is `safe`). A key remembers the parameters it was made with, and the redundant parameters the wrapper re-accepts to size a buffer must match them exactly: drift is `ErrParam` before any C call, so it spends no one-time slot and no anchor reservation (issue #383).
- **Rust** (`tests/abi.rs`, `tests/concurrency.rs`): the ABI against the crate itself, and one handle from several threads — eight threads asking for the same hash-KES slot get exactly one signature between them (the rest `TESS_ERR_REUSE`), and a correct anchor is asked to reserve that slot only once.
  - Same seeds give the same public keys, signatures, checkpoints, anchors, slot halves, iVRF outputs and proofs, and leader results.
  - At Cardano's mainnet KES parameters (64 periods of 129,600 slots), a full signature is 1,516 B and a slot half is 834 B, and both verify through the ABI.
  - The ABI's anchor callback, bridged to the crate's reference `InMemoryMonotonicAnchor`, closes the image rollback (next section).

## The image rollback, and the external anchor

The local checkpoint protects against restarts, not against restoring an older image of the node (SPEC §12). The external monotonic anchor of `src/anchor.rs` (issue #219) closes that gap, and the ABI exposes it in two calls:

- `tess_hkes_sign_anchored` takes a callback: the host's anchor, for example a TPM or HSM counter, a separate signer, or an append-only witness. After the local checks and before the signature is created, it calls `reserve(ctx, pk, period, offset)`. Unless the callback returns 0, nothing is signed (`TESS_ERR_ANCHOR`). A position the key already knows is spent is refused before the anchor is asked.
- `tess_hkes_restore_anchored` applies the startup rules of `anchor::resume_state`, which `src/forge.rs` also uses:
  - With no mark, only a fresh key starts.
  - A local checkpoint ahead of the mark, or a mark outside the key, is refused.
  - When the mark is ahead (an image rollback), the key resumes at the mark.

The tests, in Rust, C and Haskell, run this scenario:
1. Sign slots 3 and 5, then restore the image taken after slot 3.
2. A plain restore would re-open slot 4. Anchored signing refuses it.
3. An anchored restore resumes at slot 5, so 4 and 5 are refused and 6 signs.
4. Two clones of one image race for a slot, and exactly one signs.
5. An unavailable anchor signs nothing, and the slot stays usable once the anchor is back.

The limit, as `src/anchor.rs` states it: the contract is only as good as the deployment's anchor. The reference adapters in these tests live in the signer's own memory, so they prove the protocol, not protection against a real rollback.

## Measured

At Cardano's mainnet KES parameters, on a shared 4-vCPU cloud VM:

- The first signature in a period took **16.8 s** through the ABI, because it builds the period's 129,600-leaf bottom tree.
- `tess_hkes_anchor` does the same build. A forging node calls it when a period starts, from a background thread (the Haskell import is `safe`, so the RTS keeps running). Calls on one handle serialize, so a signature asked for during that build waits for it rather than racing it — call it early. After that, signing is the ~0.06 ms in the root README, and the anchor call took under a second in the test because it reuses the tree.

At Cardano's mainnet KES parameters, on alien real hardware (WSL2, i9-11900KF @ 3.50GHz, 8 cores / 16 threads; 2026-12-10, `bench/results/ffi-alien.md`):

- The four recorded printed timings of the first signature in a period were **15.8–16.0 s** (15.8, 16.0, 15.8, 15.8 s; key generation excluded, the same 129,600-leaf bottom-tree build). A later confirmation suite passed in 15.05 s without its printed first-signature time being recorded, so it is not in that range — see the results file.
- The suite passed there too: 9/9 Rust ABI tests and 168/168 C checks, 0 failures. The Haskell leg was not run on that machine because GHC is not installed there.

At Cardano's mainnet KES parameters, on alien real hardware (WSL2, i9-11900KF; 2026-12-19, `bench/results/ffi-anchor-overhead.md`):

- 64 matched pairs of plain vs anchored signing through the ABI (one key, one period, adjacent increasing offsets, the crate's in-memory reference anchor as the reserve callback): plain min/median/mean/max **35.8/49.9/51.9/100.3 us**, anchored **36.0/50.2/53.0/104.8 us**, median delta **+0.3 us** — inside the per-call jitter, so this run measures no overhead of the in-memory callback beyond jitter. A production TPM/HSM/witness anchor's cost is not measured (Gap), and the in-memory callback proves no durability or separation.
- `tess_hkes_anchor` with the bottom tree already built printed **0.000 s** (< 0.5 ms) — the leg the 2026-12-10 record asserted to take under 1.0 s without printing it.
- The period's first signature (warm-up, 129,600-leaf build) printed **14.89 s** in this run; the 2026-12-10 record's range is 15.8–16.0 s (different runs, both Measured).

At Cardano's mainnet KES parameters, on alien real hardware (WSL2, i9-11900KF; 2026-12-19, `bench/results/ffi-steady-state.md`):

- After the period's first signature (13.43 s build in that run), each subsequent plain `tess_hkes_sign` call is **36.3/50.8/53.3/98.8 us min/median/mean/max** over 128 calls (offsets 1..128) — ~50 us median on this machine: the steady-state figure PR #229's review left unmeasured. The bottom tree is cached per period in the key handle (`src/hashkes.rs` `ensure_bottom`); each steady call is a derivation + one WOTS+ signature + a merkle path — no rebuild.
- Crossing a period: `tess_hkes_evolve_to` took **284.0 us** and drops the cached tree; the next period's first signature rebuilds it (**12.86 s**), and steady state is re-established (8 calls: 41.1/41.7/44.4/51.7 us). A deployment also pays checkpoint persistence and any production anchor's work — not measured here (Gap).

## What a Cardano integration would still need

These bindings are the crypto half of an integration. The rest does not fit `cardano-crypto-class` as it stands:

1. **KES signs per slot, not per period.** `KESAlgorithm.signKES` takes a KES period. Tesseract's hash KES has a one-time key for every slot in the period, so the signer also needs the slot's offset in the period. An instance would take it from the signing context or from the header's slot.
2. **Signing state must be persisted, write-ahead, and anchored.** Sum KES can sign twice in one period. Hash KES must never reuse a slot's key.
   - The sign calls return the new checkpoint. A node must store it durably *before* it releases the signature, and restore from it on start-up (`src/checkpoint.rs` has an atomic file store).
   - Against image rollback, a node also needs a real monotonic anchor outside its image (previous section), and must sign through `tess_hkes_sign_anchored`.
3. **Secret memory.** `cardano-crypto-class` keeps seeds in mlocked memory. The C functions take raw pointers, so an mlocked buffer can be passed directly. The Haskell module here takes `ByteString` seeds for simplicity, and those are not mlocked or zeroized. Rust zeroizes the key state it owns when a handle is freed.
4. **Fixed sizes per parameter set.** `cardano-crypto-class` fixes signature and key sizes at the type level. Tesseract's sizes are fixed for a given (periods, slots per period), so each parameter set would be its own instance.
5. **The iVRF is not a drop-in VRF.** Praos's VRF uses one long-lived key. The iVRF uses a new key each epoch, and its commitment must be on chain before the epoch's nonce is fixed (SPEC §7, rules 7.0 and 7.1). That is a ledger rule as well as a crypto change, so `VRFAlgorithm` alone cannot carry it.
6. **Operational certificates** here use Tesseract's encoding and an SLH-DSA cold key, not Cardano's CBOR opcert with an Ed25519 cold key.

## Layout

| Path | What it is |
|---|---|
| `src/lib.rs` | The ABI: 36 `extern "C"` functions over the Tesseract crate |
| `include/tesseract.h` | C declarations and constants |
| `haskell/Tesseract/FFI.hs` | Haskell bindings: `ForeignPtr` handles with finalizers, `Either TessError` results |
| `haskell/Main.hs` | Haskell test |
| `tests/c/abi_test.c` | C test |
| `tests/abi.rs` | Rust tests: equivalence with the crate, header drift, mainnet sizes, the anchor bridge |
| `run-tests.sh` | Builds the library, and runs the C and Haskell tests |
