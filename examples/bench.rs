//! Costs at Cardano mainnet parameters (432,000-slot epochs, 64 KES periods).
//!
//!     cargo run --release --example bench

use std::time::Instant;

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
    let depth = ivrf::depth_for(p.slots_per_epoch);
    time("iVRF: verify one slot", 1000, || {
        ivrf::verify(&key.commitment(), depth, 12_345, &nonce, &proof).unwrap()
    });

    let kes_key = time("KES: keygen, 64 ML-DSA-44 keys (once/90 days)", 1, || {
        KesSecret::generate(&[2; 32], p.max_kes_periods)
    });
    let msg = [0u8; 1500];
    let sig = time("KES: sign header", 100, || kes_key.sign(&msg));
    time("KES: verify header", 100, || {
        assert!(kes::verify(
            &kes_key.public_key(),
            kes_key.depth(),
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
    hsig.encode(&mut hkes_bytes);

    let cold = ColdKey::from_seed(&[4; 32]);
    let oc = time("OpCert: SLH-DSA-128s cold sign (a few/year)", 3, || {
        cold.issue_opcert(0x03, None, kes_key.public_key(), 0, 0)
    });
    time("OpCert: verify cold signature", 100, || {
        assert!(oc.verify(&cold.vk))
    });

    let ivrf_bytes = 32 + 1 + 32 * proof.path.len(); // value, path count byte, path
    let mut kes_bytes = Vec::new();
    sig.encode(&mut kes_bytes);
    let mut oc_bytes = Vec::new();
    oc.encode(&mut oc_bytes);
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
