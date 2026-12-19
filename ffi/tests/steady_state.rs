//! Issue #234: the steady-state C ABI hash-KES signing time on alien — the
//! first signature of a period (which builds and caches the period's
//! 129,600-leaf bottom tree, `src/hashkes.rs` `ensure_bottom`) versus each
//! subsequent signature in the same period, plus the period-boundary legs
//! (`tess_hkes_evolve_to` + the next period's rebuild).
//!
//! Steady state is defined from the code, not assumed: the bottom tree is
//! built once per period and held in memory inside the key handle; every
//! later sign in the same period is a period-secret derivation + one WOTS+
//! signature + a merkle path — no rebuild. `evolve`/`evolve_to` drops the
//! cached tree (`bottom = None`), so the next sign after a boundary rebuilds
//! it. The checkpoint (`HashKesState`) carries only period + last_signed —
//! no tree.
//!
//! Every observed time is printed (run with `--nocapture`); the recorded
//! numbers live in `bench/results/ffi-steady-state.md`. Research prototype,
//! not audited, not for production; no node-integration claim. No ABI or
//! `src/` behaviour change.

use std::ptr;
use std::time::Instant;

use tesseract::params::Params;
use tesseract_ffi::*;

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

/// One key, mainnet parameters. Period 0: the first signature builds the
/// bottom tree (printed, same scope as the #226/#232 records; key generation
/// is outside every timer), then 128 steady-state signatures at strictly
/// increasing offsets 1..128 (the one-time-key rule), same fixed message,
/// buffers reused so the timed region is the call, not an allocation.
/// Then the period boundary: `tess_hkes_evolve_to` (timed), the period-1
/// first signature (the rebuild, printed), and 8 steady-state signatures at
/// offsets 1..8. Untimed sanity: a spent slot is refused (TESS_ERR_REUSE)
/// and the last signature verifies through the ABI; the checkpoint contents
/// are decoded and printed (period + last_signed, no tree).
#[test]
fn steady_state_mainnet() {
    let p = Params::cardano_mainnet_like();
    let (mp, spp) = (p.max_kes_periods, p.slots_per_kes_period);
    assert_eq!((mp, spp), (64, 129_600));
    // Repeat counts checkpointed on issue #234 before the run.
    let steady: usize = 128;
    let boundary_steady: usize = 8;
    let seed = [0x34u8; 32];
    let msg = b"steady-state bench: first + subsequent signatures, mainnet params";
    let len = tess_hkes_sig_len(mp, spp);
    assert_eq!(len, 1516);
    let mut k = ptr::null_mut();
    unsafe {
        assert_eq!(tess_hkes_generate(seed.as_ptr(), mp, spp, &mut k), TESS_OK);
        let mut pk = [0u8; 32];
        assert_eq!(tess_hkes_public_key(k, pk.as_mut_ptr()), TESS_OK);

        let mut sig = vec![0u8; len];
        let mut st = [0u8; TESS_HKES_STATE_LEN];
        let mut n = 0usize;
        let mut steady_us: Vec<f64> = Vec::new();

        assert_eq!(tess_hkes_period(k), 0);

        // Period 0, first signature: builds the 129,600-leaf bottom tree.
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
        let first_s = t.elapsed().as_secs_f64();
        eprintln!(
            "period 0 first signature offset 0 (bottom-tree build, 129,600 leaves): {:.2} s",
            first_s
        );

        // Steady state: the cached tree makes each call a derivation + one
        // WOTS+ signature + a merkle path — no rebuild.
        for i in 1..=steady {
            let t = Instant::now();
            let rc = tess_hkes_sign(
                k,
                i as u64,
                msg.as_ptr(),
                msg.len(),
                sig.as_mut_ptr(),
                len,
                &mut n,
                st.as_mut_ptr(),
            );
            let d = t.elapsed().as_secs_f64() * 1e6;
            assert_eq!(rc, TESS_OK, "steady offset {i}");
            steady_us.push(d);
            eprintln!("steady {:03} offset {:03}: {:9.1} us", i, i, d);
        }
        let (smin, smed, smean, smax) = stats(&steady_us);
        eprintln!(
            "period 0 steady summary: {} calls, offsets 1..{}; \
             min/median/mean/max = {:.1}/{:.1}/{:.1}/{:.1} us",
            steady, steady, smin, smed, smean, smax
        );

        // Period boundary: evolve_to drops the cached bottom tree.
        let t = Instant::now();
        assert_eq!(tess_hkes_evolve_to(k, 1), TESS_OK);
        let evolve_us = t.elapsed().as_secs_f64() * 1e6;
        eprintln!("tess_hkes_evolve_to(1): {:.1} us", evolve_us);
        assert_eq!(tess_hkes_period(k), 1);

        // Period 1, first signature: the rebuild.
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
        let rebuild_s = t.elapsed().as_secs_f64();
        eprintln!(
            "period 1 first signature offset 0 (bottom-tree rebuild): {:.2} s",
            rebuild_s
        );

        // Steady state re-established in period 1.
        let mut boundary_us: Vec<f64> = Vec::new();
        for i in 1..=boundary_steady {
            let t = Instant::now();
            let rc = tess_hkes_sign(
                k,
                i as u64,
                msg.as_ptr(),
                msg.len(),
                sig.as_mut_ptr(),
                len,
                &mut n,
                st.as_mut_ptr(),
            );
            let d = t.elapsed().as_secs_f64() * 1e6;
            assert_eq!(rc, TESS_OK, "boundary steady offset {i}");
            boundary_us.push(d);
            eprintln!("boundary steady {:02} offset {:02}: {:9.1} us", i, i, d);
        }
        let (bmin, bmed, bmean, bmax) = stats(&boundary_us);
        eprintln!(
            "period 1 steady summary: {} calls, offsets 1..{}; \
             min/median/mean/max = {:.1}/{:.1}/{:.1}/{:.1} us",
            boundary_steady, boundary_steady, bmin, bmed, bmean, bmax
        );

        // Untimed sanity: a spent slot is refused (one-time-key rule).
        assert_eq!(
            tess_hkes_sign(
                k,
                5,
                msg.as_ptr(),
                msg.len(),
                sig.as_mut_ptr(),
                len,
                &mut n,
                st.as_mut_ptr(),
            ),
            TESS_ERR_REUSE
        );
        eprintln!("spent-slot refusal: offset 5 in period 1 -> TESS_ERR_REUSE");

        // The last signature (period 1, offset 8) verifies through the ABI.
        assert_eq!(n, len);
        assert_eq!(
            tess_hkes_verify(
                pk.as_ptr(),
                mp,
                spp,
                1,
                boundary_steady as u64,
                msg.as_ptr(),
                msg.len(),
                sig.as_ptr(),
                n,
            ),
            TESS_OK
        );
        eprintln!(
            "last signature (period 1 offset {}) verifies through the ABI",
            boundary_steady
        );

        // Checkpoint contents: period + last_signed only, no tree.
        let mut cst = [0u8; TESS_HKES_STATE_LEN];
        assert_eq!(tess_hkes_checkpoint(k, cst.as_mut_ptr()), TESS_OK);
        let cperiod = u32::from_le_bytes(cst[..4].try_into().unwrap());
        let ctag = cst[4];
        let coffset = u64::from_le_bytes(cst[5..13].try_into().unwrap());
        assert_eq!((cperiod, ctag, coffset), (1, 1, boundary_steady as u64));
        eprintln!(
            "checkpoint: period {} last_signed {} (no tree in the checkpoint)",
            cperiod, coffset
        );
        tess_hkes_free(k);
    }
}
