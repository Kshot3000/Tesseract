//! Verify-only Tesseract light client for WebAssembly.
//!
//! Built for `wasm32-unknown-unknown`, this module rebuilds a chain's
//! genesis ledger from its public genesis (`Genesis::encode`) and validates
//! blocks one by one with the same `Ledger::apply_block` a full node runs:
//! iVRF proofs and the leader check, hash-KES signatures (full or anchored),
//! operational certificates under the SLH-DSA cold key, commitments,
//! anchors, the epoch nonce. Nothing in it signs and it holds no secret.
//!
//! The exports are plain `extern "C"` functions over linear memory, so any
//! WebAssembly host can call them with no generated glue. `js/tesseract.mjs`
//! wraps them for JavaScript. Pointers are into the module's memory:
//! allocate input with `tw_alloc`, copy bytes in, pass the pointer, free it
//! with `tw_free`.
//!
//! Return codes match the C ABI in `ffi/` where they overlap:
//! `TW_OK` 0, `TW_INVALID` 1 (checked and refused), `TW_ERR_NULL` -1,
//! `TW_ERR_PARAM` -2, `TW_ERR_DECODE` -5.
//!
//! On wasm32-unknown-unknown a panic aborts: it traps the instance. None is
//! expected on any input (decoding is strict and bounded), but a host
//! that sees a trap must discard the instance, not keep using it.

use std::slice;
use std::sync::Mutex;

use tesseract::block::COLD_VK_LEN;
use tesseract::genesis::Genesis;
use tesseract::hash::Hash;
use tesseract::hashkes;
use tesseract::ivrf;
use tesseract::ledger::Ledger;
use tesseract::wire;

pub const TW_OK: i32 = 0;
pub const TW_INVALID: i32 = 1;
pub const TW_ERR_NULL: i32 = -1;
pub const TW_ERR_PARAM: i32 = -2;
pub const TW_ERR_DECODE: i32 = -5;

/// Interface version; bumped on any change to an export's meaning.
pub const TW_ABI_VERSION: u32 = 1;

/// Bounds on caller-chosen parameters of the standalone primitives, as in
/// the C ABI: they keep a verifier's work bounded.
const MAX_SLOTS_PER_PERIOD: u64 = 1 << 20;
const MAX_PERIODS: u32 = 1 << 16;
const MAX_IVRF_SLOTS: u64 = 1 << 21;

#[cfg(target_arch = "wasm32")]
mod no_rng {
    // Verification needs no randomness. Any path that asks for it (key
    // generation, hedged signing) fails instead of running on a weak or
    // missing source.
    fn refuse(_: &mut [u8]) -> Result<(), getrandom::Error> {
        Err(getrandom::Error::UNSUPPORTED)
    }
    getrandom::register_custom_getrandom!(refuse);
}

unsafe fn input<'a>(p: *const u8, len: usize) -> Option<&'a [u8]> {
    if len == 0 {
        Some(&[])
    } else if p.is_null() {
        None
    } else {
        Some(slice::from_raw_parts(p, len))
    }
}

unsafe fn hash_in(p: *const u8) -> Option<Hash> {
    (!p.is_null()).then(|| slice::from_raw_parts(p, 32).try_into().unwrap())
}

unsafe fn write(out: *mut u8, bytes: &[u8]) {
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len());
}

#[no_mangle]
pub extern "C" fn tw_abi_version() -> u32 {
    TW_ABI_VERSION
}

/// Allocate `len` zeroed bytes of module memory (1-byte aligned). Returns
/// null for `len == 0` or if the allocation cannot be made — a
/// caller-chosen length must never trap the instance (issue #278:
/// `vec![0u8; len]` panics with capacity overflow above `isize::MAX`,
/// and an `extern "C"` panic cannot unwind). A raw `alloc_zeroed` paired
/// with `dealloc` of the same layout in `tw_free`, not a `Vec`: a `Vec`
/// may reserve more than `len` while leaving it uninitialised (the
/// JavaScript wrapper documents its output allocations as zeroed), and
/// the fallible `try_reserve_exact` + boxed-slice shape was observed to
/// trap in the wasm32 allocator on free for lengths of 16 and up, so the
/// layout `tw_free` rebuilds must be exactly the one allocated here.
#[no_mangle]
pub extern "C" fn tw_alloc(len: usize) -> *mut u8 {
    let Ok(layout) = std::alloc::Layout::array::<u8>(len) else {
        return std::ptr::null_mut();
    };
    if layout.size() == 0 {
        return std::ptr::null_mut();
    }
    // Safety: layout has nonzero size; alloc_zeroed returns null on failure.
    unsafe { std::alloc::alloc_zeroed(layout) }
}

/// Free memory from `tw_alloc`, with the same `len`.
///
/// # Safety
/// `p` must come from `tw_alloc(len)` and not have been freed.
#[no_mangle]
pub unsafe extern "C" fn tw_free(p: *mut u8, len: usize) {
    if !p.is_null() && len != 0 {
        if let Ok(layout) = std::alloc::Layout::array::<u8>(len) {
            std::alloc::dealloc(p, layout);
        }
    }
}

// ------------------------------------------------------------ chain

/// A light client's view of one chain: the ledger built from its genesis
/// and every block applied since, plus the reason for the last refusal.
pub struct TwChain {
    ledger: Ledger,
    // Interior mutability because the read exports take a const handle
    // and their refusals must still record why (issue #405). This does
    // not make a handle safe to use concurrently: the ledger beside it
    // is not locked.
    last_error: Mutex<String>,
}

impl TwChain {
    fn set_error(&self, msg: String) {
        *self.last_error.lock().unwrap_or_else(|e| e.into_inner()) = msg;
    }

    fn error(&self) -> String {
        self.last_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

/// Open a chain from an encoded genesis. Returns a handle, or null if the
/// genesis does not decode or a registration in it does not verify (then
/// `tw_last_error` says why).
///
/// # Safety
/// `genesis` must point to `len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn tw_chain_open(genesis: *const u8, len: usize) -> *mut TwChain {
    set_open_error(String::new());
    let Some(bytes) = input(genesis, len) else {
        set_open_error("null genesis".into());
        return std::ptr::null_mut();
    };
    let g: Genesis = match wire::decode_genesis(bytes) {
        Ok(g) => g,
        Err(e) => {
            set_open_error(format!("genesis does not decode: {e}"));
            return std::ptr::null_mut();
        }
    };
    match g.ledger() {
        Ok(ledger) => Box::into_raw(Box::new(TwChain {
            ledger,
            last_error: Mutex::new(String::new()),
        })),
        Err(e) => {
            set_open_error(format!("genesis registration refused: {e}"));
            std::ptr::null_mut()
        }
    }
}

thread_local! {
    static OPEN_ERROR: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

fn set_open_error(s: String) {
    OPEN_ERROR.with(|e| *e.borrow_mut() = s);
}

/// Validate one encoded block against the chain and, if it is valid,
/// apply it. `TW_OK`: applied, the tip moved. `TW_INVALID`: the ledger
/// refused it (wrong parent, bad signature, not a leader, ...).
/// `TW_ERR_DECODE`: not a well-formed block. On anything but `TW_OK` with
/// a live handle the chain is unchanged and `tw_last_error` says why.
///
/// # Safety
/// `chain` must come from `tw_chain_open`; `block` must point to `len`
/// readable bytes.
#[no_mangle]
pub unsafe extern "C" fn tw_chain_apply(chain: *mut TwChain, block: *const u8, len: usize) -> i32 {
    let Some(c) = chain.as_mut() else {
        return TW_ERR_NULL;
    };
    let Some(bytes) = input(block, len) else {
        c.set_error("null block".into());
        return TW_ERR_NULL;
    };
    let b = match wire::decode_block(bytes, &c.ledger.params) {
        Ok(b) => b,
        Err(e) => {
            c.set_error(format!("block does not decode: {e}"));
            return TW_ERR_DECODE;
        }
    };
    // `Ledger::apply_block` applies the header before the block's
    // registrations, so a block whose header is good but whose body
    // carries a bad registration would leave the header applied. A full
    // node never sees that (`chain::ChainStore` validates on a copy of the
    // parent's state); the light client does the same: validate on a
    // copy, keep it only if the whole block passed.
    let mut next = c.ledger.clone();
    match next.apply_block(&b) {
        Ok(()) => {
            c.ledger = next;
            c.set_error(String::new());
            TW_OK
        }
        Err(e) => {
            c.set_error(format!("block refused: {e}"));
            TW_INVALID
        }
    }
}

/// Write the tip to `out` (48 bytes: block hash, block number u64 LE,
/// slot u64 LE). `TW_INVALID` if no block has been applied yet. On a
/// refusal with a live handle, `tw_last_error` says why; success leaves
/// an earlier refusal's reason in place.
///
/// # Safety
/// `chain` from `tw_chain_open`; `out` writable for 48 bytes.
#[no_mangle]
pub unsafe extern "C" fn tw_chain_tip(chain: *const TwChain, out: *mut u8) -> i32 {
    let Some(c) = chain.as_ref() else {
        return TW_ERR_NULL;
    };
    if out.is_null() {
        c.set_error("null tip output".into());
        return TW_ERR_NULL;
    }
    let Some((hash, block_no, slot)) = c.ledger.tip() else {
        c.set_error("no block applied yet".into());
        return TW_INVALID;
    };
    write(out, &hash);
    write(out.add(32), &block_no.to_le_bytes());
    write(out.add(40), &slot.to_le_bytes());
    TW_OK
}

/// Write the epoch nonce for `epoch` to `out` (32 bytes), as the chain
/// stands: for an epoch whose nonce is not final yet, the value it would
/// take if no more blocks came. `epoch` may be at most one past the tip's
/// epoch. Changes no ledger state. On a refusal with a live handle,
/// `tw_last_error` says why; success leaves an earlier refusal's reason
/// in place.
///
/// # Safety
/// `chain` from `tw_chain_open`; `out` writable for 32 bytes.
#[no_mangle]
pub unsafe extern "C" fn tw_chain_nonce(chain: *const TwChain, epoch: u64, out: *mut u8) -> i32 {
    let Some(c) = chain.as_ref() else {
        return TW_ERR_NULL;
    };
    if out.is_null() {
        c.set_error("null nonce output".into());
        return TW_ERR_NULL;
    }
    let tip_epoch = c
        .ledger
        .tip()
        .map_or(0, |(_, _, slot)| c.ledger.params.epoch_of(slot));
    if epoch > tip_epoch.saturating_add(1) {
        c.set_error(format!(
            "epoch {epoch} is more than one past tip epoch {tip_epoch}"
        ));
        return TW_ERR_PARAM;
    }
    let mut l = c.ledger.clone();
    write(out, &l.nonce_for(epoch));
    TW_OK
}

/// Copy the reason for the last refusal into `out` (UTF-8, at most `cap`
/// bytes) and return its full length. Every non-`TW_OK` chain call with a
/// live handle sets its own reason; read it after such a return, because
/// a successful tip or nonce read leaves it in place (a successful apply
/// clears it). With a null `chain`, the reason `tw_chain_open` last
/// returned null. Null-chain calls and the standalone primitive checks
/// have no handle to store into and return a code only. For a live
/// handle, empty when nothing was refused or after a successful apply.
///
/// # Safety
/// `chain` null or from `tw_chain_open`; `out` writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn tw_last_error(chain: *const TwChain, out: *mut u8, cap: usize) -> usize {
    let msg = match chain.as_ref() {
        Some(c) => c.error(),
        None => OPEN_ERROR.with(|e| e.borrow().clone()),
    };
    if !out.is_null() {
        write(out, &msg.as_bytes()[..msg.len().min(cap)]);
    }
    msg.len()
}

/// Close a chain.
///
/// # Safety
/// `chain` null or from `tw_chain_open`, not already closed.
#[no_mangle]
pub unsafe extern "C" fn tw_chain_close(chain: *mut TwChain) {
    if !chain.is_null() {
        drop(Box::from_raw(chain));
    }
}

// ------------------------------------------------------------ primitives

fn hkes_params_ok(max_periods: u32, slots_per_period: u64) -> bool {
    (1..=MAX_PERIODS).contains(&max_periods)
        && (1..=MAX_SLOTS_PER_PERIOD).contains(&slots_per_period)
}

fn decode_err(_: wire::WireError) -> i32 {
    TW_ERR_DECODE
}

/// Check a full hash-KES signature on `msg` for slot `offset` of `period`.
///
/// # Safety
/// `pk` readable for 32 bytes; `msg`, `sig` for their lengths.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn tw_hkes_verify(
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
    if !hkes_params_ok(max_periods, slots_per_period) {
        return TW_ERR_PARAM;
    }
    let (Some(pk), Some(msg), Some(sig)) = (hash_in(pk), input(msg, msg_len), input(sig, sig_len))
    else {
        return TW_ERR_NULL;
    };
    let s = match wire::decode_hash_kes_signature(sig, max_periods, slots_per_period) {
        Ok(s) => s,
        Err(e) => return decode_err(e),
    };
    if period < max_periods
        && hashkes::verify(&pk, max_periods, slots_per_period, period, offset, msg, &s)
    {
        TW_OK
    } else {
        TW_INVALID
    }
}

/// Check a period anchor under hash-KES public key `pk`. On `TW_OK`, its
/// period is written to `period_out` if that is not null.
///
/// # Safety
/// `pk` readable for 32 bytes, `anchor` for `anchor_len`; `period_out`
/// null or writable for 4 bytes.
#[no_mangle]
pub unsafe extern "C" fn tw_hkes_verify_anchor(
    pk: *const u8,
    max_periods: u32,
    anchor: *const u8,
    anchor_len: usize,
    period_out: *mut u32,
) -> i32 {
    if !(1..=MAX_PERIODS).contains(&max_periods) {
        return TW_ERR_PARAM;
    }
    let (Some(pk), Some(bytes)) = (hash_in(pk), input(anchor, anchor_len)) else {
        return TW_ERR_NULL;
    };
    let a = match wire::decode_period_anchor(bytes, max_periods) {
        Ok(a) => a,
        Err(e) => return decode_err(e),
    };
    if !hashkes::verify_anchor(&pk, max_periods, &a) {
        return TW_INVALID;
    }
    if !period_out.is_null() {
        period_out.write_unaligned(a.period);
    }
    TW_OK
}

/// Check an anchored slot half against an anchor that already passed
/// `tw_hkes_verify_anchor`.
///
/// # Safety
/// Each pointer readable for its length.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn tw_hkes_verify_slot(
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
    if !hkes_params_ok(max_periods, slots_per_period) {
        return TW_ERR_PARAM;
    }
    let (Some(a), Some(msg), Some(s)) = (
        input(anchor, anchor_len),
        input(msg, msg_len),
        input(slot_sig, slot_sig_len),
    ) else {
        return TW_ERR_NULL;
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
        TW_OK
    } else {
        TW_INVALID
    }
}

/// Check an iVRF proof for slot `index` of an epoch of `slots` slots under
/// `commitment` and epoch nonce `nonce`. On `TW_OK` the leader and nonce
/// outputs (32 bytes each) are written to `leader_out` and `nonce_out`.
///
/// # Safety
/// `commitment`, `nonce` readable and `leader_out`, `nonce_out` writable
/// for 32 bytes; `proof` readable for `proof_len`.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn tw_ivrf_verify(
    commitment: *const u8,
    slots: u64,
    index: u64,
    nonce: *const u8,
    proof: *const u8,
    proof_len: usize,
    leader_out: *mut u8,
    nonce_out: *mut u8,
) -> i32 {
    if !(1..=MAX_IVRF_SLOTS).contains(&slots) || index >= slots {
        return TW_ERR_PARAM;
    }
    let (Some(c), Some(n), Some(proof)) =
        (hash_in(commitment), hash_in(nonce), input(proof, proof_len))
    else {
        return TW_ERR_NULL;
    };
    if leader_out.is_null() || nonce_out.is_null() {
        return TW_ERR_NULL;
    }
    let p = match wire::decode_ivrf_proof(proof, slots) {
        Ok(p) => p,
        Err(e) => return decode_err(e),
    };
    match ivrf::verify(&c, ivrf::depth_for(slots), index, &n, &p) {
        Some(o) => {
            write(leader_out, &o.leader);
            write(nonce_out, &o.nonce);
            TW_OK
        }
        None => TW_INVALID,
    }
}

/// Check an operational certificate's SLH-DSA signature under `cold_vk`.
///
/// # Safety
/// `cold_vk` readable for 32 bytes, `opcert` for `opcert_len`.
#[no_mangle]
pub unsafe extern "C" fn tw_opcert_verify(
    cold_vk: *const u8,
    opcert: *const u8,
    opcert_len: usize,
) -> i32 {
    if cold_vk.is_null() {
        return TW_ERR_NULL;
    }
    let Some(bytes) = input(opcert, opcert_len) else {
        return TW_ERR_NULL;
    };
    let oc = match wire::decode_opcert(bytes) {
        Ok(oc) => oc,
        Err(e) => return decode_err(e),
    };
    if oc.verify(slice::from_raw_parts(cold_vk, COLD_VK_LEN)) {
        TW_OK
    } else {
        TW_INVALID
    }
}
