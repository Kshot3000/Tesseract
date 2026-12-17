//! Bench-only WOTS+ prototype parameterised by Winternitz `w` (issue #59).
//!
//! Mirrors the chain functions in `src/hashkes.rs` (same domain tags, same
//! tweakable hash, same secret-key derivation) but takes `w` as a parameter,
//! so the vote-only w=256 tradeoff in `docs/vote-aggregation.md` can be
//! measured against the production w=16 without changing production code.
//! Production `W` in `src/hashkes.rs` is untouched.
//!
//! Run: `cargo run --release --example wots_w256`
//! Raw results: `bench/results/wots-w256.md`.

use std::time::Instant;
use tesseract::hash::{h, Hash};
use tesseract::hashkes::N;

pub type Node = [u8; N];

#[derive(Clone, Copy)]
pub struct Params {
    pub w: u32,
    pub len1: usize,
    pub len2: usize,
}

impl Params {
    fn len(&self) -> usize {
        self.len1 + self.len2
    }
    fn sig_bytes(&self) -> usize {
        self.len() * N
    }
}

/// Production parameters (src/hashkes.rs): n=16, w=16.
const W16: Params = Params {
    w: 16,
    len1: 32,
    len2: 3,
};
/// Candidate vote-only parameters: n=16, w=256.
/// LEN1 = 128 bits / 8 bits per digit = 16. Checksum: max sum is
/// 16 * 255 = 4080 < 256^2, so LEN2 = 2.
pub const W256: Params = Params {
    w: 256,
    len1: 16,
    len2: 2,
};

pub fn th(tag: &str, pub_seed: &Node, addr: &[u64], data: &[&[u8]]) -> Node {
    let mut a = Vec::with_capacity(addr.len() * 8);
    for x in addr {
        a.extend_from_slice(&x.to_le_bytes());
    }
    let mut parts: Vec<&[u8]> = vec![pub_seed, &a];
    parts.extend_from_slice(data);
    h(tag, &parts)[..N].try_into().unwrap()
}

fn wots_sk(secret: &Hash, addr: &[u64; 3], i: usize) -> Node {
    let a = [addr[0], addr[1], addr[2], i as u64];
    let mut b = Vec::with_capacity(32);
    for x in a {
        b.extend_from_slice(&x.to_le_bytes());
    }
    h("tesseract/hkes/wots-sk", &[secret, &b])[..N]
        .try_into()
        .unwrap()
}

/// `chain` from hashkes.rs, parameterised; returns the node and the number
/// of hash invocations performed (the chain steps).
fn chain(x: Node, start: u32, steps: u32, ps: &Node, addr: &[u64; 3], i: usize) -> (Node, u64) {
    let end = start
        .checked_add(steps)
        .expect("WOTS+ chain range overflows u32");
    let mut x = x;
    for j in start..end {
        x = th(
            "tesseract/hkes/f",
            ps,
            &[addr[0], addr[1], addr[2], i as u64, j as u64],
            &[&x],
        );
    }
    (x, steps as u64)
}

/// Base-`w` digits of the 128-bit message digest plus checksum digits,
/// most-significant first — the generalisation of `digits` in hashkes.rs
/// (for w=16 it reproduces that function exactly).
fn digits(p: &Params, msg: &Node) -> Vec<u32> {
    let bits = p.w.trailing_zeros() as usize; // 4 for w=16, 8 for w=256
    assert_eq!(p.len1 * bits, 128);
    let mut d = Vec::with_capacity(p.len());
    for k in 0..p.len1 {
        let bit = 128 - bits * (k + 1);
        let byte = msg[bit / 8];
        let shift = bit % 8;
        d.push(((byte >> shift) & (p.w - 1) as u8) as u32);
    }
    let csum: u32 = d.iter().map(|x| p.w - 1 - x).sum();
    // Checksum must fit in len2 base-w digits.
    assert!(csum < p.w.pow(p.len2 as u32), "checksum overflows len2");
    for k in 0..p.len2 {
        let place = p.w.pow((p.len2 - 1 - k) as u32);
        d.push((csum / place) % p.w);
    }
    d
}

fn wots_compress(ends: &[Node], ps: &Node, addr: &[u64; 3]) -> Node {
    let flat: Vec<u8> = ends.iter().flatten().copied().collect();
    th("tesseract/hkes/wots-pk", ps, addr, &[&flat])
}

pub fn wots_pk(p: &Params, secret: &Hash, ps: &Node, addr: &[u64; 3]) -> Node {
    let ends: Vec<Node> = (0..p.len())
        .map(|i| chain(wots_sk(secret, addr, i), 0, p.w - 1, ps, addr, i).0)
        .collect();
    wots_compress(&ends, ps, addr)
}

/// Returns the signature nodes and the chain-hash count.
pub fn wots_sign(
    p: &Params,
    secret: &Hash,
    ps: &Node,
    addr: &[u64; 3],
    msg: &Node,
) -> (Vec<Node>, u64) {
    let d = digits(p, msg);
    let mut hashes = 0u64;
    let sig = (0..p.len())
        .map(|i| {
            let (n, c) = chain(wots_sk(secret, addr, i), 0, d[i], ps, addr, i);
            hashes += c;
            n
        })
        .collect();
    (sig, hashes)
}

/// Returns the recovered public key (if the length is right) and the
/// chain-hash count.
pub fn wots_pk_from_sig(
    p: &Params,
    sig: &[Node],
    ps: &Node,
    addr: &[u64; 3],
    msg: &Node,
) -> (Option<Node>, u64) {
    if sig.len() != p.len() {
        return (None, 0);
    }
    let d = digits(p, msg);
    let mut hashes = 0u64;
    let ends: Vec<Node> = (0..p.len())
        .map(|i| {
            let (n, c) = chain(sig[i], d[i], p.w - 1 - d[i], ps, addr, i);
            hashes += c;
            n
        })
        .collect();
    (Some(wots_compress(&ends, ps, addr)), hashes)
}

fn main() {
    // Strict CLI (issue #249): any argument used to be ignored, so a
    // typo'd or misremembered flag still produced this bench's numbers.
    if let Some(a) = tesseract::cli::args().into_iter().next() {
        eprintln!("unknown argument {a} — wots_w256 takes no arguments");
        std::process::exit(2);
    }
    const ITERS: usize = 200;
    let secret: Hash = h("tesseract/wots-w256-bench/secret", &[b"bench"]);
    let ps: Node = h("tesseract/wots-w256-bench/pub-seed", &[&secret])[..N]
        .try_into()
        .unwrap();
    let addr: [u64; 3] = [1, 0, 0];
    // Fixed message set, cycled: 128 distinct digests.
    let msgs: Vec<Node> = (0..128u32)
        .map(|i| {
            h("tesseract/wots-w256-bench/msg", &[&i.to_le_bytes()])[..N]
                .try_into()
                .unwrap()
        })
        .collect();

    println!("wots_w256 bench: {ITERS} sign + {ITERS} verify iterations per parameter set, release build");
    for p in [W16, W256] {
        let pk = wots_pk(&p, &secret, &ps, &addr);

        // Sign, timing and counting.
        let mut sign_hashes = 0u64;
        let mut sigs: Vec<Vec<Node>> = Vec::with_capacity(ITERS);
        let t = Instant::now();
        for i in 0..ITERS {
            let (sig, c) = wots_sign(&p, &secret, &ps, &addr, &msgs[i % msgs.len()]);
            sign_hashes += c;
            sigs.push(sig);
        }
        let sign_elapsed = t.elapsed();

        // Verify (recover pk from sig and compare), timing and counting.
        let mut verify_hashes = 0u64;
        let t = Instant::now();
        for i in 0..ITERS {
            let (recovered, c) = wots_pk_from_sig(&p, &sigs[i], &ps, &addr, &msgs[i % msgs.len()]);
            verify_hashes += c;
            assert_eq!(recovered, Some(pk), "w={} verification failed at {i}", p.w);
        }
        let verify_elapsed = t.elapsed();

        // Encoded size: len nodes of n bytes, as in hashkes encode (each
        // part is length-prefixed with one byte in the full KES encoding;
        // the bare WOTS+ signature is len*n — that is the 560 B figure the
        // vote-aggregation note quotes for w=16).
        let encoded = p.sig_bytes();
        println!(
            "w={}: len1={} len2={} len={} sig={} B | sign mean {:.1} us ({} chain hashes/op) | verify mean {:.1} us ({} chain hashes/op)",
            p.w,
            p.len1,
            p.len2,
            p.len(),
            encoded,
            sign_elapsed.as_secs_f64() * 1e6 / ITERS as f64,
            sign_hashes / ITERS as u64,
            verify_elapsed.as_secs_f64() * 1e6 / ITERS as f64,
            verify_hashes / ITERS as u64,
        );
        if p.w == 16 {
            assert_eq!(
                encoded, 560,
                "production w=16 WOTS+ signature must be 560 B"
            );
        }
        if p.w == 256 {
            assert_eq!(encoded, 288, "w=256 WOTS+ signature must be 288 B");
        }
    }
}
