//! One handle, several threads (issue #236).
//!
//! The Haskell bindings expose each handle as an ordinary safe value, so
//! nothing there stops two threads signing with the same hash-KES key at
//! once. The lock therefore lives inside the Rust handle: calls on one
//! handle serialize, whichever language is calling. The test that matters
//! is the one-time-key guard: many threads ask for the same slot, exactly
//! one gets a signature, and the anchor is asked to reserve it only once.

use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Barrier;

use tesseract_ffi::*;

/// A handle shared between threads, the way a C or Haskell caller shares
/// one. The ABI contract is what makes this sound: calls serialize on the
/// handle's own lock, and nobody frees it while a call is running.
struct Shared<T>(*mut T);
unsafe impl<T> Send for Shared<T> {}
unsafe impl<T> Sync for Shared<T> {}

fn sign(k: *mut TessHkes, offset: u64, msg: &[u8], cap: usize) -> (i32, Vec<u8>) {
    let mut sig = vec![0u8; cap];
    let (mut n, mut st) = (0usize, [0u8; TESS_HKES_STATE_LEN]);
    let rc = unsafe {
        tess_hkes_sign(
            k,
            offset,
            msg.as_ptr(),
            msg.len(),
            sig.as_mut_ptr(),
            sig.len(),
            &mut n,
            st.as_mut_ptr(),
        )
    };
    sig.truncate(n);
    (rc, sig)
}

#[test]
fn concurrent_signatures_for_one_slot_produce_exactly_one() {
    let seed = [0x36u8; 32];
    // Enough slots that the first signature's bottom-tree build is a wide
    // window: without the lock, every thread passes the local no-reuse
    // check before any of them records the slot as spent.
    let (mp, spp, offset, threads) = (4u32, 256u64, 7u64, 8usize);
    let mut k = ptr::null_mut();
    assert_eq!(
        unsafe { tess_hkes_generate(seed.as_ptr(), mp, spp, &mut k) },
        TESS_OK
    );
    let mut pk = [0u8; 32];
    assert_eq!(unsafe { tess_hkes_public_key(k, pk.as_mut_ptr()) }, TESS_OK);
    let shared = Shared(k);
    let barrier = Barrier::new(threads);
    let cap = tess_hkes_sig_len(mp, spp);

    let results: Vec<(i32, Vec<u8>, Vec<u8>)> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads)
            .map(|i| {
                let (shared, barrier) = (&shared, &barrier);
                s.spawn(move || {
                    let msg = format!("thread {i} wants slot {offset}").into_bytes();
                    barrier.wait();
                    let (rc, sig) = sign(shared.0, offset, &msg, cap);
                    (rc, sig, msg)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    let ok: Vec<_> = results.iter().filter(|(rc, _, _)| *rc == TESS_OK).collect();
    assert_eq!(
        ok.len(),
        1,
        "one WOTS+ key, one signature; got codes {:?}",
        results.iter().map(|(rc, _, _)| *rc).collect::<Vec<_>>()
    );
    assert!(results
        .iter()
        .all(|(rc, _, _)| *rc == TESS_OK || *rc == TESS_ERR_REUSE));
    let (_, sig, msg) = ok[0];
    assert_eq!(
        unsafe {
            tess_hkes_verify(
                pk.as_ptr(),
                mp,
                spp,
                0,
                offset,
                msg.as_ptr(),
                msg.len(),
                sig.as_ptr(),
                sig.len(),
            )
        },
        TESS_OK,
        "the one signature that came out is a real one"
    );
    // And the handle is still usable afterwards, for a later slot.
    assert_eq!(sign(k, offset + 1, b"next slot", cap).0, TESS_OK);
    unsafe { tess_hkes_free(k) };
}

/// A correct one-slot anchor, counting how often it is asked: the first
/// reservation wins, every later one is refused.
#[derive(Default)]
struct CountingAnchor {
    calls: AtomicUsize,
    taken: AtomicBool,
}

unsafe extern "C" fn counting_reserve(
    ctx: *mut c_void,
    _pk: *const u8,
    _period: u32,
    _offset: u64,
) -> i32 {
    let a = &*(ctx as *const CountingAnchor);
    a.calls.fetch_add(1, Ordering::SeqCst);
    if a.taken.swap(true, Ordering::SeqCst) {
        1
    } else {
        0
    }
}

#[test]
fn concurrent_anchored_signatures_reserve_the_slot_once() {
    let seed = [0x37u8; 32];
    let (mp, spp, offset, threads) = (4u32, 256u64, 3u64, 8usize);
    let mut k = ptr::null_mut();
    assert_eq!(
        unsafe { tess_hkes_generate(seed.as_ptr(), mp, spp, &mut k) },
        TESS_OK
    );
    let shared = Shared(k);
    let barrier = Barrier::new(threads);
    let reserves = CountingAnchor::default();
    let cap = tess_hkes_sig_len(mp, spp);

    let codes: Vec<i32> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads)
            .map(|i| {
                let (shared, barrier, reserves) = (&shared, &barrier, &reserves);
                s.spawn(move || {
                    let msg = format!("anchored thread {i}").into_bytes();
                    let mut sig = vec![0u8; cap];
                    let (mut n, mut st) = (0usize, [0u8; TESS_HKES_STATE_LEN]);
                    barrier.wait();
                    unsafe {
                        tess_hkes_sign_anchored(
                            shared.0,
                            Some(counting_reserve),
                            reserves as *const CountingAnchor as *mut c_void,
                            offset,
                            msg.as_ptr(),
                            msg.len(),
                            sig.as_mut_ptr(),
                            sig.len(),
                            &mut n,
                            st.as_mut_ptr(),
                        )
                    }
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    assert_eq!(
        codes.iter().filter(|c| **c == TESS_OK).count(),
        1,
        "{codes:?}"
    );
    assert!(codes.iter().all(|c| *c == TESS_OK || *c == TESS_ERR_REUSE));
    assert_eq!(
        reserves.calls.load(Ordering::SeqCst),
        1,
        "a spent slot is never put to the anchor a second time"
    );
    unsafe { tess_hkes_free(k) };
}

#[test]
fn ivrf_and_cold_handles_stay_consistent_from_every_thread() {
    let seed = [0x38u8; 32];
    let nonce = [0x39u8; 32];
    let slots = 64u64;
    let mut ivrf = ptr::null_mut();
    assert_eq!(
        unsafe { tess_ivrf_generate(seed.as_ptr(), 1, slots, &mut ivrf) },
        TESS_OK
    );
    let mut cold = ptr::null_mut();
    assert_eq!(
        unsafe { tess_cold_generate(seed.as_ptr(), &mut cold) },
        TESS_OK
    );
    let mut vk = [0u8; TESS_COLD_VK_LEN];
    assert_eq!(unsafe { tess_cold_vk(cold, vk.as_mut_ptr()) }, TESS_OK);
    let kes_pk = [0x42u8; 32];
    let (ivrf_s, cold_s) = (Shared(ivrf), Shared(cold));
    let barrier = Barrier::new(4);

    let answers: Vec<([u8; 32], Vec<u8>, Vec<u8>)> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let (ivrf_s, cold_s, barrier) = (&ivrf_s, &cold_s, &barrier);
                s.spawn(move || {
                    barrier.wait();
                    let (mut lo, mut no, mut n) = ([0u8; 32], [0u8; 32], 0usize);
                    let mut proof = vec![0u8; tess_ivrf_proof_len(slots)];
                    let rc = unsafe {
                        tess_ivrf_eval(
                            ivrf_s.0,
                            5,
                            nonce.as_ptr(),
                            lo.as_mut_ptr(),
                            no.as_mut_ptr(),
                            proof.as_mut_ptr(),
                            proof.len(),
                            &mut n,
                        )
                    };
                    assert_eq!(rc, TESS_OK);
                    proof.truncate(n);
                    let mut oc = vec![0u8; tess_opcert_len(0)];
                    let mut m = 0usize;
                    let rc = unsafe {
                        tess_opcert_issue(
                            cold_s.0,
                            1,
                            ptr::null(),
                            kes_pk.as_ptr(),
                            0,
                            0,
                            oc.as_mut_ptr(),
                            oc.len(),
                            &mut m,
                        )
                    };
                    assert_eq!(rc, TESS_OK);
                    oc.truncate(m);
                    (lo, proof, oc)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    // iVRF evaluation is deterministic; an opcert only has to verify.
    assert!(answers
        .iter()
        .all(|a| a.0 == answers[0].0 && a.1 == answers[0].1));
    for (_, _, oc) in &answers {
        assert_eq!(
            unsafe { tess_opcert_verify(vk.as_ptr(), oc.as_ptr(), oc.len()) },
            TESS_OK
        );
    }
    unsafe { tess_ivrf_free(ivrf) };
    unsafe { tess_cold_free(cold) };
}
