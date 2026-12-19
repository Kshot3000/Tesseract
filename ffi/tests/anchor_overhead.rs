//! Issue #232: the overhead of the anchored signing path over the plain
//! path through the C ABI, at Cardano's mainnet KES parameters, with the
//! crate's reference in-memory monotonic anchor as the reserve callback.
//!
//! Every observed time is printed (run with `--nocapture`); the recorded
//! numbers live in `bench/results/ffi-anchor-overhead.md`. The callback is
//! the signer's own in-memory reference anchor: it models the protocol,
//! not a production TPM/HSM/witness anchor, and proves no durability or
//! separation (`src/anchor.rs`). Research prototype, not audited, not for
//! production; no node-integration claim.

use std::ffi::c_void;
use std::ptr;
use std::time::Instant;

use tesseract::anchor::{HighWater, InMemoryMonotonicAnchor, MonotonicAnchor};
use tesseract::params::Params;
use tesseract_ffi::*;

/// The ABI's reservation callback over the crate's reference anchor; the
/// same bridge `tests/abi.rs` uses for the rollback scenario.
unsafe extern "C" fn reserve_mem(ctx: *mut c_void, pk: *const u8, period: u32, offset: u64) -> i32 {
    let a = &*(ctx as *const InMemoryMonotonicAnchor);
    let pk = *(pk as *const [u8; 32]);
    match a.reserve(&pk, HighWater { period, offset }) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

/// min / median / mean / max of the observed call times, in microseconds.
fn stats(us: &[f64]) -> (f64, f64, f64, f64) {
    let mut sorted = us.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = sorted.len();
    let median = if n % 2 == 0 {
        (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
    } else {
        sorted[n / 2]
    };
    let mean = sorted.iter().sum::<f64>() / n as f64;
    (sorted[0], median, mean, sorted[n - 1])
}

/// One key, one period, one bottom tree. A matched pair signs the same
/// message at two consecutive offsets: plain at the odd one, anchored at
/// the next even one. Identical positions on one key would re-sign a spent
/// slot (the one-time-key rule), so a pair differs by one slot; the WOTS+
/// work per slot does not depend on the offset. Offsets are strictly
/// increasing throughout, so neither the key's reuse check nor the
/// monotonic anchor refuses a call. Key generation is outside every timer,
/// the same scope as the #226 record; the signature and checkpoint buffers
/// are reused across calls, so a timed region is the call, not an
/// allocation.
#[test]
fn anchor_reserve_overhead_mainnet() {
    let p = Params::cardano_mainnet_like();
    let (mp, spp) = (p.max_kes_periods, p.slots_per_kes_period);
    assert_eq!((mp, spp), (64, 129_600));
    // Repeat count checkpointed on issue #232 before the run.
    let reps: usize = 64;
    let seed = [0x23u8; 32];
    let msg = b"anchor-overhead bench: matched calls, mainnet params";
    let len = tess_hkes_sig_len(mp, spp);
    assert_eq!(len, 1516);
    let mut k = ptr::null_mut();
    let mut plain_us: Vec<f64> = Vec::new();
    let mut anchored_us: Vec<f64> = Vec::new();
    unsafe {
        assert_eq!(tess_hkes_generate(seed.as_ptr(), mp, spp, &mut k), TESS_OK);
        let mut pk = [0u8; 32];
        assert_eq!(tess_hkes_public_key(k, pk.as_mut_ptr()), TESS_OK);
        let anchor = InMemoryMonotonicAnchor::new(pk);

        let mut sig = vec![0u8; len];
        let mut st = [0u8; TESS_HKES_STATE_LEN];
        let mut n = 0usize;

        // Warm-up: the first signature of the period builds the 129,600-leaf
        // bottom tree (sequential build). Printed, same scope as #226.
        let t = Instant::now();
        assert_eq!(
            tess_hkes_sign(
                k,
                0,
                msg.as_ptr(),
                msg.len(),
                sig.as_mut_ptr(),
                len,
                &mut n,
                st.as_mut_ptr(),
            ),
            TESS_OK
        );
        eprintln!(
            "warmup plain offset 0 (bottom-tree build, 129,600 leaves): {:.2} s",
            t.elapsed().as_secs_f64()
        );

        for i in 0..reps {
            let (po, ao) = (1 + 2 * i as u64, 2 + 2 * i as u64);

            let t = Instant::now();
            let rc = tess_hkes_sign(
                k,
                po,
                msg.as_ptr(),
                msg.len(),
                sig.as_mut_ptr(),
                len,
                &mut n,
                st.as_mut_ptr(),
            );
            let d = t.elapsed().as_secs_f64() * 1e6;
            assert_eq!(rc, TESS_OK, "plain offset {po}");
            plain_us.push(d);
            eprintln!("pair {:03} plain    offset {:03}: {:9.1} us", i + 1, po, d);

            let t = Instant::now();
            let rc = tess_hkes_sign_anchored(
                k,
                Some(reserve_mem),
                &anchor as *const _ as *mut c_void,
                ao,
                msg.as_ptr(),
                msg.len(),
                sig.as_mut_ptr(),
                len,
                &mut n,
                st.as_mut_ptr(),
            );
            let d = t.elapsed().as_secs_f64() * 1e6;
            assert_eq!(rc, TESS_OK, "anchored offset {ao}");
            anchored_us.push(d);
            eprintln!("pair {:03} anchored offset {:03}: {:9.1} us", i + 1, ao, d);
        }

        // The period-anchor call with the bottom tree already built: the leg
        // the #226 record asserted to take under 1.0 s without printing it.
        let mut anchor_buf = vec![0u8; tess_hkes_anchor_len(mp)];
        let mut an = 0usize;
        let t = Instant::now();
        assert_eq!(
            tess_hkes_anchor(k, anchor_buf.as_mut_ptr(), anchor_buf.len(), &mut an),
            TESS_OK
        );
        let anchor_s = t.elapsed().as_secs_f64();
        assert!(anchor_s < 1.0, "the anchor reuses the built tree");
        eprintln!(
            "tess_hkes_anchor (bottom tree already built): {:.3} s",
            anchor_s
        );

        // Sanity, untimed: the last anchored signature (offset 2*reps)
        // verifies through the ABI. The checkpoint state returned by the
        // calls is not persisted here; a deployment must persist it
        // write-ahead before releasing a signature.
        assert_eq!(n, len);
        assert_eq!(
            tess_hkes_verify(
                pk.as_ptr(),
                mp,
                spp,
                0,
                2 * reps as u64,
                msg.as_ptr(),
                msg.len(),
                sig.as_ptr(),
                n,
            ),
            TESS_OK
        );
        // Proof the callback path actually ran: every anchored reserve
        // advanced the reference anchor's mark, ending at the last offset.
        let hw = anchor.high_water(&pk).expect("anchor queried its key");
        assert_eq!(
            hw,
            Some(HighWater {
                period: 0,
                offset: 2 * reps as u64
            })
        );
        eprintln!(
            "anchor high-water after {} anchored reserves: period {} offset {}",
            reps,
            hw.unwrap().period,
            hw.unwrap().offset
        );
        tess_hkes_free(k);
    }

    let (pmin, pmed, pmean, pmax) = stats(&plain_us);
    let (amin, amed, amean, amax) = stats(&anchored_us);
    eprintln!(
        "summary: {} matched pairs (reps={reps}); \
         plain min/median/mean/max = {:.1}/{:.1}/{:.1}/{:.1} us; \
         anchored min/median/mean/max = {:.1}/{:.1}/{:.1}/{:.1} us; \
         median delta = {:+.1} us",
        reps,
        pmin,
        pmed,
        pmean,
        pmax,
        amin,
        amed,
        amean,
        amax,
        amed - pmed
    );
}
