//! The exports, called natively: the same calls a WebAssembly host makes,
//! on a simulated chain. (The WebAssembly build itself is checked by
//! `run-tests.sh`, in Node and Chromium.)

use tesseract::genesis::{simulate, Simulation};
use tesseract::params::Params;
use tesseract::wire;
use tesseract_wasm::*;

unsafe fn last_error(c: *const TwChain) -> String {
    let mut buf = vec![0u8; 256];
    let n = tw_last_error(c, buf.as_mut_ptr(), buf.len());
    String::from_utf8(buf[..n.min(256)].to_vec()).unwrap()
}

#[test]
fn chain_exports_follow_the_ledger() {
    let params = Params::small();
    let Simulation {
        genesis,
        blocks,
        mut state,
        ..
    } = simulate(&params, 3, 1, 50);
    let g = genesis.encode().unwrap();
    unsafe {
        let c = tw_chain_open(g.as_ptr(), g.len());
        assert!(!c.is_null());
        let mut tip = [0u8; 48];
        assert_eq!(tw_chain_tip(c, tip.as_mut_ptr()), TW_INVALID);
        for b in &blocks {
            let e = wire::encode_block(b);
            assert_eq!(tw_chain_apply(c, e.as_ptr(), e.len()), TW_OK);
        }
        assert_eq!(tw_chain_tip(c, tip.as_mut_ptr()), TW_OK);
        let (hash, block_no, slot) = state.tip().unwrap();
        assert_eq!(tip[..32], hash);
        assert_eq!(tip[32..40], block_no.to_le_bytes());
        assert_eq!(tip[40..], slot.to_le_bytes());
        let mut nonce = [0u8; 32];
        assert_eq!(tw_chain_nonce(c, 1, nonce.as_mut_ptr()), TW_OK);
        assert_eq!(nonce, state.nonce_for(1));
        assert_eq!(tw_chain_nonce(c, 2, nonce.as_mut_ptr()), TW_ERR_PARAM);

        // A replay is refused with a reason, a truncated block does not
        // decode, and neither moves the tip.
        let last = wire::encode_block(blocks.last().unwrap());
        assert_eq!(tw_chain_apply(c, last.as_ptr(), last.len()), TW_INVALID);
        assert!(
            last_error(c).starts_with("block refused"),
            "{}",
            last_error(c)
        );
        assert_eq!(
            tw_chain_apply(c, last.as_ptr(), last.len() - 1),
            TW_ERR_DECODE
        );
        let mut again = [0u8; 48];
        tw_chain_tip(c, again.as_mut_ptr());
        assert_eq!(again, tip);
        assert_eq!(tw_chain_apply(c, std::ptr::null(), 5), TW_ERR_NULL);
        tw_chain_close(c);

        // A genesis that does not decode: null, with a reason.
        assert!(tw_chain_open(g.as_ptr(), g.len() - 1).is_null());
        assert!(last_error(std::ptr::null()).contains("does not decode"));
        assert!(tw_chain_open(std::ptr::null(), 1).is_null());
    }
}

#[test]
fn alloc_and_free_round_trip() {
    let p = tw_alloc(100);
    assert!(!p.is_null());
    unsafe {
        // Zeroed, as the JavaScript wrapper documents its outputs.
        assert!(std::slice::from_raw_parts(p, 100).iter().all(|&b| b == 0));
        p.write_bytes(7, 100);
        tw_free(p, 100);
    }
    assert!(tw_alloc(0).is_null());
    // A caller-chosen length the allocator cannot satisfy is null, not a
    // panic/abort (issue #278): `vec![0u8; len]` panicked with capacity
    // overflow above isize::MAX, and an extern "C" panic cannot unwind.
    assert!(tw_alloc(usize::MAX).is_null());
    assert!(tw_alloc(isize::MAX as usize + 1).is_null());
    // The instance/process is still usable after the refusal.
    let p = tw_alloc(16);
    assert!(!p.is_null());
    unsafe { tw_free(p, 16) };
    assert_eq!(tw_abi_version(), 1);
}

#[test]
fn every_live_chain_refusal_sets_its_own_error() {
    // Issue #405: five refusals on a live handle used to leave the error
    // empty on a fresh chain, or stale from an earlier refusal.
    let params = Params::small();
    let Simulation {
        genesis, blocks, ..
    } = simulate(&params, 3, 1, 50);
    let g = genesis.encode().unwrap();
    unsafe {
        let c = tw_chain_open(g.as_ptr(), g.len());
        assert!(!c.is_null());
        assert_eq!(last_error(c), "");
        let mut out = [0u8; 48];

        // Each message differs from the one before it, so exact equality
        // pins both the fresh-chain and stale-replacement cases.
        assert_eq!(tw_chain_tip(c, out.as_mut_ptr()), TW_INVALID);
        assert_eq!(last_error(c), "no block applied yet");
        assert_eq!(tw_chain_tip(c, std::ptr::null_mut()), TW_ERR_NULL);
        assert_eq!(last_error(c), "null tip output");
        assert_eq!(tw_chain_nonce(c, 99, out.as_mut_ptr()), TW_ERR_PARAM);
        assert_eq!(last_error(c), "epoch 99 is more than one past tip epoch 0");
        assert_eq!(tw_chain_nonce(c, 0, std::ptr::null_mut()), TW_ERR_NULL);
        assert_eq!(last_error(c), "null nonce output");
        assert_eq!(tw_chain_apply(c, std::ptr::null(), 5), TW_ERR_NULL);
        assert_eq!(last_error(c), "null block");

        // Errno-style reads: a successful nonce or tip does not erase the
        // reason a host may still be about to read. A successful apply
        // does clear it, as it always has.
        assert_eq!(tw_chain_nonce(c, 0, out.as_mut_ptr()), TW_OK);
        assert_eq!(last_error(c), "null block");
        for b in &blocks {
            let e = wire::encode_block(b);
            assert_eq!(tw_chain_apply(c, e.as_ptr(), e.len()), TW_OK);
        }
        assert_eq!(last_error(c), "");
        let bad = [1u8, 2, 3];
        assert_eq!(tw_chain_apply(c, bad.as_ptr(), bad.len()), TW_ERR_DECODE);
        let decode_error = last_error(c);
        assert!(decode_error.starts_with("block does not decode:"));
        assert_eq!(tw_chain_tip(c, out.as_mut_ptr()), TW_OK);
        assert_eq!(last_error(c), decode_error);

        // Documented exceptions: no handle, or a standalone primitive,
        // means a return code only; neither rewrites this chain's error.
        assert_eq!(
            tw_chain_apply(std::ptr::null_mut(), out.as_ptr(), 1),
            TW_ERR_NULL
        );
        assert_eq!(
            tw_chain_tip(std::ptr::null(), out.as_mut_ptr()),
            TW_ERR_NULL
        );
        assert_eq!(
            tw_chain_nonce(std::ptr::null(), 0, out.as_mut_ptr()),
            TW_ERR_NULL
        );
        let pk = [0u8; 32];
        assert_eq!(
            tw_hkes_verify(pk.as_ptr(), 0, 1, 0, 0, pk.as_ptr(), 0, pk.as_ptr(), 0),
            TW_ERR_PARAM
        );
        assert_eq!(last_error(c), decode_error);
        tw_chain_close(c);
    }
}
