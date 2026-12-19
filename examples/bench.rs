//! Costs at Cardano mainnet parameters (432,000-slot epochs, 64 KES periods).
//!
//!     cargo run --release --example bench
//!     cargo run --release --example bench -- wots-verify   # issue #57: verify throughput
//!     cargo run --release --example bench -- wots-verify-w256  # issue #117: same protocol at w=256
//!     cargo run --release --example bench -- aura-verify   # issue #115: PQ AURA seal verify throughput

use std::time::Instant;

#[path = "wots_w256.rs"]
#[allow(dead_code)]
mod w256;

use tesseract::block::{ColdKey, Registration};
use tesseract::forge::Forger;
use tesseract::hashkes::{self, HashKesSecret};
use tesseract::ivrf::{self, IvrfKey};
use tesseract::kes::{self, KesSecret};
use tesseract::ledger::Ledger;
use tesseract::params::{Era, EraSchedule, KesScheme, Params};

fn time<T>(label: &str, iters: u32, mut f: impl FnMut() -> T) -> T {
    let t = Instant::now();
    let mut out = None;
    for _ in 0..iters {
        out = Some(f());
    }
    let ms = t.elapsed().as_secs_f64() * 1e3 / iters as f64;
    println!("{label:<44} {ms:>10.3} ms");
    out.unwrap()
}

fn main() {
    // Strict dispatch (issue #249): the old `args().any(...)` checks ran
    // the default bench for a typo'd mode (`wots-verfy`), silently picked
    // one of two modes named together, and ignored extras — the wrong
    // bench with plausible, publishable output.
    let args: Vec<String> = tesseract::cli::args();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [] => {}
        ["wots-verify"] => {
            wots_verify();
            return;
        }
        ["wots-verify-w256"] => {
            wots_verify_w256();
            return;
        }
        ["aura-verify"] => {
            aura_verify();
            return;
        }
        _ => {
            eprintln!(
                "unknown argument(s) {} — usage: bench [wots-verify | wots-verify-w256 | aura-verify]",
                args.join(" ")
            );
            std::process::exit(2);
        }
    }
    let p = Params::cardano_mainnet_like();
    let nonce = [3u8; 32];
    println!(
        "Cardano-like parameters: {} slots/epoch, {} KES periods\n",
        p.slots_per_epoch, p.max_kes_periods
    );

    let key = time("iVRF: build epoch commitment (once/epoch)", 1, || {
        IvrfKey::generate(&[1; 32], 0, p.slots_per_epoch)
    });
    let (_, proof) = time("iVRF: evaluate one slot", 1000, || key.eval(12_345, &nonce));
    time("iVRF: verify one slot", 1000, || {
        ivrf::verify(&key.commitment(), p.slots_per_epoch, 12_345, &nonce, &proof).unwrap()
    });

    let kes_key = time("KES: keygen, 64 ML-DSA-44 keys (once/90 days)", 1, || {
        KesSecret::generate(&[2; 32], p.max_kes_periods)
    });
    let msg = [0u8; 1500];
    let sig = time("KES: sign header", 100, || kes_key.sign(&msg));
    time("KES: verify header", 100, || {
        assert!(kes::verify(
            &kes_key.public_key(),
            p.max_kes_periods,
            0,
            &msg,
            &sig
        ))
    });

    let mut hk = time("Hash KES: keygen, 64 top WOTS+ keys", 1, || {
        HashKesSecret::generate(&[6; 32], p.max_kes_periods, p.slots_per_kes_period)
    });
    let hsig = time("Hash KES: build period tree (2^17 WOTS+)", 1, || {
        hk.sign(0, &msg).unwrap()
    });
    let mut off = 1;
    let _ = time("Hash KES: sign header", 100, || {
        off += 1;
        hk.sign(off, &msg).unwrap()
    });
    time("Hash KES: verify header", 1000, || {
        assert!(hashkes::verify(
            &hk.public_key(),
            p.max_kes_periods,
            p.slots_per_kes_period,
            0,
            0,
            &msg,
            &hsig
        ))
    });
    let mut hkes_bytes = Vec::new();
    hsig.encode(&mut hkes_bytes).unwrap();

    let cold = ColdKey::from_seed(&[4; 32]);
    let oc = time("OpCert: SLH-DSA-128s cold sign (a few/year)", 3, || {
        cold.issue_opcert(0x03, None, kes_key.public_key(), 0, 0)
    });
    time("OpCert: verify cold signature", 100, || {
        assert!(oc.verify(&cold.vk))
    });

    let ivrf_bytes = 32 + 1 + 32 * proof.path.len(); // value, path count byte, path
    let mut kes_bytes = Vec::new();
    sig.encode(&mut kes_bytes).unwrap();
    let mut oc_bytes = Vec::new();
    oc.encode(&mut oc_bytes).unwrap();
    // scheme id + block no + slot + prev + body hash + pool id + counter,
    // then the KES tag byte and the classical-signature flag byte.
    let fixed = 1 + 8 + 8 + 32 + 32 + 32 + 8 + 1 + 1;
    let total_ml = fixed + ivrf_bytes + kes_bytes.len();
    let total_h = fixed + ivrf_bytes + hkes_bytes.len();
    println!("\nHeader size breakdown at these parameters:     ML-DSA KES   hash KES");
    println!("  fixed fields, scheme id, flags              {fixed:>8} B {fixed:>8} B");
    println!(
        "  iVRF proof (value + count + {:>2}-hash path)  {ivrf_bytes:>8} B {ivrf_bytes:>8} B",
        proof.path.len()
    );
    println!(
        "  KES signature                               {:>8} B {:>8} B",
        kes_bytes.len(),
        hkes_bytes.len()
    );
    println!("  total, PQ-only era                          {total_ml:>8} B {total_h:>8} B");
    println!(
        "  total, hybrid era (+ Ed25519 signature)     {:>8} B {:>8} B",
        total_ml + 64,
        total_h + 64
    );
    println!(
        "  (operational certificate, {} B, is registered on chain once instead)",
        oc_bytes.len()
    );
    println!("  (today's Praos header is ~1 KB; mainnet maxBlockHeaderSize is 1,100 B,");
    println!("   and the constitution's guardrail MBHS-01 caps it at 5,000 B)");

    // Real headers: forged by a pool and validated by the ledger at these
    // parameters, so the sizes below are what goes on the wire.
    println!("\nForged and validated headers (Header::size):");
    for kes in [
        KesScheme::MlDsa44,
        KesScheme::HashWots,
        KesScheme::HashAnchored,
    ] {
        for era in [Era::PqOnly, Era::Hybrid] {
            let params = p.clone().with_eras(EraSchedule::always(era, kes));
            let mut ledger = Ledger::new(params.clone(), nonce);
            let mut pool = Forger::new(&[8; 32], &params);
            pool.register(&mut ledger, 1).unwrap();
            pool.commit(&mut ledger, 0, None).unwrap();
            let slot = (0..)
                .find(|&s| pool.check_leader(&mut ledger, s).is_some())
                .unwrap();
            let header = pool.forge(&mut ledger, slot, b"body").unwrap();
            ledger.apply(&header).expect("forged header validates");
            println!(
                "  {:<36} scheme 0x{:02x} {:>6} B",
                format!("{kes:?}, {era:?}"),
                header.body.scheme_id,
                header.size()
            );
            if kes == KesScheme::HashAnchored && era == Era::PqOnly {
                if let Some(Registration::Anchor { anchor, .. }) = pool.anchor(0) {
                    let mut reg = Vec::new();
                    Registration::Anchor {
                        pool: pool.pool_id(),
                        anchor,
                    }
                    .encode(&mut reg);
                    let per_period =
                        p.slots_per_kes_period * p.active_slot_coeff.0 / p.active_slot_coeff.1;
                    println!(
                        "  (anchored: one {} B anchor registration per pool per KES period;",
                        reg.len()
                    );
                    println!("   about {per_period} blocks per KES period at f = 1/20)");
                }
            }
        }
    }
}

/// Verification throughput at Cardano-mainnet-like parameters (issue #57).
///
/// Single-threaded, release build. Times the WOTS+ verify primitive, the
/// full hash-KES header verify, a sequential batch of header verifies, and
/// (as labelled reference rows) the anchored per-header path. Every
/// measured operation is asserted to succeed, so a silently-failing verify
/// cannot produce a fast number.
fn wots_verify() {
    let p = Params::cardano_mainnet_like();
    let msg = [0u8; 1500];
    println!(
        "WOTS+ / hash-KES verify throughput (issue #57)\n\
         parameters: {} slots/epoch, {} KES periods, {} slots/period, WOTS+ w=16 n=16 B\n\
         single-threaded, release build\n",
        p.slots_per_epoch, p.max_kes_periods, p.slots_per_kes_period
    );

    let mut hk = HashKesSecret::generate(&[6; 32], p.max_kes_periods, p.slots_per_kes_period);
    // Build period 0's bottom tree once (the signer-side cost, not timed here).
    let hsig = hk.sign(0, &msg).unwrap();
    let pk = hk.public_key();

    // (a) one WOTS+ signature verify: header digest + public-key recovery,
    // the primitive `verify` runs twice per header.
    let n_a = 10_000u64;
    let t = Instant::now();
    let mut ok_a = 0u64;
    for _ in 0..n_a {
        if hashkes::wots_pk_from_sig_for_msg(&hsig.pub_seed, 0, 0, &msg, &hsig.wots).is_some() {
            ok_a += 1;
        }
    }
    let us_a = t.elapsed().as_secs_f64() * 1e6 / n_a as f64;
    println!(
        "(a) single WOTS+ verify (digest + pk recovery)  {us_a:>9.1} µs/op  {:>10.0} ops/s  (N={n_a}, ok={ok_a})",
        1e6 / us_a
    );

    // (b) full hash-KES header verify: two WOTS+ recoveries plus the
    // bottom/top Merkle path recomputations.
    let n_b = 1_000u64;
    let t = Instant::now();
    let mut ok_b = 0u64;
    for _ in 0..n_b {
        if hashkes::verify(
            &pk,
            p.max_kes_periods,
            p.slots_per_kes_period,
            0,
            0,
            &msg,
            &hsig,
        ) {
            ok_b += 1;
        }
    }
    let us_b = t.elapsed().as_secs_f64() * 1e6 / n_b as f64;
    println!(
        "(b) full hash-KES header verify                 {us_b:>9.1} µs/op  {:>10.0} ops/s  (N={n_b}, ok={ok_b})",
        1e6 / us_b
    );

    // (c) sequential batch of N full header verifies. The crate has no
    // parallel or batched verify path; this is the sequential loop a relay
    // or indexer would run during sync.
    let n_c = 1_000u64;
    let t = Instant::now();
    let mut ok_c = 0u64;
    for _ in 0..n_c {
        if hashkes::verify(
            &pk,
            p.max_kes_periods,
            p.slots_per_kes_period,
            0,
            0,
            &msg,
            &hsig,
        ) {
            ok_c += 1;
        }
    }
    let total_c = t.elapsed().as_secs_f64() * 1e3;
    println!(
        "(c) batch of {n_c} sequential header verifies        {total_c:>9.1} ms total  {:>10.0} ops/s  (ok={ok_c})",
        n_c as f64 / (total_c / 1e3)
    );

    // Reference rows: the anchored scheme (the recommended PQ-only-era
    // header). The period anchor is registered on chain once per pool per
    // KES period, so the steady-state per-header cost is verify_slot alone;
    // verify_anchor runs when the anchor is first seen.
    let anchor = hk.anchor();
    let slot = hsig.slot_part();
    let n_d = 1_000u64;
    let t = Instant::now();
    let mut ok_d = 0u64;
    for _ in 0..n_d {
        if hashkes::verify_slot(&anchor, p.slots_per_kes_period, 0, 0, &msg, &slot) {
            ok_d += 1;
        }
    }
    let us_d = t.elapsed().as_secs_f64() * 1e6 / n_d as f64;
    println!(
        "(d) anchored: verify_slot (anchor cached)       {us_d:>9.1} µs/op  {:>10.0} ops/s  (N={n_d}, ok={ok_d})",
        1e6 / us_d
    );
    let n_e = 100u64;
    let t = Instant::now();
    let mut ok_e = 0u64;
    for _ in 0..n_e {
        let a_ok = hashkes::verify_anchor(&pk, p.max_kes_periods, &anchor);
        let s_ok = hashkes::verify_slot(&anchor, p.slots_per_kes_period, 0, 0, &msg, &slot);
        if a_ok && s_ok {
            ok_e += 1;
        }
    }
    let us_e = t.elapsed().as_secs_f64() * 1e6 / n_e as f64;
    println!(
        "(e) anchored: verify_anchor + verify_slot       {us_e:>9.1} µs/op  {:>10.0} ops/s  (N={n_e}, ok={ok_e})",
        1e6 / us_e
    );

    assert_eq!(ok_a, n_a);
    assert_eq!(ok_b, n_b);
    assert_eq!(ok_c, n_c);
    assert_eq!(ok_d, n_d);
    assert_eq!(ok_e, n_e);
}

/// Issue #117: rows (a) and (c) of the `wots-verify` protocol (packet #57 /
/// PR #86) re-run at Winternitz w=256. The production `hashkes` path cannot
/// run w=256 (production `W` is 16 and unchanged), so this goes through the
/// bench-only prototype in `examples/wots_w256.rs`, which mirrors the
/// `src/hashkes.rs` chain functions with `w` parameterised — same domain
/// tags and tweakable hash (the bench key itself is a bare WOTS+ key with
/// a bench-scoped pub_seed, not a hash-KES key). Same shape as the rows
/// above: one fixed key, one fixed 1,500-byte message, addr [1, 0, 0],
/// period 0, offset 0; every verify asserted true.
fn wots_verify_w256() {
    let p = Params::cardano_mainnet_like();
    let msg: &[u8] = &[0u8; 1500];
    println!(
        "WOTS+ verify throughput at w=256 (issue #117)\n\
         parameters: WOTS+ w=256 n=16 B (len1=16, len2=2, 288 B signature); \
         {} slots/epoch, {} KES periods, {} slots/period otherwise unchanged\n\
         bench-only prototype (examples/wots_w256.rs); production W=16 unchanged\n\
         single-threaded, release build\n",
        p.slots_per_epoch, p.max_kes_periods, p.slots_per_kes_period
    );

    let secret: tesseract::hash::Hash =
        tesseract::hash::h("tesseract/wots-w256-bench/secret", &[b"bench"]);
    let ps: w256::Node = tesseract::hash::h("tesseract/wots-w256-bench/pub-seed", &[&secret])
        [..tesseract::hashkes::N]
        .try_into()
        .unwrap();
    let addr: [u64; 3] = [1, 0, 0];
    let digest = w256::th("tesseract/hkes/msg", &ps, &[0, 0], &[msg]);
    let pk = w256::wots_pk(&w256::W256, &secret, &ps, &addr);
    let (sig, _) = w256::wots_sign(&w256::W256, &secret, &ps, &addr, &digest);

    // (a) one WOTS+ verify: header digest + public-key recovery — the same
    // primitive row (a) of the w=16 protocol measures, at w=256.
    let n_a = 10_000u64;
    let t = Instant::now();
    let mut ok_a = 0u64;
    for _ in 0..n_a {
        let d = w256::th("tesseract/hkes/msg", &ps, &[0, 0], &[msg]);
        let (rec, _) = w256::wots_pk_from_sig(&w256::W256, &sig, &ps, &addr, &d);
        if rec == Some(pk) {
            ok_a += 1;
        }
    }
    let us_a = t.elapsed().as_secs_f64() * 1e6 / n_a as f64;
    println!(
        "(a) single WOTS+ verify (digest + pk recovery)  {us_a:>9.1} µs/op  {:>10.0} ops/s  (N={n_a}, ok={ok_a})",
        1e6 / us_a
    );

    // (c) sequential batch of N WOTS+ verifies — the sequential loop a
    // relay or indexer would run. Note: row (c) of the w=16 protocol
    // batched full header verifies (two recoveries plus the Merkle path);
    // at w=256 the prototype has no KES tree, so this batch is bare WOTS+
    // verifies and the batch ratio against row (c) above is indicative.
    let n_c = 1_000u64;
    let t = Instant::now();
    let mut ok_c = 0u64;
    for _ in 0..n_c {
        let d = w256::th("tesseract/hkes/msg", &ps, &[0, 0], &[msg]);
        let (rec, _) = w256::wots_pk_from_sig(&w256::W256, &sig, &ps, &addr, &d);
        if rec == Some(pk) {
            ok_c += 1;
        }
    }
    let total_c = t.elapsed().as_secs_f64() * 1e3;
    println!(
        "(c) batch of {n_c} sequential WOTS+ verifies        {total_c:>9.1} ms total  {:>10.0} ops/s  (ok={ok_c})",
        n_c as f64 / (total_c / 1e3)
    );

    assert_eq!(ok_a, n_a);
    assert_eq!(ok_c, n_c);
}

/// PQ AURA block-seal verification throughput (issue #115, SPEC §9).
///
/// Single-threaded, release build. Times `AuraChainState::check_header` —
/// the full `sc-consensus-aura` check path with the hash-KES seal (SPEC
/// §9, `src/aura.rs`) — over a pre-built chain of sealed headers: single
/// verifies at state N = 10,000 and a sequential batch of 1,000. The seal
/// parameters mirror `examples/aura.rs` (Midnight profile, 4 authorities,
/// 1,024 turns/period x 64 periods, turn-indexed keys, full+short seal
/// forms). Every measured verify is asserted to succeed, so a silently-
/// failing check cannot produce a fast number. Chain build (keygen, tree
/// builds, signing) is setup and not timed. New strict-dispatch mode: the
/// default bench output is unchanged.
fn aura_verify() {
    use tesseract::aura::{self, AuraChainState, AuraConfig, AURA_ENGINE_ID};
    use tesseract::grandpa::{DigestItem, SubstrateHeader};
    use tesseract::hashkes::HashKesSecret;
    use tesseract::profile::{demo_chain, vote_key_seed, Protocol};

    const AUTHORITIES: usize = 4;
    const TURNS: u64 = 1024;
    const PERIODS: u32 = 64;
    const N_TOTAL: u64 = 10_000;
    const N_BATCH: u64 = 1_000;

    println!(
        "PQ AURA seal verification throughput (issue #115)\n\
         parameters: Midnight profile, {AUTHORITIES} authorities, {TURNS} turns/period x \
         {PERIODS} periods, turn-indexed hash-KES keys, full+short seal forms\n\
         single-threaded, release build"
    );

    let chain = demo_chain("midnight");
    let mut keys: Vec<HashKesSecret> = (0..AUTHORITIES)
        .map(|i| {
            HashKesSecret::generate(
                &vote_key_seed(&[i as u8 + 1; 32], &chain, Protocol::MidnightAura, 0),
                PERIODS,
                TURNS,
            )
        })
        .collect();
    let cfg = AuraConfig {
        chain,
        authorities: keys.iter().map(HashKesSecret::public_key).collect(),
        first_slot: 0,
        turns_per_period: TURNS,
        max_periods: PERIODS,
        allowed_drift: 0,
    };

    // Pre-build the chain: one sealed header per slot, slots 0..N_TOTAL,
    // each sealed by its author under the branch state at that point (an
    // author's first block of a period is the full form, the rest short).
    // Tree builds and signing happen here — setup, not timed.
    let mut tip = SubstrateHeader {
        parent_hash: [0; 32],
        number: 1_000_000,
        state_root: [1; 32],
        extrinsics_root: [2; 32],
        digest: vec![],
    };
    let mut probe = AuraChainState::default();
    let mut headers: Vec<SubstrateHeader> = Vec::with_capacity(N_TOTAL as usize);
    let (mut n_full, mut n_short) = (0u64, 0u64);
    for slot in 0..N_TOTAL {
        let a = cfg
            .author_of(slot)
            .expect("4 authorities: slot % 4 is always defined");
        let anchored = probe.anchored_for(&cfg, slot);
        let h = aura::seal(
            &cfg,
            SubstrateHeader {
                parent_hash: tip.hash(),
                number: tip.number + 1,
                state_root: [slot as u8; 32],
                extrinsics_root: [7; 32],
                digest: vec![DigestItem::PreRuntime(
                    AURA_ENGINE_ID,
                    slot.to_le_bytes().to_vec(),
                )],
            },
            &mut keys[a],
            anchored,
        )
        .expect("seal builds");
        if anchored {
            n_short += 1;
        } else {
            n_full += 1;
        }
        probe.check_header(&cfg, &h, slot).expect("probe check");
        tip = h.clone();
        headers.push(h);
    }
    println!(
        "chain: {N_TOTAL} sealed headers, slots 0..{}, {n_full} full seals / {n_short} short seals",
        N_TOTAL - 1
    );

    // (a) single seal verify: N_TOTAL back-to-back check_header calls over
    // the chain with one fresh branch state, per-op timing.
    let t = Instant::now();
    let mut ok_a = 0u64;
    let mut st = AuraChainState::default();
    for (i, h) in headers.iter().enumerate() {
        if st.check_header(&cfg, h, i as u64).is_ok() {
            ok_a += 1;
        }
    }
    let us_a = t.elapsed().as_secs_f64() * 1e6 / N_TOTAL as f64;
    println!(
        "(a) single seal verify (check_header)          {us_a:>9.1} µs/op  {:>10.0} ops/s  (N={N_TOTAL}, ok={ok_a})",
        1e6 / us_a
    );

    // (b) sequential batch of N_BATCH seal verifies: fresh branch state,
    // the first 1,000 headers of the chain, reported as total time — the
    // sequential import loop a syncing node would run.
    let t = Instant::now();
    let mut ok_b = 0u64;
    let mut st = AuraChainState::default();
    for (i, h) in headers.iter().take(N_BATCH as usize).enumerate() {
        if st.check_header(&cfg, h, i as u64).is_ok() {
            ok_b += 1;
        }
    }
    let total_b = t.elapsed().as_secs_f64() * 1e3;
    println!(
        "(b) batch of {N_BATCH} sequential seal verifies      {total_b:>9.1} ms total  {:>10.0} ops/s  (ok={ok_b})",
        N_BATCH as f64 / (total_b / 1e3)
    );

    assert_eq!(ok_a, N_TOTAL);
    assert_eq!(ok_b, N_BATCH);
}
