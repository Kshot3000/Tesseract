//! Costs at Cardano mainnet parameters (432,000-slot epochs, 64 KES periods).
//!
//!     cargo run --release --example bench

use std::time::Instant;

use tesseract::block::ColdKey;
use tesseract::ivrf::{self, IvrfKey};
use tesseract::kes::{self, KesSecret};
use tesseract::params::Params;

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

    let cold = ColdKey::from_seed(&[4; 32]);
    let oc = time("OpCert: SLH-DSA-128s cold sign (a few/year)", 3, || {
        cold.issue_opcert(kes_key.public_key(), 0, 0)
    });
    time("OpCert: verify cold signature", 100, || {
        assert!(oc.verify(&cold.vk))
    });

    let ivrf_bytes = 32 + 32 * proof.path.len();
    let mut kes_bytes = Vec::new();
    sig.encode(&mut kes_bytes);
    let mut oc_bytes = Vec::new();
    oc.encode(&mut oc_bytes);
    let fixed = 8 + 8 + 32 + 32 + 32 + 8;
    println!("\nHeader size breakdown at these parameters:");
    println!("  slot/block no/prev/body/pool id/counter {fixed:>6} B");
    println!(
        "  iVRF proof (value + {:>2}-hash path)      {ivrf_bytes:>6} B",
        proof.path.len()
    );
    println!(
        "  KES signature                           {:>6} B",
        kes_bytes.len()
    );
    println!(
        "  total                                   {:>6} B",
        fixed + ivrf_bytes + kes_bytes.len()
    );
    println!(
        "  (operational certificate, {} B, is registered on chain once instead)",
        oc_bytes.len()
    );
    println!("  (today's Praos header is ~1 KB; Cardano's header cap is 5,000 B)");
}
