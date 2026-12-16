//! Tesseract signature benchmark.
//!
//! Measures key/signature sizes, keygen/sign/verify latency (single core) and
//! parallel verification throughput (all cores) for the post-quantum signature
//! candidates, the classical Ed25519 baseline Cardano uses today, and a
//! hash-based Merkle-committed VRF (see `hashvrf.rs`).
//!
//! Usage: cargo run --release -- [--quick] [--json out.json]

mod cli;
mod hashvrf;

use ed25519_dalek::{Signer, SigningKey, Verifier};
use oqs::sig::{Algorithm, Sig};
use rayon::prelude::*;
use serde::Serialize;
use std::time::{Duration, Instant};

#[derive(Serialize, Clone)]
struct Row {
    scheme: String,
    nist_level: u8,
    pk_bytes: usize,
    sk_bytes: usize,
    sig_bytes: usize,
    keygen_us: f64,
    sign_us: f64,
    verify_us: f64,
    /// verifications per second using every core
    par_verify_per_s: f64,
}

/// Median wall time of `iters` runs of `f`, in microseconds.
fn median_us<F: FnMut()>(iters: usize, mut f: F) -> f64 {
    let mut t: Vec<Duration> = (0..iters)
        .map(|_| {
            let s = Instant::now();
            f();
            s.elapsed()
        })
        .collect();
    t.sort();
    t[t.len() / 2].as_secs_f64() * 1e6
}

/// Parallel verification throughput: verify `n` independent (pk, msg, sig)
/// triples across all rayon threads.
fn par_throughput<T: Sync, F: Fn(&T) -> bool + Sync>(items: &[T], f: F) -> f64 {
    // warm up
    items.par_iter().take(8).for_each(|x| assert!(f(x)));
    let s = Instant::now();
    let ok = items.par_iter().map(&f).filter(|b| *b).count();
    let el = s.elapsed().as_secs_f64();
    assert_eq!(ok, items.len(), "a verification failed");
    items.len() as f64 / el
}

fn bench_oqs(alg: Algorithm, name: &str, level: u8, quick: bool) -> Row {
    let sig = Sig::new(alg).expect("algorithm enabled in liboqs build");
    let msg = [0x42u8; 64]; // ~ a block-header hash plus slot metadata
    let slow = name.contains("SLH-DSA") && name.ends_with('s');
    let iters = match (quick, slow) {
        (true, true) => 3,
        (true, false) => 50,
        (false, true) => 15,
        (false, false) => 500,
    };
    let keygen_us = median_us(iters.min(50), || {
        let _ = sig.keypair().unwrap();
    });
    let (pk, sk) = sig.keypair().unwrap();
    let sign_us = median_us(iters, || {
        let _ = sig.sign(&msg, &sk).unwrap();
    });
    let s = sig.sign(&msg, &sk).unwrap();
    let verify_us = median_us(iters.max(50), || {
        sig.verify(&msg, &s, &pk).unwrap();
    });

    // distinct keys so cache effects resemble a real vote certificate
    let n = if quick { 400 } else { 2000 };
    let nkeys = if slow { 4 } else { 64 };
    let keys: Vec<_> = (0..nkeys).map(|_| sig.keypair().unwrap()).collect();
    let sigs: Vec<_> = keys
        .iter()
        .map(|(_, sk)| sig.sign(&msg, sk).unwrap())
        .collect();
    let items: Vec<usize> = (0..n).collect();
    let par = par_throughput(&items, |i| {
        let k = i % nkeys;
        sig.verify(&msg, &sigs[k], &keys[k].0).is_ok()
    });

    Row {
        scheme: name.into(),
        nist_level: level,
        pk_bytes: sig.length_public_key(),
        sk_bytes: sig.length_secret_key(),
        sig_bytes: sig.length_signature(),
        keygen_us,
        sign_us,
        verify_us,
        par_verify_per_s: par,
    }
}

fn bench_ed25519(quick: bool) -> Row {
    let mut rng = rand::rngs::OsRng;
    let iters = if quick { 200 } else { 2000 };
    let msg = [0x42u8; 64];
    let keygen_us = median_us(iters, || {
        let _ = SigningKey::generate(&mut rng);
    });
    let sk = SigningKey::generate(&mut rng);
    let vk = sk.verifying_key();
    let sign_us = median_us(iters, || {
        let _ = sk.sign(&msg);
    });
    let s = sk.sign(&msg);
    let verify_us = median_us(iters, || {
        vk.verify(&msg, &s).unwrap();
    });
    let keys: Vec<_> = (0..64).map(|_| SigningKey::generate(&mut rng)).collect();
    let sigs: Vec<_> = keys.iter().map(|k| k.sign(&msg)).collect();
    let vks: Vec<_> = keys.iter().map(|k| k.verifying_key()).collect();
    let items: Vec<usize> = (0..if quick { 4000 } else { 20000 }).collect();
    let par = par_throughput(&items, |i| vks[i % 64].verify(&msg, &sigs[i % 64]).is_ok());
    Row {
        scheme: "Ed25519 (classical baseline)".into(),
        nist_level: 0,
        pk_bytes: 32,
        sk_bytes: 32,
        sig_bytes: 64,
        keygen_us,
        sign_us,
        verify_us,
        par_verify_per_s: par,
    }
}

fn bench_hashvrf(quick: bool) -> Row {
    // One Cardano epoch has 432,000 slots; round up to 2^19 leaves.
    let depth = 19;
    let t = Instant::now();
    let key = hashvrf::HashVrfKey::generate([7u8; 32], depth);
    let keygen_us = t.elapsed().as_secs_f64() * 1e6;
    let nonce = [9u8; 32];
    let iters = if quick { 200 } else { 2000 };
    let mut slot = 0u64;
    let sign_us = median_us(iters, || {
        slot = (slot + 7919) % (1 << depth);
        let _ = key.prove(slot, &nonce);
    });
    let (out, proof) = key.prove(12345, &nonce);
    let root = key.root();
    let verify_us = median_us(iters, || {
        assert_eq!(
            hashvrf::verify(&root, depth, 12345, &nonce, &proof),
            Some(out)
        );
    });
    let proofs: Vec<_> = (0..64u64)
        .map(|s| (s * 6007, key.prove(s * 6007, &nonce)))
        .collect();
    let items: Vec<usize> = (0..if quick { 4000 } else { 20000 }).collect();
    let par = par_throughput(&items, |i| {
        let (s, (o, p)) = &proofs[i % 64];
        hashvrf::verify(&root, depth, *s, &nonce, p) == Some(*o)
    });
    Row {
        scheme: "Hash-VRF (Merkle, SHA3-256, 2^19 slots)".into(),
        nist_level: 1,
        pk_bytes: 32,
        sk_bytes: 32,
        sig_bytes: hashvrf::proof_len(depth),
        keygen_us,
        sign_us,
        verify_us,
        par_verify_per_s: par,
    }
}

fn main() {
    // Strict CLI (issue #249): see cli.rs — a typo'd flag must not
    // silently run another bench or drop the JSON output.
    let args: Vec<String> = cli::args();
    let (quick, json_out) = match cli::parse(&args) {
        Ok(parsed) => parsed,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    // Open the --json path before any benchmark work (issue #441):
    // unwritable exits 2 now, not a panic after the full run, and an
    // existing file is not truncated until the new results are ready.
    let mut json_file = match json_out.as_deref().map(cli::open_json).transpose() {
        Ok(file) => file,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    oqs::init();

    let cands: Vec<(Algorithm, &str, u8)> = vec![
        (Algorithm::MlDsa44, "ML-DSA-44", 2),
        (Algorithm::MlDsa65, "ML-DSA-65", 3),
        (Algorithm::MlDsa87, "ML-DSA-87", 5),
        (Algorithm::Falcon512, "FN-DSA-512 (Falcon)", 1),
        (Algorithm::Falcon1024, "FN-DSA-1024 (Falcon)", 5),
        (Algorithm::SphincsSha2128fSimple, "SLH-DSA-SHA2-128f", 1),
        (Algorithm::SphincsSha2128sSimple, "SLH-DSA-SHA2-128s", 1),
        (Algorithm::SphincsShake128fSimple, "SLH-DSA-SHAKE-128f", 1),
    ];

    let mut rows = vec![bench_ed25519(quick)];
    for (a, n, l) in cands {
        eprintln!("benchmarking {n} ...");
        rows.push(bench_oqs(a, n, l, quick));
    }
    eprintln!("benchmarking hash-VRF ...");
    rows.push(bench_hashvrf(quick));

    println!(
        "| Scheme | NIST level | PK (B) | Sig/proof (B) | Keygen (µs) | Sign (µs) | Verify (µs) | Verify/s, all {} cores |",
        rayon::current_num_threads()
    );
    println!("|---|---|---|---|---|---|---|---|");
    for r in &rows {
        println!(
            "| {} | {} | {} | {} | {:.1} | {:.1} | {:.1} | {:.0} |",
            r.scheme,
            r.nist_level,
            r.pk_bytes,
            r.sig_bytes,
            r.keygen_us,
            r.sign_us,
            r.verify_us,
            r.par_verify_per_s
        );
    }
    if let (Some(p), Some(file)) = (&json_out, &mut json_file) {
        let body = serde_json::to_string_pretty(&rows).expect("rows serialize");
        if let Err(e) = cli::write_json(file, p, &body) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        eprintln!("wrote {p}");
    }
}
