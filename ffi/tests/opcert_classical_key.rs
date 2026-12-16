//! `tess_opcert_issue` must refuse a classical key that fails the strict
//! header verifier's necessary key conditions, before the cold key signs
//! it. Verification
//! remains signature-only for hand-made certificates.

use std::ptr;

use tesseract::block::ColdKey;
use tesseract::ledger::Ledger;
use tesseract::params::Params;
use tesseract::wire;
use tesseract_ffi::*;

#[test]
fn opcert_issue_refuses_undecodable_and_weak_classical_keys() {
    let seed = [0xa6u8; 32];
    let kes = [0xc3u8; 32];
    let mut key = ptr::null_mut();
    assert_eq!(
        unsafe { tess_cold_generate(seed.as_ptr(), &mut key) },
        TESS_OK
    );
    let mut vk = [0u8; TESS_COLD_VK_LEN];
    assert_eq!(unsafe { tess_cold_vk(key, vk.as_mut_ptr()) }, TESS_OK);

    let issue =
        |scheme_id: u8, hot: Option<&[u8; 32]>, out: &mut [u8], cap: usize, n: &mut usize| unsafe {
            tess_opcert_issue(
                key,
                scheme_id,
                hot.map_or(ptr::null(), |h| h.as_ptr()),
                kes.as_ptr(),
                7,
                0,
                out.as_mut_ptr(),
                cap,
                n,
            )
        };

    // [2; 32] does not decompress as an Edwards point. [0; 32] and the
    // identity encoding do, but both are small-order keys, which strict
    // Ed25519 verification rejects for every signature.
    let mut identity = [0u8; 32];
    identity[0] = 1;
    for scheme_id in [0x01, 0x02, 0x04, 0x06] {
        for (name, hot) in [
            ("undecodable", [2u8; 32]),
            ("weak", [0u8; 32]),
            ("identity", identity),
        ] {
            let mut out = vec![0xe7u8; tess_opcert_len(1)];
            let mut n = 0xdeadusize;
            let cap = out.len();
            assert_eq!(
                issue(scheme_id, Some(&hot), &mut out, cap, &mut n),
                TESS_ERR_PARAM,
                "scheme {scheme_id:#04x}, {name}"
            );
            assert!(out.iter().all(|&b| b == 0xe7), "scheme {scheme_id:#04x}");
            assert_eq!(n, 0xdead, "scheme {scheme_id:#04x}");
        }
    }

    // A bad key is a parameter error even when the buffer is also too small.
    let mut out = vec![0xe7u8; tess_opcert_len(1)];
    let mut n = 0xdeadusize;
    assert_eq!(
        issue(0x02, Some(&[2; 32]), &mut out, 0, &mut n),
        TESS_ERR_PARAM
    );
    assert_eq!(n, 0xdead);

    // [3; 32] decompresses to a non-weak point. It still issues, verifies,
    // and registers; the PQ-only form is unchanged.
    let mut ledger = Ledger::new(Params::small(), [3; 32]);
    let pool = ledger.register_pool(vk.to_vec(), 100, None).unwrap();
    for (scheme_id, hot) in [(0x02, Some([3u8; 32])), (0x03, None)] {
        let mut out = vec![0u8; tess_opcert_len(u8::from(hot.is_some()))];
        let mut n = 0usize;
        let cap = out.len();
        assert_eq!(
            issue(scheme_id, hot.as_ref(), &mut out, cap, &mut n),
            TESS_OK,
            "scheme {scheme_id:#04x}"
        );
        assert_eq!(
            unsafe { tess_opcert_verify(vk.as_ptr(), out.as_ptr(), n) },
            TESS_OK
        );
        let oc = wire::decode_opcert(&out[..n]).unwrap();
        assert_eq!(ledger.register_opcert(&pool, oc, None), Ok(()));
    }

    // Verify is still signature-only: the direct Rust minter can make an
    // adversarial certificate issue now refuses, and its cold signature
    // still verifies through the ABI.
    let direct = ColdKey::from_seed(&seed);
    let mine = direct.issue_opcert(0x02, Some([2; 32]), kes, 8, 0);
    let mut bytes = Vec::new();
    mine.encode(&mut bytes).unwrap();
    assert_eq!(
        unsafe { tess_opcert_verify(vk.as_ptr(), bytes.as_ptr(), bytes.len()) },
        TESS_OK
    );

    unsafe { tess_cold_free(key) };
}
