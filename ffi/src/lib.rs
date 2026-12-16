//! C ABI for Tesseract's post-quantum primitives.
//!
//! A Cardano or Midnight node written in another language links this
//! library and calls these functions. cardano-node, for example, reaches
//! libsodium through the same kind of C interface. The ABI covers what a
//! node's crypto layer needs from Tesseract:
//!
//! * hash KES (`tess_hkes_*`): key generation, evolution, signing with a
//!   write-ahead checkpoint, restore from that checkpoint, and verification,
//!   in full or anchored form (a period anchor plus per-slot halves);
//! * the external monotonic anchor (`tess_hkes_sign_anchored`,
//!   `tess_hkes_restore_anchored`): signing that reserves each position on
//!   a host-side anchor first, so an image rollback cannot re-open it;
//! * the iVRF (`tess_ivrf_*`): the epoch key, its commitment, evaluation and
//!   verification;
//! * the leader check (`tess_leader_check`): Tesseract's deterministic
//!   fixed-point threshold;
//! * the SLH-DSA cold key and operational certificates (`tess_cold_*`,
//!   `tess_opcert_*`).
//!
//! The C declarations are in `include/tesseract.h`, and the Haskell bindings
//! are in `haskell/`. The bytes on both sides of every call are the wire
//! formats of `src/wire.rs`, decoded by its strict decoders.
//!
//! # Safety contract (every function)
//!
//! * Pointers to fixed-size inputs (`seed`, `pk`, `nonce`, ...) must point to
//!   that many readable bytes. A `(ptr, len)` pair must describe `len`
//!   readable bytes; `ptr` may be null only when `len` is 0.
//! * Output pointers must point to that many writable bytes. They are written
//!   only when the call returns `TESS_OK`, except where a function says
//!   otherwise.
//! * A handle (`tess_hkes`, `tess_ivrf`, `tess_cold`) must come from its
//!   `_generate` or `_restore` function. It must be freed exactly once with
//!   its `_free` function, not used after that, and not freed while another
//!   thread is inside a call on it. Short of that, a handle may be shared
//!   between threads: each handle carries its own lock and calls on it
//!   serialize (issue #236 — the Haskell bindings expose handles as
//!   ordinary safe values, so the lock cannot be left to the caller). A
//!   call therefore waits for any call already running on the same handle,
//!   including a period's slow bottom-tree build, and the anchor reserve
//!   callback must not call back into the handle it is reserving for: it
//!   would wait on its own lock.
//! * A null pointer where one is required returns `TESS_ERR_NULL`. A Rust
//!   panic never crosses the boundary: it is caught and returned as
//!   `TESS_ERR_PANIC`.
//!
//! NOT FOR PRODUCTION. Tesseract is a research prototype and has not been
//! audited.

#![allow(clippy::missing_safety_doc)] // the crate-level contract above covers every function

use std::ffi::{c_char, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::slice;
use std::sync::{Mutex, MutexGuard};

use num_bigint::BigInt;
use tesseract::anchor::{self, HighWater};
use tesseract::block::{self, ColdKey, COLD_SIG_LEN, COLD_VK_LEN};
use tesseract::hash::Hash;
use tesseract::hashkes::{self, HashKesSecret, HashKesState};
use tesseract::ivrf::{self, IvrfKey};
use tesseract::leader;
use tesseract::merkle::depth;
use tesseract::scheme;
use tesseract::wire::{self, WireError};
use tesseract::wots::{LEN, N};

// ------------------------------------------------------------ results

/// Success. For a verification, the signature or proof is valid.
pub const TESS_OK: i32 = 0;
/// A verification ran and failed: wrong key, wrong message, or a forgery.
pub const TESS_INVALID: i32 = 1;
/// A required pointer was null.
pub const TESS_ERR_NULL: i32 = -1;
/// A parameter is out of range, for example a period the key does not have.
pub const TESS_ERR_PARAM: i32 = -2;
/// Hash KES refused to sign: this slot, or a later one in the same period,
/// was already signed. Signing it would reuse a one-time key.
pub const TESS_ERR_REUSE: i32 = -3;
/// The output buffer is too small. Nothing was signed or written.
pub const TESS_ERR_BUFFER: i32 = -4;
/// Input bytes are not a well-formed encoding for these parameters.
pub const TESS_ERR_DECODE: i32 = -5;
/// The external monotonic anchor refused, or the local state and the
/// anchor disagree in a way that is not safe to resume from. Nothing was
/// signed (SPEC §12, `src/anchor.rs`).
pub const TESS_ERR_ANCHOR: i32 = -6;
/// A panic inside the library was caught at the boundary.
pub const TESS_ERR_PANIC: i32 = -99;

/// Version of this ABI. It changes whenever a signature or a wire format here
/// changes.
pub const TESS_ABI_VERSION: u32 = 1;

pub const TESS_HASH_LEN: usize = 32;
pub const TESS_HKES_STATE_LEN: usize = HashKesState::ENCODED_LEN;
pub const TESS_COLD_VK_LEN: usize = COLD_VK_LEN;
pub const TESS_COLD_SIG_LEN: usize = COLD_SIG_LEN;

/// Largest hash-KES parameters the ABI accepts. A period's bottom tree holds
/// one WOTS+ key per slot, and the wire format carries a slot offset in 32
/// bits. 2^20 slots a period is about eight times Cardano mainnet's 129,600.
pub const TESS_HKES_MAX_SLOTS_PER_PERIOD: u64 = 1 << 20;
pub const TESS_HKES_MAX_PERIODS: u32 = 1 << 16;
/// Largest iVRF epoch the ABI accepts: 2^21 slots, about five times Cardano
/// mainnet's 432,000. The key keeps the epoch's whole Merkle tree in memory.
pub const TESS_IVRF_MAX_SLOTS: u64 = 1 << 21;

fn guard(f: impl FnOnce() -> i32) -> i32 {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(TESS_ERR_PANIC)
}

/// Take a handle's lock. A poisoned lock means an earlier call on this
/// handle panicked part-way through, so its state is not trusted again:
/// the panic here is caught by `guard` and returned as `TESS_ERR_PANIC`.
fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().expect("handle lock poisoned by an earlier panic")
}

unsafe fn input<'a>(p: *const u8, len: usize) -> Option<&'a [u8]> {
    if len == 0 {
        return Some(&[]);
    }
    if p.is_null() {
        return None;
    }
    Some(slice::from_raw_parts(p, len))
}

unsafe fn hash_in(p: *const u8) -> Option<Hash> {
    if p.is_null() {
        return None;
    }
    Some(*(p as *const Hash))
}

unsafe fn write(p: *mut u8, data: &[u8]) {
    std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
}

fn decode_err(_: WireError) -> i32 {
    TESS_ERR_DECODE
}

macro_rules! need {
    ($($p:expr),+) => {
        if $($p.is_null())||+ {
            return TESS_ERR_NULL;
        }
    };
}

/// The ABI version this library implements.
#[no_mangle]
pub extern "C" fn tess_abi_version() -> u32 {
    TESS_ABI_VERSION
}

/// A short, static description of a result code.
#[no_mangle]
pub extern "C" fn tess_strerror(code: i32) -> *const c_char {
    let s: &'static [u8] = match code {
        TESS_OK => b"ok\0",
        TESS_INVALID => b"verification failed\0",
        TESS_ERR_NULL => b"null pointer\0",
        TESS_ERR_PARAM => b"parameter out of range\0",
        TESS_ERR_REUSE => b"slot already signed: one-time key reuse refused\0",
        TESS_ERR_BUFFER => b"output buffer too small\0",
        TESS_ERR_DECODE => b"malformed encoding\0",
        TESS_ERR_ANCHOR => b"monotonic anchor refused: nothing signed\0",
        TESS_ERR_PANIC => b"internal error\0",
        _ => b"unknown result code\0",
    };
    s.as_ptr() as *const c_char
}

// ------------------------------------------------------------ hash KES

/// A hash-KES secret key and its parameters.
pub struct TessHkes {
    inner: Mutex<HkesInner>,
}

struct HkesInner {
    key: HashKesSecret,
    max_periods: u32,
    slots_per_period: u64,
}

impl TessHkes {
    fn new(key: HashKesSecret, max_periods: u32, slots_per_period: u64) -> Self {
        TessHkes {
            inner: Mutex::new(HkesInner {
                key,
                max_periods,
                slots_per_period,
            }),
        }
    }
}

fn hkes_params_ok(max_periods: u32, slots_per_period: u64) -> bool {
    (1..=TESS_HKES_MAX_PERIODS).contains(&max_periods)
        && (1..=TESS_HKES_MAX_SLOTS_PER_PERIOD).contains(&slots_per_period)
}

/// Length in bytes of every hash-KES signature under these parameters, or 0
/// if the parameters are out of range.
#[no_mangle]
pub extern "C" fn tess_hkes_sig_len(max_periods: u32, slots_per_period: u64) -> usize {
    if !hkes_params_ok(max_periods, slots_per_period) {
        return 0;
    }
    4 + 4
        + N
        + (1 + LEN * N)
        + (1 + depth(slots_per_period) * N)
        + (1 + LEN * N)
        + (1 + depth(u64::from(max_periods)) * N)
}

/// Generate a hash-KES key from a 32-byte secret seed. The key starts at
/// period 0. On success `*out` holds a new handle.
#[no_mangle]
pub unsafe extern "C" fn tess_hkes_generate(
    seed: *const u8,
    max_periods: u32,
    slots_per_period: u64,
    out: *mut *mut TessHkes,
) -> i32 {
    guard(|| {
        need!(seed, out);
        if !hkes_params_ok(max_periods, slots_per_period) {
            return TESS_ERR_PARAM;
        }
        let s = zeroize::Zeroizing::new(hash_in(seed).unwrap());
        let key = HashKesSecret::generate(&s, max_periods, slots_per_period);
        *out = Box::into_raw(Box::new(TessHkes::new(key, max_periods, slots_per_period)));
        TESS_OK
    })
}

/// Regenerate a key from its seed and fast-forward it to a checkpoint that
/// `tess_hkes_sign` or `tess_hkes_checkpoint` wrote. Slots at or below the
/// checkpoint's offset in its period stay refused. Returns `TESS_ERR_DECODE`
/// if `state` cannot belong to a key with these parameters.
#[no_mangle]
pub unsafe extern "C" fn tess_hkes_restore(
    seed: *const u8,
    max_periods: u32,
    slots_per_period: u64,
    state: *const u8,
    state_len: usize,
    out: *mut *mut TessHkes,
) -> i32 {
    guard(|| {
        need!(seed, out);
        if !hkes_params_ok(max_periods, slots_per_period) {
            return TESS_ERR_PARAM;
        }
        let Some(state) = input(state, state_len) else {
            return TESS_ERR_NULL;
        };
        let Some(st) = HashKesState::decode(state, max_periods, slots_per_period) else {
            return TESS_ERR_DECODE;
        };
        let s = zeroize::Zeroizing::new(hash_in(seed).unwrap());
        let Some(key) = HashKesSecret::restore(&s, max_periods, slots_per_period, &st) else {
            return TESS_ERR_DECODE;
        };
        *out = Box::into_raw(Box::new(TessHkes::new(key, max_periods, slots_per_period)));
        TESS_OK
    })
}

/// Free a hash-KES key. Its secret chain value is overwritten with zeros.
/// A null handle is ignored.
#[no_mangle]
pub unsafe extern "C" fn tess_hkes_free(key: *mut TessHkes) {
    if !key.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| drop(Box::from_raw(key))));
    }
}

/// Write the key's 32-byte public key.
#[no_mangle]
pub unsafe extern "C" fn tess_hkes_public_key(key: *const TessHkes, pk_out: *mut u8) -> i32 {
    guard(|| {
        need!(key, pk_out);
        write(pk_out, &locked(&(*key).inner).key.public_key());
        TESS_OK
    })
}

/// The key's current period, or `u32::MAX` for a null handle (or one an
/// earlier panic left untrusted).
#[no_mangle]
pub unsafe extern "C" fn tess_hkes_period(key: *const TessHkes) -> u32 {
    if key.is_null() {
        return u32::MAX;
    }
    catch_unwind(AssertUnwindSafe(|| locked(&(*key).inner).key.period())).unwrap_or(u32::MAX)
}

/// Move the key forward to `period`, erasing every earlier period's secret.
/// A key cannot move back: an earlier period, or one the key does not have,
/// returns `TESS_ERR_PARAM` and leaves the key as it was.
#[no_mangle]
pub unsafe extern "C" fn tess_hkes_evolve_to(key: *mut TessHkes, period: u32) -> i32 {
    guard(|| {
        need!(key);
        let mut k = locked(&(*key).inner);
        if period < k.key.period() || period >= k.max_periods {
            return TESS_ERR_PARAM;
        }
        if k.key.evolve_to(period) {
            TESS_OK
        } else {
            TESS_ERR_PARAM
        }
    })
}

/// Write the key's checkpoint: `TESS_HKES_STATE_LEN` bytes.
#[no_mangle]
pub unsafe extern "C" fn tess_hkes_checkpoint(key: *const TessHkes, state_out: *mut u8) -> i32 {
    guard(|| {
        need!(key, state_out);
        write(state_out, &locked(&(*key).inner).key.checkpoint().encode());
        TESS_OK
    })
}

/// Sign `msg` for slot `offset` of the key's current period.
///
/// `sig_cap` must be at least `tess_hkes_sig_len(...)`. Otherwise the call
/// returns `TESS_ERR_BUFFER` and does not use the slot. On success, the call
/// writes the signature (`*sig_len` bytes) and the key's new checkpoint
/// (`TESS_HKES_STATE_LEN` bytes, to `state_out`).
///
/// Write-ahead: persist `state_out` durably *before* you release the
/// signature. A crash between the two then loses at most a signature, never
/// the record that its one-time key was used. The checkpoint protects
/// against restarts, not against restoring an older disk image (SPEC §12):
/// for that, sign through `tess_hkes_sign_anchored`.
///
/// The first signature in a period builds that period's bottom tree, which
/// holds one WOTS+ key per slot. At Cardano's 129,600 slots a period, that
/// takes about 14 s on one core.
#[no_mangle]
pub unsafe extern "C" fn tess_hkes_sign(
    key: *mut TessHkes,
    offset: u64,
    msg: *const u8,
    msg_len: usize,
    sig_out: *mut u8,
    sig_cap: usize,
    sig_len: *mut usize,
    state_out: *mut u8,
) -> i32 {
    guard(|| {
        sign_with(
            key,
            |_, _, _| TESS_OK,
            offset,
            msg,
            msg_len,
            sig_out,
            sig_cap,
            sig_len,
            state_out,
        )
    })
}

/// Reserve signing position `(period, offset)` for the key whose public
/// key is `pk`, on an external monotonic anchor (`src/anchor.rs`).
/// Return 0 only once the reservation is durable and strictly above the
/// anchor's high-water mark for that key; any other value refuses. The
/// callback must not unwind or throw across this boundary, and must not
/// call back into the same handle: the signing call holds that handle's
/// lock while the callback runs, so it would wait on itself.
pub type TessAnchorReserve =
    Option<unsafe extern "C" fn(ctx: *mut c_void, pk: *const u8, period: u32, offset: u64) -> i32>;

/// `tess_hkes_sign`, with an external monotonic anchor: after the local
/// checks, and before the signature is created, `reserve` is called with
/// the key's public key and the position. If it refuses, the call returns
/// `TESS_ERR_ANCHOR` and nothing is signed. This is the write-ahead order
/// of `src/forge.rs`: the anchor, which lives outside the node's
/// restorable image, records the position first, so restoring an old
/// image cannot re-open it. The local checkpoint in `state_out` must still
/// be persisted before the signature is released.
#[no_mangle]
pub unsafe extern "C" fn tess_hkes_sign_anchored(
    key: *mut TessHkes,
    reserve: TessAnchorReserve,
    ctx: *mut c_void,
    offset: u64,
    msg: *const u8,
    msg_len: usize,
    sig_out: *mut u8,
    sig_cap: usize,
    sig_len: *mut usize,
    state_out: *mut u8,
) -> i32 {
    guard(|| {
        let Some(reserve) = reserve else {
            return TESS_ERR_NULL;
        };
        sign_with(
            key,
            |pk, period, offset| {
                if reserve(ctx, pk.as_ptr(), period, offset) == 0 {
                    TESS_OK
                } else {
                    TESS_ERR_ANCHOR
                }
            },
            offset,
            msg,
            msg_len,
            sig_out,
            sig_cap,
            sig_len,
            state_out,
        )
    })
}

#[allow(clippy::too_many_arguments)]
unsafe fn sign_with(
    key: *mut TessHkes,
    reserve: impl FnOnce(&Hash, u32, u64) -> i32,
    offset: u64,
    msg: *const u8,
    msg_len: usize,
    sig_out: *mut u8,
    sig_cap: usize,
    sig_len: *mut usize,
    state_out: *mut u8,
) -> i32 {
    need!(key, sig_out, sig_len, state_out);
    let mut k = locked(&(*key).inner);
    let Some(msg) = input(msg, msg_len) else {
        return TESS_ERR_NULL;
    };
    if offset >= k.slots_per_period {
        return TESS_ERR_PARAM;
    }
    let want = tess_hkes_sig_len(k.max_periods, k.slots_per_period);
    if sig_cap < want {
        return TESS_ERR_BUFFER;
    }
    // The local guard first, so a position this key already knows is
    // spent is never put to the anchor.
    let local = k.key.checkpoint();
    if local.last_signed.is_some_and(|l| offset <= l) {
        return TESS_ERR_REUSE;
    }
    let rc = reserve(&k.key.public_key(), local.period, offset);
    if rc != TESS_OK {
        return rc;
    }
    let Some(sig) = k.key.sign(offset, msg) else {
        return TESS_ERR_REUSE;
    };
    let mut bytes = Vec::with_capacity(want);
    // Bounded parameters (offset < slots <= 2^20, canonical counts)
    // make refusal unreachable; propagate it rather than unwrap.
    if sig.encode(&mut bytes).is_none() {
        return TESS_ERR_PARAM;
    }
    debug_assert_eq!(bytes.len(), want);
    write(state_out, &k.key.checkpoint().encode());
    write(sig_out, &bytes);
    *sig_len = bytes.len();
    TESS_OK
}

/// Restore a key under an external monotonic anchor, by the startup rules
/// of `src/anchor.rs` (`resume_state`). `state` is the local checkpoint.
/// `has_high_water` says whether the anchor has reserved anything for this
/// key, and if so `(hw_period, hw_offset)` is its high-water mark.
///
/// - No mark: only a fresh key (period 0, nothing signed) restores.
/// - The local checkpoint ahead of the mark, or a mark the key cannot
///   have: `TESS_ERR_ANCHOR`. Recovery is a new key on a newly enrolled
///   anchor.
/// - The mark ahead of the local checkpoint (an image rollback): the key
///   resumes *at the mark*.
///
/// On `TESS_OK`, `state_out` holds the state the key resumed from. Persist
/// it before signing.
#[no_mangle]
pub unsafe extern "C" fn tess_hkes_restore_anchored(
    seed: *const u8,
    max_periods: u32,
    slots_per_period: u64,
    state: *const u8,
    state_len: usize,
    has_high_water: u8,
    hw_period: u32,
    hw_offset: u64,
    out: *mut *mut TessHkes,
    state_out: *mut u8,
) -> i32 {
    guard(|| {
        need!(seed, out, state_out);
        if !hkes_params_ok(max_periods, slots_per_period) {
            return TESS_ERR_PARAM;
        }
        let Some(state) = input(state, state_len) else {
            return TESS_ERR_NULL;
        };
        let Some(local) = HashKesState::decode(state, max_periods, slots_per_period) else {
            return TESS_ERR_DECODE;
        };
        let high = (has_high_water != 0).then_some(HighWater {
            period: hw_period,
            offset: hw_offset,
        });
        let Ok(resume) = anchor::resume_state(local, high, max_periods, slots_per_period) else {
            return TESS_ERR_ANCHOR;
        };
        let s = zeroize::Zeroizing::new(hash_in(seed).unwrap());
        let Some(key) = HashKesSecret::restore(&s, max_periods, slots_per_period, &resume) else {
            return TESS_ERR_ANCHOR;
        };
        write(state_out, &resume.encode());
        *out = Box::into_raw(Box::new(TessHkes::new(key, max_periods, slots_per_period)));
        TESS_OK
    })
}

/// Verify a hash-KES signature on `msg` for slot `offset` of `period` under
/// the 32-byte public key `pk`. Returns `TESS_OK`, `TESS_INVALID`, or
/// `TESS_ERR_DECODE` for bytes that are not a signature under these
/// parameters. A caller that only accepts or rejects can treat any result
/// other than `TESS_OK` as a reject.
#[no_mangle]
pub unsafe extern "C" fn tess_hkes_verify(
    pk: *const u8,
    max_periods: u32,
    slots_per_period: u64,
    period: u32,
    offset: u64,
    msg: *const u8,
    msg_len: usize,
    sig: *const u8,
    sig_len: usize,
) -> i32 {
    guard(|| {
        need!(pk);
        if !hkes_params_ok(max_periods, slots_per_period) {
            return TESS_ERR_PARAM;
        }
        let (Some(msg), Some(sig)) = (input(msg, msg_len), input(sig, sig_len)) else {
            return TESS_ERR_NULL;
        };
        let s = match wire::decode_hash_kes_signature(sig, max_periods, slots_per_period) {
            Ok(s) => s,
            Err(e) => return decode_err(e),
        };
        let pk = hash_in(pk).unwrap();
        if period < max_periods
            && hashkes::verify(&pk, max_periods, slots_per_period, period, offset, msg, &s)
        {
            TESS_OK
        } else {
            TESS_INVALID
        }
    })
}

// ------------------------------------------------------------ anchored hash KES
//
// Anchored hash KES (SPEC §7b) splits a signature in two. The *period
// anchor* certifies one period's bottom root under the public key; it is
// published once per period. The *slot half* is what each header carries:
// 834 bytes at Cardano's parameters, against 1,516 for a full signature.
// A verifier checks each anchor once with `tess_hkes_verify_anchor`, keeps
// it, and then checks slot halves against it with `tess_hkes_verify_slot`.

/// Length of a period anchor for keys with `max_periods` periods, or 0 if
/// out of range.
#[no_mangle]
pub extern "C" fn tess_hkes_anchor_len(max_periods: u32) -> usize {
    if !(1..=TESS_HKES_MAX_PERIODS).contains(&max_periods) {
        return 0;
    }
    4 + N + N + (1 + LEN * N) + (1 + depth(u64::from(max_periods)) * N)
}

/// Length of a slot half for periods of `slots_per_period` slots, or 0 if
/// out of range.
#[no_mangle]
pub extern "C" fn tess_hkes_slot_sig_len(slots_per_period: u64) -> usize {
    if !(1..=TESS_HKES_MAX_SLOTS_PER_PERIOD).contains(&slots_per_period) {
        return 0;
    }
    (1 + LEN * N) + (1 + depth(slots_per_period) * N)
}

unsafe fn put(bytes: &[u8], out: *mut u8, cap: usize, len: *mut usize) -> i32 {
    if cap < bytes.len() {
        return TESS_ERR_BUFFER;
    }
    write(out, bytes);
    *len = bytes.len();
    TESS_OK
}

/// Write the anchor for the key's current period. This builds the period's
/// bottom tree if it is not built yet, which is the slow part of the
/// period's first signature. A forging node calls it at the start of each
/// period, off the path of any leader slot.
#[no_mangle]
pub unsafe extern "C" fn tess_hkes_anchor(
    key: *mut TessHkes,
    out: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
) -> i32 {
    guard(|| {
        need!(key, out, out_len);
        let mut k = locked(&(*key).inner);
        if out_cap < tess_hkes_anchor_len(k.max_periods) {
            return TESS_ERR_BUFFER;
        }
        let mut bytes = Vec::new();
        if k.key.anchor().encode(&mut bytes).is_none() {
            return TESS_ERR_PARAM;
        }
        put(&bytes, out, out_cap, out_len)
    })
}

/// Write the anchor for a later period without evolving the key, so a pool
/// can publish it before the period starts. The anchor is the same one
/// `tess_hkes_anchor` gives once the key reaches that period: this is not a
/// second use of the period's top one-time key. Costs one bottom-tree build.
#[no_mangle]
pub unsafe extern "C" fn tess_hkes_anchor_at(
    key: *const TessHkes,
    period: u32,
    out: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
) -> i32 {
    guard(|| {
        need!(key, out, out_len);
        let k = locked(&(*key).inner);
        if out_cap < tess_hkes_anchor_len(k.max_periods) {
            return TESS_ERR_BUFFER;
        }
        let Some(a) = k.key.anchor_at(period) else {
            return TESS_ERR_PARAM;
        };
        let mut bytes = Vec::new();
        if a.encode(&mut bytes).is_none() {
            return TESS_ERR_PARAM;
        }
        put(&bytes, out, out_cap, out_len)
    })
}

/// Write the slot half of a full signature: what a header carries once the
/// period's anchor is published.
#[no_mangle]
pub unsafe extern "C" fn tess_hkes_slot_part(
    max_periods: u32,
    slots_per_period: u64,
    sig: *const u8,
    sig_len: usize,
    out: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
) -> i32 {
    guard(|| {
        need!(out, out_len);
        if !hkes_params_ok(max_periods, slots_per_period) {
            return TESS_ERR_PARAM;
        }
        let Some(sig) = input(sig, sig_len) else {
            return TESS_ERR_NULL;
        };
        let s = match wire::decode_hash_kes_signature(sig, max_periods, slots_per_period) {
            Ok(s) => s,
            Err(e) => return decode_err(e),
        };
        let mut bytes = Vec::new();
        if s.slot_part().encode(&mut bytes).is_none() {
            return TESS_ERR_PARAM;
        }
        put(&bytes, out, out_cap, out_len)
    })
}

/// Check that a period anchor certifies its bottom root under `pk`.
/// Returns `TESS_OK`, `TESS_INVALID` or `TESS_ERR_DECODE`. On `TESS_OK`,
/// writes the anchor's period to `*period_out`, if that is not null.
#[no_mangle]
pub unsafe extern "C" fn tess_hkes_verify_anchor(
    pk: *const u8,
    max_periods: u32,
    anchor: *const u8,
    anchor_len: usize,
    period_out: *mut u32,
) -> i32 {
    guard(|| {
        need!(pk);
        if !(1..=TESS_HKES_MAX_PERIODS).contains(&max_periods) {
            return TESS_ERR_PARAM;
        }
        let Some(bytes) = input(anchor, anchor_len) else {
            return TESS_ERR_NULL;
        };
        let a = match wire::decode_period_anchor(bytes, max_periods) {
            Ok(a) => a,
            Err(e) => return decode_err(e),
        };
        if !hashkes::verify_anchor(&hash_in(pk).unwrap(), max_periods, &a) {
            return TESS_INVALID;
        }
        if !period_out.is_null() {
            *period_out = a.period;
        }
        TESS_OK
    })
}

/// Check a slot half on `msg` for slot `offset` of `period` against an
/// anchor. The anchor must already have passed `tess_hkes_verify_anchor`
/// under the signer's public key: this call does not check it again, which
/// is what makes a slot check cheap.
#[no_mangle]
pub unsafe extern "C" fn tess_hkes_verify_slot(
    anchor: *const u8,
    anchor_len: usize,
    max_periods: u32,
    slots_per_period: u64,
    period: u32,
    offset: u64,
    msg: *const u8,
    msg_len: usize,
    slot_sig: *const u8,
    slot_sig_len: usize,
) -> i32 {
    guard(|| {
        if !hkes_params_ok(max_periods, slots_per_period) {
            return TESS_ERR_PARAM;
        }
        let (Some(a), Some(msg), Some(s)) = (
            input(anchor, anchor_len),
            input(msg, msg_len),
            input(slot_sig, slot_sig_len),
        ) else {
            return TESS_ERR_NULL;
        };
        let a = match wire::decode_period_anchor(a, max_periods) {
            Ok(a) => a,
            Err(e) => return decode_err(e),
        };
        let s = match wire::decode_slot_sig(s, slots_per_period) {
            Ok(s) => s,
            Err(e) => return decode_err(e),
        };
        if hashkes::verify_slot(&a, slots_per_period, period, offset, msg, &s) {
            TESS_OK
        } else {
            TESS_INVALID
        }
    })
}

// ------------------------------------------------------------ iVRF

/// A pool's iVRF key for one epoch.
pub struct TessIvrf {
    inner: Mutex<IvrfInner>,
}

struct IvrfInner {
    key: IvrfKey,
    slots: u64,
}

fn ivrf_slots_ok(slots: u64) -> bool {
    (1..=TESS_IVRF_MAX_SLOTS).contains(&slots)
}

/// Length in bytes of an iVRF proof for an epoch of `slots` slots, or 0 if
/// `slots` is out of range.
#[no_mangle]
pub extern "C" fn tess_ivrf_proof_len(slots: u64) -> usize {
    if !ivrf_slots_ok(slots) {
        return 0;
    }
    32 + 1 + 32 * ivrf::depth_for(slots)
}

/// Build the iVRF key for `epoch` from a 32-byte master seed. The key holds
/// the epoch's whole Merkle tree: about 64 bytes a slot.
#[no_mangle]
pub unsafe extern "C" fn tess_ivrf_generate(
    master_seed: *const u8,
    epoch: u64,
    slots: u64,
    out: *mut *mut TessIvrf,
) -> i32 {
    guard(|| {
        need!(master_seed, out);
        if !ivrf_slots_ok(slots) {
            return TESS_ERR_PARAM;
        }
        let s = zeroize::Zeroizing::new(hash_in(master_seed).unwrap());
        let key = IvrfKey::generate(&s, epoch, slots);
        *out = Box::into_raw(Box::new(TessIvrf {
            inner: Mutex::new(IvrfInner { key, slots }),
        }));
        TESS_OK
    })
}

/// Free an iVRF key. Its epoch seed is overwritten with zeros. A null
/// handle is ignored.
#[no_mangle]
pub unsafe extern "C" fn tess_ivrf_free(key: *mut TessIvrf) {
    if !key.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| drop(Box::from_raw(key))));
    }
}

/// Write the epoch commitment: the 32-byte Merkle root a pool registers
/// on chain before the epoch's nonce is fixed.
#[no_mangle]
pub unsafe extern "C" fn tess_ivrf_commitment(key: *const TessIvrf, out: *mut u8) -> i32 {
    guard(|| {
        need!(key, out);
        write(out, &locked(&(*key).inner).key.commitment());
        TESS_OK
    })
}

/// Evaluate at slot `index` of the epoch under the epoch nonce. Writes the
/// 32-byte leader output (for `tess_leader_check`), the 32-byte nonce
/// contribution, and the proof (`*proof_len` bytes).
#[no_mangle]
pub unsafe extern "C" fn tess_ivrf_eval(
    key: *const TessIvrf,
    index: u64,
    nonce: *const u8,
    leader_out: *mut u8,
    nonce_out: *mut u8,
    proof_out: *mut u8,
    proof_cap: usize,
    proof_len: *mut usize,
) -> i32 {
    guard(|| {
        need!(key, nonce, leader_out, nonce_out, proof_out, proof_len);
        let k = locked(&(*key).inner);
        if index >= k.slots {
            return TESS_ERR_PARAM;
        }
        if proof_cap < tess_ivrf_proof_len(k.slots) {
            return TESS_ERR_BUFFER;
        }
        let (o, p) = k.key.eval(index, &hash_in(nonce).unwrap());
        let Some(bytes) = wire::encode_ivrf_proof(&p) else {
            return TESS_ERR_PARAM;
        };
        write(leader_out, &o.leader);
        write(nonce_out, &o.nonce);
        write(proof_out, &bytes);
        *proof_len = bytes.len();
        TESS_OK
    })
}

/// Verify an iVRF proof for slot `index` against a pool's commitment and
/// recompute its outputs. On `TESS_OK` writes the leader output and the
/// nonce contribution. Otherwise returns `TESS_INVALID`, `TESS_ERR_DECODE`,
/// or `TESS_ERR_PARAM` for an index outside the epoch.
#[no_mangle]
pub unsafe extern "C" fn tess_ivrf_verify(
    commitment: *const u8,
    slots: u64,
    index: u64,
    nonce: *const u8,
    proof: *const u8,
    proof_len: usize,
    leader_out: *mut u8,
    nonce_out: *mut u8,
) -> i32 {
    guard(|| {
        need!(commitment, nonce, leader_out, nonce_out);
        if !ivrf_slots_ok(slots) || index >= slots {
            return TESS_ERR_PARAM;
        }
        let Some(proof) = input(proof, proof_len) else {
            return TESS_ERR_NULL;
        };
        let p = match wire::decode_ivrf_proof(proof, slots) {
            Ok(p) => p,
            Err(e) => return decode_err(e),
        };
        let c = hash_in(commitment).unwrap();
        let n = hash_in(nonce).unwrap();
        match ivrf::verify(&c, ivrf::depth_for(slots), index, &n, &p) {
            Some(o) => {
                write(leader_out, &o.leader);
                write(nonce_out, &o.nonce);
                TESS_OK
            }
            None => TESS_INVALID,
        }
    })
}

// ------------------------------------------------------------ leader check

/// Tesseract's leader check (`src/leader.rs`): is a pool with `stake` of
/// `total` the leader for a slot whose iVRF leader output is `output`, at
/// active-slot coefficient `f = f_num / f_den`? Integer fixed point, so
/// every node gets the same answer. `f` must be in (0, 1/2], and `stake`
/// must not exceed `total`. Writes 1 or 0 to `*is_leader`.
#[no_mangle]
pub unsafe extern "C" fn tess_leader_check(
    output: *const u8,
    f_num: u64,
    f_den: u64,
    stake: u64,
    total: u64,
    is_leader: *mut u8,
) -> i32 {
    guard(|| {
        need!(output, is_leader);
        if !leader::valid_active_slot_coeff(f_num, f_den) || stake > total {
            return TESS_ERR_PARAM;
        }
        let c: BigInt = leader::neg_ln_one_minus(f_num, f_den);
        let o = hash_in(output).unwrap();
        *is_leader = u8::from(leader::is_leader_exact(&o, &c, stake, total));
        TESS_OK
    })
}

// ------------------------------------------------------------ cold key and opcerts

/// A pool's SLH-DSA-SHA2-128s cold key (FIPS 205).
pub struct TessCold {
    key: Mutex<ColdKey>,
}

/// Length in bytes of an operational certificate, with or without a
/// classical (Ed25519) hot key in it.
#[no_mangle]
pub extern "C" fn tess_opcert_len(has_classical: u8) -> usize {
    1 + 1 + if has_classical != 0 { 32 } else { 0 } + 32 + 8 + 4 + COLD_SIG_LEN
}

/// Derive a cold key from a 32-byte secret seed.
#[no_mangle]
pub unsafe extern "C" fn tess_cold_generate(seed: *const u8, out: *mut *mut TessCold) -> i32 {
    guard(|| {
        need!(seed, out);
        let s = zeroize::Zeroizing::new(hash_in(seed).unwrap());
        *out = Box::into_raw(Box::new(TessCold {
            key: Mutex::new(ColdKey::from_seed(&s)),
        }));
        TESS_OK
    })
}

/// Free a cold key. Its SLH-DSA private key zeroizes itself. A null handle
/// is ignored.
#[no_mangle]
pub unsafe extern "C" fn tess_cold_free(key: *mut TessCold) {
    if !key.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| drop(Box::from_raw(key))));
    }
}

/// Write the cold verification key (`TESS_COLD_VK_LEN` bytes).
#[no_mangle]
pub unsafe extern "C" fn tess_cold_vk(key: *const TessCold, vk_out: *mut u8) -> i32 {
    guard(|| {
        need!(key, vk_out);
        write(vk_out, &locked(&(*key).key).vk);
        TESS_OK
    })
}

/// Write the 32-byte pool id of a cold verification key.
#[no_mangle]
pub unsafe extern "C" fn tess_pool_id(cold_vk: *const u8, id_out: *mut u8) -> i32 {
    guard(|| {
        need!(cold_vk, id_out);
        let vk = slice::from_raw_parts(cold_vk, COLD_VK_LEN);
        write(id_out, &block::pool_id(vk));
        TESS_OK
    })
}

/// Issue an operational certificate: the cold key delegates block signing
/// for header scheme `scheme_id` to the KES key `kes_pk`, from
/// `start_period`, with issue counter `counter`. `scheme_id` must be in
/// the registry, and `classical_vk` -- the 32-byte Ed25519 hot key -- must
/// be present exactly when that scheme requires it (0x01/0x02/0x04/0x06)
/// and null for the post-quantum-only schemes (0x03/0x05/0x07); any other
/// pair is `TESS_ERR_PARAM`, refused before signing, because the ledger
/// would refuse the certificate at registration (issue #413). A present
/// key must also decompress as a non-weak Ed25519 point: an undecodable
/// or small-order key can never pass strict header verification, so it
/// is `TESS_ERR_PARAM` before signing too (issue #427).
/// SLH-DSA-128s signing takes a fraction of a second.
#[no_mangle]
pub unsafe extern "C" fn tess_opcert_issue(
    key: *const TessCold,
    scheme_id: u8,
    classical_vk: *const u8,
    kes_pk: *const u8,
    counter: u64,
    start_period: u32,
    out: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
) -> i32 {
    guard(|| {
        need!(key, kes_pk, out, out_len);
        let classical = hash_in(classical_vk);
        // The ledger's registration predicates, at the boundary that signs
        // (issue #413): an unknown id, or classical-key presence that
        // disagrees with the scheme, can only mint a certificate
        // registration always refuses. Before the buffer check, so a bad
        // pair says PARAM whatever the capacity.
        let Some(def) = scheme::lookup(scheme_id) else {
            return TESS_ERR_PARAM;
        };
        if def.classical != classical.is_some() {
            return TESS_ERR_PARAM;
        }
        // Issue #427: the ledger's key predicate as well as its pair
        // predicates, still before the buffer check and signing.
        if classical
            .as_ref()
            .is_some_and(|vk| !block::classical_vk_decodes_nonweak(vk))
        {
            return TESS_ERR_PARAM;
        }
        if out_cap < tess_opcert_len(u8::from(classical.is_some())) {
            return TESS_ERR_BUFFER;
        }
        let oc = locked(&(*key).key).issue_opcert(
            scheme_id,
            classical,
            hash_in(kes_pk).unwrap(),
            counter,
            start_period,
        );
        let mut bytes = Vec::new();
        // A just-issued certificate's cold signature is exact-length,
        // so refusal is unreachable; propagate it rather than unwrap
        // (issue #443).
        if oc.encode(&mut bytes).is_none() {
            return TESS_ERR_PARAM;
        }
        write(out, &bytes);
        *out_len = bytes.len();
        TESS_OK
    })
}

/// Check an operational certificate's cold signature under `cold_vk`.
/// Returns `TESS_OK`, `TESS_INVALID`, or `TESS_ERR_DECODE`.
#[no_mangle]
pub unsafe extern "C" fn tess_opcert_verify(
    cold_vk: *const u8,
    opcert: *const u8,
    opcert_len: usize,
) -> i32 {
    guard(|| {
        need!(cold_vk);
        let Some(bytes) = input(opcert, opcert_len) else {
            return TESS_ERR_NULL;
        };
        let oc = match wire::decode_opcert(bytes) {
            Ok(oc) => oc,
            Err(e) => return decode_err(e),
        };
        let vk = slice::from_raw_parts(cold_vk, COLD_VK_LEN);
        if oc.verify(vk) {
            TESS_OK
        } else {
            TESS_INVALID
        }
    })
}

/// Read an operational certificate's fields, without checking its
/// signature. `classical_out` (32 bytes) may be null. `*has_classical`
/// says whether the certificate carries a classical key.
#[no_mangle]
pub unsafe extern "C" fn tess_opcert_fields(
    opcert: *const u8,
    opcert_len: usize,
    scheme_id: *mut u8,
    kes_pk_out: *mut u8,
    counter: *mut u64,
    start_period: *mut u32,
    has_classical: *mut u8,
    classical_out: *mut u8,
) -> i32 {
    guard(|| {
        need!(scheme_id, kes_pk_out, counter, start_period, has_classical);
        let Some(bytes) = input(opcert, opcert_len) else {
            return TESS_ERR_NULL;
        };
        let oc = match wire::decode_opcert(bytes) {
            Ok(oc) => oc,
            Err(e) => return decode_err(e),
        };
        *scheme_id = oc.scheme_id;
        write(kes_pk_out, &oc.kes_pk);
        *counter = oc.counter;
        *start_period = oc.start_period;
        *has_classical = u8::from(oc.classical_vk.is_some());
        if let (Some(vk), false) = (oc.classical_vk, classical_out.is_null()) {
            write(classical_out, &vk);
        }
        TESS_OK
    })
}
