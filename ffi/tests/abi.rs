//! The C ABI against the Tesseract crate itself: the same seeds give the
//! same keys, signatures and outputs. Plus a drift check of
//! `include/tesseract.h` against `src/lib.rs`, and the signature length at
//! Cardano's mainnet KES parameters.

use std::collections::BTreeSet;
use std::ptr;

use tesseract::block::ColdKey;
use tesseract::hashkes::{HashKesSecret, HashKesState};
use tesseract::ivrf::IvrfKey;
use tesseract::leader;
use tesseract::params::Params;
use tesseract::wire;
use tesseract_ffi::*;

#[test]
fn hash_kes_matches_the_crate() {
    let seed = [0x5au8; 32];
    let (mp, spp) = (16u32, 100u64);
    let mut k = ptr::null_mut();
    assert_eq!(
        unsafe { tess_hkes_generate(seed.as_ptr(), mp, spp, &mut k) },
        TESS_OK
    );
    let mut direct = HashKesSecret::generate(&seed, mp, spp);
    let mut pk = [0u8; 32];
    assert_eq!(unsafe { tess_hkes_public_key(k, pk.as_mut_ptr()) }, TESS_OK);
    assert_eq!(pk, direct.public_key());

    for (period, offset) in [(0u32, 0u64), (0, 99), (3, 7), (15, 50)] {
        assert_eq!(unsafe { tess_hkes_evolve_to(k, period) }, TESS_OK);
        assert!(direct.evolve_to(period));
        let msg = format!("block at {period}/{offset}");
        let mut sig = vec![0u8; tess_hkes_sig_len(mp, spp)];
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
        assert_eq!(rc, TESS_OK);
        let mut want = Vec::new();
        direct
            .sign(offset, msg.as_bytes())
            .unwrap()
            .encode(&mut want)
            .unwrap();
        assert_eq!(&sig[..n], &want[..], "period {period} offset {offset}");
        assert_eq!(st, direct.checkpoint().encode());
        // the wire decoder reads back exactly what was written
        let back = wire::decode_hash_kes_signature(&sig[..n], mp, spp).unwrap();
        let mut again = Vec::new();
        back.encode(&mut again).unwrap();
        assert_eq!(again, want);
    }
    unsafe { tess_hkes_free(k) };
}

#[test]
fn ivrf_and_leader_match_the_crate() {
    let seed = [0x6bu8; 32];
    let (epoch, slots) = (3u64, 1000u64);
    let nonce = [0x7cu8; 32];
    let mut k = ptr::null_mut();
    assert_eq!(
        unsafe { tess_ivrf_generate(seed.as_ptr(), epoch, slots, &mut k) },
        TESS_OK
    );
    let direct = IvrfKey::generate(&seed, epoch, slots);
    let mut c = [0u8; 32];
    assert_eq!(unsafe { tess_ivrf_commitment(k, c.as_mut_ptr()) }, TESS_OK);
    assert_eq!(c, direct.commitment());
    let ln = leader::neg_ln_one_minus(1, 20);
    let mut proof = vec![0u8; tess_ivrf_proof_len(slots)];
    for i in (0..slots).step_by(7) {
        let (mut lo, mut no, mut n) = ([0u8; 32], [0u8; 32], 0usize);
        let rc = unsafe {
            tess_ivrf_eval(
                k,
                i,
                nonce.as_ptr(),
                lo.as_mut_ptr(),
                no.as_mut_ptr(),
                proof.as_mut_ptr(),
                proof.len(),
                &mut n,
            )
        };
        assert_eq!(rc, TESS_OK);
        let (o, p) = direct.eval(i, &nonce);
        assert_eq!((lo, no), (o.leader, o.nonce));
        assert_eq!(&proof[..n], &wire::encode_ivrf_proof(&p).unwrap()[..]);
        assert_eq!(wire::decode_ivrf_proof(&proof[..n], slots).unwrap(), p);
        for (stake, total) in [(1u64, 1u64), (1, 3), (7, 1000)] {
            let mut is = 9u8;
            let rc = unsafe { tess_leader_check(lo.as_ptr(), 1, 20, stake, total, &mut is) };
            assert_eq!(rc, TESS_OK);
            assert_eq!(is == 1, leader::is_leader_exact(&lo, &ln, stake, total));
        }
    }
    unsafe { tess_ivrf_free(k) };
}

#[test]
fn opcerts_from_the_abi_verify_in_the_crate() {
    let seed = [0x8du8; 32];
    let mut k = ptr::null_mut();
    assert_eq!(
        unsafe { tess_cold_generate(seed.as_ptr(), &mut k) },
        TESS_OK
    );
    let direct = ColdKey::from_seed(&seed);
    let mut vk = [0u8; TESS_COLD_VK_LEN];
    assert_eq!(unsafe { tess_cold_vk(k, vk.as_mut_ptr()) }, TESS_OK);
    assert_eq!(&vk[..], &direct.vk[..]);
    let kes = [0x9eu8; 32];
    let hot = [3u8; 32]; // decompresses as a non-weak Ed25519 point
    let mut out = vec![0u8; tess_opcert_len(1)];
    let mut n = 0usize;
    let rc = unsafe {
        tess_opcert_issue(
            k,
            4,
            hot.as_ptr(),
            kes.as_ptr(),
            2,
            11,
            out.as_mut_ptr(),
            out.len(),
            &mut n,
        )
    };
    assert_eq!(rc, TESS_OK);
    let oc = wire::decode_opcert(&out[..n]).unwrap();
    assert!(oc.verify(&direct.vk));
    assert_eq!(
        (oc.scheme_id, oc.kes_pk, oc.counter, oc.start_period),
        (4, kes, 2, 11)
    );
    assert_eq!(oc.classical_vk, Some(hot));
    // and the crate's own certificate verifies through the ABI, even a
    // hand-made pair issue now refuses: verify is signature-only
    let mine = direct.issue_opcert(4, None, kes, 3, 12);
    let mut bytes = Vec::new();
    mine.encode(&mut bytes).unwrap();
    assert_eq!(
        unsafe { tess_opcert_verify(vk.as_ptr(), bytes.as_ptr(), bytes.len()) },
        TESS_OK
    );
    unsafe { tess_cold_free(k) };
}

#[test]
fn null_pointers_are_refused() {
    let seed = [1u8; 32];
    let mut k = ptr::null_mut();
    unsafe {
        assert_eq!(
            tess_hkes_generate(seed.as_ptr(), 4, 4, ptr::null_mut()),
            TESS_ERR_NULL
        );
        assert_eq!(
            tess_hkes_public_key(ptr::null(), ptr::null_mut()),
            TESS_ERR_NULL
        );
        assert_eq!(tess_hkes_evolve_to(ptr::null_mut(), 1), TESS_ERR_NULL);
        assert_eq!(
            tess_ivrf_generate(ptr::null(), 0, 4, ptr::null_mut()),
            TESS_ERR_NULL
        );
        assert_eq!(
            tess_cold_generate(ptr::null(), ptr::null_mut()),
            TESS_ERR_NULL
        );
        assert_eq!(tess_hkes_generate(seed.as_ptr(), 4, 4, &mut k), TESS_OK);
        let mut st = [0u8; TESS_HKES_STATE_LEN];
        let mut n = 0usize;
        // msg null with a nonzero length
        assert_eq!(
            tess_hkes_sign(
                k,
                0,
                ptr::null(),
                3,
                [0u8; 1].as_mut_ptr(),
                1,
                &mut n,
                st.as_mut_ptr()
            ),
            TESS_ERR_NULL
        );
        tess_hkes_free(k);
    }
}

/// At Cardano's mainnet KES parameters (129,600 slots a period, 64
/// periods), a signature is the length the header code uses, and signing
/// works end to end through the ABI. The first signature in a period
/// builds the 129,600-leaf bottom tree, which is the slow part.
#[test]
fn mainnet_parameters_end_to_end() {
    let p = Params::cardano_mainnet_like();
    let (mp, spp) = (p.max_kes_periods, p.slots_per_kes_period);
    let len = tess_hkes_sig_len(mp, spp);
    assert_eq!(len, 1292 + 16 * (17 - 6) + 16 * (6 - 3));
    let seed = [0x42u8; 32];
    let mut k = ptr::null_mut();
    unsafe {
        assert_eq!(tess_hkes_generate(seed.as_ptr(), mp, spp, &mut k), TESS_OK);
        let mut pk = [0u8; 32];
        tess_hkes_public_key(k, pk.as_mut_ptr());
        let msg = b"mainnet-sized header body";
        let mut sig = vec![0u8; len];
        let (mut n, mut st) = (0usize, [0u8; TESS_HKES_STATE_LEN]);
        let t = std::time::Instant::now();
        let rc = tess_hkes_sign(
            k,
            spp - 1,
            msg.as_ptr(),
            msg.len(),
            sig.as_mut_ptr(),
            len,
            &mut n,
            st.as_mut_ptr(),
        );
        eprintln!(
            "first mainnet-size signature through the ABI: {:.1} s",
            t.elapsed().as_secs_f64()
        );
        assert_eq!(rc, TESS_OK);
        assert_eq!(n, len);
        let rc = tess_hkes_verify(
            pk.as_ptr(),
            mp,
            spp,
            0,
            spp - 1,
            msg.as_ptr(),
            msg.len(),
            sig.as_ptr(),
            n,
        );
        assert_eq!(rc, TESS_OK);

        // Anchored: the header carries an 834-byte slot half, checked against
        // the period's anchor. The bottom tree is built, so this is fast.
        let sl = tess_hkes_slot_sig_len(spp);
        assert_eq!(sl, 834);
        let mut anchor = vec![0u8; tess_hkes_anchor_len(mp)];
        let mut an = 0usize;
        let t = std::time::Instant::now();
        assert_eq!(
            tess_hkes_anchor(k, anchor.as_mut_ptr(), anchor.len(), &mut an),
            TESS_OK
        );
        assert!(
            t.elapsed().as_secs_f64() < 1.0,
            "the anchor reuses the built tree"
        );
        let mut per = u32::MAX;
        let rc = tess_hkes_verify_anchor(pk.as_ptr(), mp, anchor.as_ptr(), an, &mut per);
        assert_eq!((rc, per), (TESS_OK, 0));
        let mut slot = vec![0u8; sl];
        let mut sn = 0usize;
        let rc = tess_hkes_slot_part(mp, spp, sig.as_ptr(), n, slot.as_mut_ptr(), sl, &mut sn);
        assert_eq!((rc, sn), (TESS_OK, 834));
        let rc = tess_hkes_verify_slot(
            anchor.as_ptr(),
            an,
            mp,
            spp,
            0,
            spp - 1,
            msg.as_ptr(),
            msg.len(),
            slot.as_ptr(),
            sn,
        );
        assert_eq!(rc, TESS_OK);
        tess_hkes_free(k);
    }
}

#[test]
fn anchors_match_the_crate() {
    let seed = [0x3cu8; 32];
    let (mp, spp) = (8u32, 32u64);
    let mut k = ptr::null_mut();
    unsafe {
        assert_eq!(tess_hkes_generate(seed.as_ptr(), mp, spp, &mut k), TESS_OK);
        let mut direct = HashKesSecret::generate(&seed, mp, spp);
        let mut buf = vec![0u8; tess_hkes_anchor_len(mp)];
        let mut n = 0usize;
        for period in [0u32, 2, 7] {
            // ahead of time
            assert_eq!(
                tess_hkes_anchor_at(k, period, buf.as_mut_ptr(), buf.len(), &mut n),
                TESS_OK
            );
            let mut want = Vec::new();
            direct.anchor_at(period).unwrap().encode(&mut want).unwrap();
            assert_eq!(&buf[..n], &want[..]);
            assert_eq!(
                wire::decode_period_anchor(&buf[..n], mp).unwrap(),
                direct.anchor_at(period).unwrap()
            );
            // and once the key is there
            assert_eq!(tess_hkes_evolve_to(k, period), TESS_OK);
            assert!(direct.evolve_to(period));
            assert_eq!(
                tess_hkes_anchor(k, buf.as_mut_ptr(), buf.len(), &mut n),
                TESS_OK
            );
            let mut now = Vec::new();
            direct.anchor().encode(&mut now).unwrap();
            assert_eq!(&buf[..n], &now[..]);
            assert_eq!(now, want);
            // the slot half from the ABI is the crate's slot half
            let msg = b"m";
            let mut sig = vec![0u8; tess_hkes_sig_len(mp, spp)];
            let (mut sn, mut st) = (0usize, [0u8; TESS_HKES_STATE_LEN]);
            let rc = tess_hkes_sign(
                k,
                9,
                msg.as_ptr(),
                1,
                sig.as_mut_ptr(),
                sig.len(),
                &mut sn,
                st.as_mut_ptr(),
            );
            assert_eq!(rc, TESS_OK);
            let mut slot = vec![0u8; tess_hkes_slot_sig_len(spp)];
            let mut ln = 0usize;
            let rc = tess_hkes_slot_part(
                mp,
                spp,
                sig.as_ptr(),
                sn,
                slot.as_mut_ptr(),
                slot.len(),
                &mut ln,
            );
            assert_eq!(rc, TESS_OK);
            let mut want_slot = Vec::new();
            direct
                .sign(9, msg)
                .unwrap()
                .slot_part()
                .encode(&mut want_slot)
                .unwrap();
            assert_eq!(&slot[..ln], &want_slot[..]);
            assert_eq!(
                wire::decode_slot_sig(&slot[..ln], spp)
                    .unwrap()
                    .encoded_len(),
                ln
            );
        }
        tess_hkes_free(k);
    }
}

fn header() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/include/tesseract.h")).unwrap()
}

#[test]
fn header_declares_exactly_the_exported_functions() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs")).unwrap();
    let mut exported = BTreeSet::new();
    let mut lines = src.lines();
    while let Some(l) = lines.next() {
        if l.trim() == "#[no_mangle]" {
            let decl = lines.next().unwrap();
            let name = decl.split("fn ").nth(1).unwrap().split('(').next().unwrap();
            exported.insert(name.to_string());
        }
    }
    let h = header();
    // every identifier "tess_..." directly followed by "(" is a function
    let mut declared = BTreeSet::new();
    for (i, _) in h.match_indices("tess_") {
        let ident: String = h[i..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if h[i + ident.len()..].starts_with('(') {
            declared.insert(ident);
        }
    }
    assert_eq!(exported, declared);
    assert_eq!(exported.len(), 36);
}

#[test]
fn header_constants_match() {
    let h = header();
    let define = |name: &str| -> String {
        let line = h
            .lines()
            .find(|l| l.starts_with(&format!("#define {name} ")))
            .unwrap_or_else(|| panic!("{name} missing"));
        line[format!("#define {name} ").len()..]
            .split("/*")
            .next()
            .unwrap()
            .trim()
            .to_string()
    };
    let num = |s: String| -> i128 {
        let s = s.trim_end_matches('u');
        if let Some(rest) = s
            .strip_prefix("(1ull << ")
            .or_else(|| s.strip_prefix("(1u << "))
        {
            1i128 << rest.trim_end_matches(')').parse::<u32>().unwrap()
        } else {
            s.parse().unwrap()
        }
    };
    for (name, v) in [
        ("TESS_OK", TESS_OK as i128),
        ("TESS_INVALID", TESS_INVALID as i128),
        ("TESS_ERR_NULL", TESS_ERR_NULL as i128),
        ("TESS_ERR_PARAM", TESS_ERR_PARAM as i128),
        ("TESS_ERR_REUSE", TESS_ERR_REUSE as i128),
        ("TESS_ERR_BUFFER", TESS_ERR_BUFFER as i128),
        ("TESS_ERR_DECODE", TESS_ERR_DECODE as i128),
        ("TESS_ERR_ANCHOR", TESS_ERR_ANCHOR as i128),
        ("TESS_ERR_PANIC", TESS_ERR_PANIC as i128),
        ("TESS_ABI_VERSION", TESS_ABI_VERSION as i128),
        ("TESS_HASH_LEN", TESS_HASH_LEN as i128),
        ("TESS_HKES_STATE_LEN", TESS_HKES_STATE_LEN as i128),
        ("TESS_COLD_VK_LEN", TESS_COLD_VK_LEN as i128),
        ("TESS_COLD_SIG_LEN", TESS_COLD_SIG_LEN as i128),
        (
            "TESS_HKES_MAX_SLOTS_PER_PERIOD",
            TESS_HKES_MAX_SLOTS_PER_PERIOD as i128,
        ),
        ("TESS_HKES_MAX_PERIODS", TESS_HKES_MAX_PERIODS as i128),
        ("TESS_IVRF_MAX_SLOTS", TESS_IVRF_MAX_SLOTS as i128),
    ] {
        assert_eq!(num(define(name)), v, "{name}");
    }
}

// ---- external monotonic anchor through the ABI (src/anchor.rs, issue #219)

use std::ffi::c_void;
use tesseract::anchor::{HighWater, InMemoryMonotonicAnchor, MonotonicAnchor};

/// The ABI's reservation callback over the crate's reference anchor.
unsafe extern "C" fn reserve_mem(ctx: *mut c_void, pk: *const u8, period: u32, offset: u64) -> i32 {
    let a = &*(ctx as *const InMemoryMonotonicAnchor);
    let pk = *(pk as *const [u8; 32]);
    match a.reserve(&pk, HighWater { period, offset }) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

struct Signed {
    rc: i32,
    state: [u8; TESS_HKES_STATE_LEN],
}

unsafe fn sign_anchored(
    k: *mut TessHkes,
    a: &InMemoryMonotonicAnchor,
    offset: u64,
    mp: u32,
    spp: u64,
) -> Signed {
    let mut sig = vec![0u8; tess_hkes_sig_len(mp, spp)];
    let (mut n, mut state) = (0usize, [0u8; TESS_HKES_STATE_LEN]);
    let rc = tess_hkes_sign_anchored(
        k,
        Some(reserve_mem),
        a as *const _ as *mut c_void,
        offset,
        b"h".as_ptr(),
        1,
        sig.as_mut_ptr(),
        sig.len(),
        &mut n,
        state.as_mut_ptr(),
    );
    Signed { rc, state }
}

unsafe fn restore_anchored(
    seed: &[u8; 32],
    mp: u32,
    spp: u64,
    state: &[u8; TESS_HKES_STATE_LEN],
    hw: Option<HighWater>,
) -> (i32, *mut TessHkes, [u8; TESS_HKES_STATE_LEN]) {
    let mut k = ptr::null_mut();
    let mut out = [0u8; TESS_HKES_STATE_LEN];
    let h = hw.unwrap_or(HighWater {
        period: 0,
        offset: 0,
    });
    let rc = tess_hkes_restore_anchored(
        seed.as_ptr(),
        mp,
        spp,
        state.as_ptr(),
        state.len(),
        u8::from(hw.is_some()),
        h.period,
        h.offset,
        &mut k,
        out.as_mut_ptr(),
    );
    (rc, k, out)
}

#[test]
fn monotonic_anchor_closes_the_image_rollback() {
    let seed = [0x2du8; 32];
    let (mp, spp) = (8u32, 64u64);
    unsafe {
        let mut k = ptr::null_mut();
        assert_eq!(tess_hkes_generate(seed.as_ptr(), mp, spp, &mut k), TESS_OK);
        let mut pk = [0u8; 32];
        tess_hkes_public_key(k, pk.as_mut_ptr());
        let anchor = InMemoryMonotonicAnchor::new(pk);
        let fresh = {
            let mut st = [0u8; TESS_HKES_STATE_LEN];
            tess_hkes_checkpoint(k, st.as_mut_ptr());
            st
        };

        // sign slots 3 and 5; the image is "backed up" after slot 3
        let s3 = sign_anchored(k, &anchor, 3, mp, spp);
        assert_eq!(s3.rc, TESS_OK);
        assert_eq!(sign_anchored(k, &anchor, 5, mp, spp).rc, TESS_OK);
        tess_hkes_free(k);
        let hw = anchor.high_water(&pk).unwrap();
        assert_eq!(
            hw,
            Some(HighWater {
                period: 0,
                offset: 5
            })
        );

        // Without the anchor, restoring the old image re-opens slot 4.
        let mut plain = ptr::null_mut();
        assert_eq!(
            tess_hkes_restore(
                seed.as_ptr(),
                mp,
                spp,
                s3.state.as_ptr(),
                s3.state.len(),
                &mut plain
            ),
            TESS_OK
        );
        // ...but anchored signing refuses it: the anchor already passed 4.
        assert_eq!(
            sign_anchored(plain, &anchor, 4, mp, spp).rc,
            TESS_ERR_ANCHOR
        );
        tess_hkes_free(plain);

        // Restoring under the anchor resumes at its mark.
        let (rc, k2, resumed) = restore_anchored(&seed, mp, spp, &s3.state, hw);
        assert_eq!(rc, TESS_OK);
        let mark = HashKesState {
            period: 0,
            last_signed: Some(5),
        }
        .encode();
        assert_eq!(resumed, mark);
        assert_eq!(sign_anchored(k2, &anchor, 4, mp, spp).rc, TESS_ERR_REUSE);
        assert_eq!(sign_anchored(k2, &anchor, 5, mp, spp).rc, TESS_ERR_REUSE);

        // An unavailable anchor releases nothing, and the slot stays usable.
        anchor.set_available(false);
        let before = {
            let mut st = [0u8; TESS_HKES_STATE_LEN];
            tess_hkes_checkpoint(k2, st.as_mut_ptr());
            st
        };
        assert_eq!(sign_anchored(k2, &anchor, 6, mp, spp).rc, TESS_ERR_ANCHOR);
        let after = {
            let mut st = [0u8; TESS_HKES_STATE_LEN];
            tess_hkes_checkpoint(k2, st.as_mut_ptr());
            st
        };
        assert_eq!(before, after);
        anchor.set_available(true);
        let s6 = sign_anchored(k2, &anchor, 6, mp, spp);
        assert_eq!(s6.rc, TESS_OK);

        // Two clones of one image race for slot 9: exactly one signs.
        let (_, c1, _) =
            restore_anchored(&seed, mp, spp, &s6.state, anchor.high_water(&pk).unwrap());
        let (_, c2, _) =
            restore_anchored(&seed, mp, spp, &s6.state, anchor.high_water(&pk).unwrap());
        let r1 = sign_anchored(c1, &anchor, 9, mp, spp).rc;
        let r2 = sign_anchored(c2, &anchor, 9, mp, spp).rc;
        assert_eq!((r1, r2), (TESS_OK, TESS_ERR_ANCHOR));
        tess_hkes_free(c1);
        tess_hkes_free(c2);

        // Startup refusals: local ahead of the mark; history with no mark;
        // a mark the key cannot have. A fresh key with no mark starts.
        let ahead = HashKesState {
            period: 0,
            last_signed: Some(20),
        }
        .encode();
        assert_eq!(
            restore_anchored(
                &seed,
                mp,
                spp,
                &ahead,
                Some(HighWater {
                    period: 0,
                    offset: 9
                })
            )
            .0,
            TESS_ERR_ANCHOR
        );
        assert_eq!(
            restore_anchored(&seed, mp, spp, &s3.state, None).0,
            TESS_ERR_ANCHOR
        );
        assert_eq!(
            restore_anchored(
                &seed,
                mp,
                spp,
                &fresh,
                Some(HighWater {
                    period: mp,
                    offset: 0
                })
            )
            .0,
            TESS_ERR_ANCHOR
        );
        let (rc, k3, st) = restore_anchored(&seed, mp, spp, &fresh, None);
        assert_eq!((rc, st), (TESS_OK, fresh));
        tess_hkes_free(k3);

        // a null callback is refused
        let mut sig = vec![0u8; tess_hkes_sig_len(mp, spp)];
        let (mut n, mut st) = (0usize, [0u8; TESS_HKES_STATE_LEN]);
        let rc = tess_hkes_sign_anchored(
            k2,
            None,
            ptr::null_mut(),
            30,
            ptr::null(),
            0,
            sig.as_mut_ptr(),
            sig.len(),
            &mut n,
            st.as_mut_ptr(),
        );
        assert_eq!(rc, TESS_ERR_NULL);
        tess_hkes_free(k2);
    }
}
