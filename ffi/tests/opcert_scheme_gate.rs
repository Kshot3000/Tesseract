//! `tess_opcert_issue` must not sign a certificate the ledger will always
//! refuse: the scheme id has to be in the registry, and the classical hot
//! key has to be present exactly when that scheme requires it.
//!
//! The expected table below is spelled out here rather than read from the
//! registry, so a registry edit that is not meant to change the ABI's
//! behaviour fails this test instead of silently moving both sides.

use std::ptr;

use tesseract::ledger::Ledger;
use tesseract::params::Params;
use tesseract::wire;
use tesseract_ffi::*;

/// Registered scheme ids and whether each requires the classical hot key:
/// 0x01 classical, 0x02/0x04/0x06 hybrid, 0x03/0x05/0x07 PQ-only.
const REGISTERED: &[(u8, bool)] = &[
    (0x01, true),
    (0x02, true),
    (0x03, false),
    (0x04, true),
    (0x05, false),
    (0x06, true),
    (0x07, false),
];

#[test]
fn opcert_issue_refuses_unregistrable_scheme_and_credential_pairs() {
    let seed = [0xa5u8; 32];
    let hot = [3u8; 32]; // decompresses as a non-weak Ed25519 point
    let kes = [0xc3u8; 32];
    let mut key = ptr::null_mut();
    assert_eq!(
        unsafe { tess_cold_generate(seed.as_ptr(), &mut key) },
        TESS_OK
    );
    let mut vk = [0u8; TESS_COLD_VK_LEN];
    assert_eq!(unsafe { tess_cold_vk(key, vk.as_mut_ptr()) }, TESS_OK);

    let issue = |scheme_id: u8, classical: bool, out: &mut [u8], cap: usize, n: &mut usize| unsafe {
        tess_opcert_issue(
            key,
            scheme_id,
            if classical { hot.as_ptr() } else { ptr::null() },
            kes.as_ptr(),
            1,
            0,
            out.as_mut_ptr(),
            cap,
            n,
        )
    };

    // Every id / credential pair the ledger refuses -- unknown ids with
    // either presence, and registered ids with the wrong one -- is a
    // parameter error before signing, with the outputs untouched.
    for scheme_id in 0..=u8::MAX {
        for classical in [false, true] {
            if REGISTERED.contains(&(scheme_id, classical)) {
                continue;
            }
            let mut out = vec![0xe7u8; tess_opcert_len(1)];
            let mut n = 0xdeadusize;
            let cap = out.len();
            assert_eq!(
                issue(scheme_id, classical, &mut out, cap, &mut n),
                TESS_ERR_PARAM,
                "scheme {scheme_id:#04x}, classical {classical}"
            );
            assert!(out.iter().all(|&b| b == 0xe7), "scheme {scheme_id:#04x}");
            assert_eq!(n, 0xdead, "scheme {scheme_id:#04x}");
        }
    }

    // A bad pair is a parameter error even when the buffer is also too
    // small; a registrable pair with a short buffer still says BUFFER.
    let mut out = vec![0xe7u8; tess_opcert_len(1)];
    let mut n = 0xdeadusize;
    assert_eq!(issue(0x77, true, &mut out, 0, &mut n), TESS_ERR_PARAM);
    assert_eq!(n, 0xdead);
    assert_eq!(
        issue(0x03, false, &mut out, tess_opcert_len(0) - 1, &mut n),
        TESS_ERR_BUFFER
    );
    assert_eq!(n, 0xdead);

    // Controls: every registered pair still issues, verifies, and is
    // accepted by the ledger's own registration.
    let mut ledger = Ledger::new(Params::small(), [3; 32]);
    let pool = ledger.register_pool(vk.to_vec(), 100, None).unwrap();
    for &(scheme_id, classical) in REGISTERED {
        let mut out = vec![0u8; tess_opcert_len(u8::from(classical))];
        let mut n = 0usize;
        let cap = out.len();
        assert_eq!(
            issue(scheme_id, classical, &mut out, cap, &mut n),
            TESS_OK,
            "scheme {scheme_id:#04x}"
        );
        assert_eq!(n, cap, "scheme {scheme_id:#04x}");
        assert_eq!(
            unsafe { tess_opcert_verify(vk.as_ptr(), out.as_ptr(), n) },
            TESS_OK,
            "scheme {scheme_id:#04x}"
        );
        let oc = wire::decode_opcert(&out[..n]).unwrap();
        assert_eq!(oc.scheme_id, scheme_id);
        assert_eq!(oc.classical_vk, classical.then_some(hot));
        assert_eq!(ledger.register_opcert(&pool, oc, None), Ok(()));
    }

    unsafe { tess_cold_free(key) };
}
