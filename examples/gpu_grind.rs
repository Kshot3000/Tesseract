//! Fixture and Rust oracle for the grinding-rate experiment
//! (`bench/gpu-grind/`, `docs/alien-gpu-plan.md` Stage 3c). Research only:
//! every value here is synthetic and derived from a public seed; nothing
//! touches a real key, the chain or consensus.
//!
//! What it models: an attacker that can choose between candidate epoch
//! nonces (by withholding or reordering its blocks before the nonce cutoff)
//! scores each candidate by counting the slots its own pool would lead in
//! the next epoch. One score is `slots` evaluations of
//! `h("tesseract/ivrf/leader", [commitment, v_i, nonce, i])` (161 framed
//! bytes, 2 BLAKE2b compressions) against the pool's stake threshold.
//!
//! cargo run --release --example gpu_grind -- gen <candidates> <slots> <dir> [seed]
//!   Writes <dir>/in.bin and <dir>/want.bin. want.bin is decided by
//!   Tesseract's own `leader::is_leader_exact` on every output, for stake
//!   10%, 20% and 30% at f = 1/20: three u32le leader counts per candidate.
//!   in.bin carries, per stake level, the 256-bit boundary `T` such that
//!   `is_leader_exact(y) == (y < T)`; `gen` finds it by bisection, pins
//!   `T - 1` and `T` against `is_leader_exact`, and then refuses the
//!   fixture unless comparing with `T` gives the same count as the exact
//!   check for every candidate. The pool is a real `IvrfKey` built from
//!   the public seed, and `gen` checks the framing used here against
//!   `IvrfKey::eval` at every slot.
//!
//! cargo run --release --example gpu_grind -- bench <dir> [reps]
//!   Times the same scoring with the boundary compare, on one thread (one
//!   candidate) and across cores (all candidates): the CPU attacker any
//!   GPU number must be read against. Output is checked against want.bin.
//!
//! in.bin: slots u64le | candidates u64le | commitment (32) |
//!         3 boundaries, big-endian (96) | slots x v (32) | candidates x nonce (32).
use num_bigint::{BigInt, Sign};
use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use std::time::Instant;
use tesseract::hash::{h, Hash};
use tesseract::ivrf::IvrfKey;
use tesseract::leader::{is_leader_exact, neg_ln_one_minus};

const HEAD: usize = 16 + 32 + 96;
const MAX_SLOTS: u64 = 1 << 20;
const MAX_WORK: u64 = 1 << 28;
/// Stake levels scored, as stake out of `TOTAL`; f = `COEFF`.
const STAKES: [u64; 3] = [10, 20, 30];
const TOTAL: u64 = 100;
const COEFF: (u64, u64) = (1, 20);

fn die(msg: &str) -> ! {
    eprintln!("gpu_grind: {msg}");
    std::process::exit(2)
}

fn checked_sizes(cands: u64, slots: u64) {
    if slots == 0 || slots > MAX_SLOTS {
        die("slots must be 1..1048576");
    }
    if cands == 0 || cands.checked_mul(slots).is_none_or(|w| w > MAX_WORK) {
        die("candidates must be at least 1 and candidates x slots at most 268435456");
    }
}

/// The leader output, exactly `ivrf::outputs(..).leader` (private there;
/// `gen` pins this copy against `IvrfKey::eval` at every slot).
fn leader_output(commitment: &Hash, v: &Hash, nonce: &Hash, index: u64) -> Hash {
    h(
        "tesseract/ivrf/leader",
        &[commitment, v, nonce, &index.to_le_bytes()],
    )
}

/// The smallest `T` in `[0, 2^256]` with `is_leader_exact(T) == false`,
/// as 32 big-endian bytes. `is_leader_exact` is monotone in its output
/// (a larger output gives a larger `q`, and `lt_exp` decides at the first
/// term that separates), so `y < T` is the same predicate. Both sides of
/// the boundary are pinned here, and `gen` re-checks every count.
fn boundary(c: &BigInt, stake: u64) -> Hash {
    let leads = |y: &BigInt| {
        let (_, b) = y.to_bytes_be();
        let mut out = [0u8; 32];
        out[32 - b.len()..].copy_from_slice(&b);
        is_leader_exact(&out, c, stake, TOTAL)
    };
    let (mut lo, mut hi) = (BigInt::from(0u8), (BigInt::from(1u8) << 256) - 1);
    if !leads(&lo) || leads(&hi) {
        die("leader check is not leader at 0 and non-leader at 2^256 - 1");
    }
    // Invariant: leads(lo), !leads(hi).
    while &hi - &lo > BigInt::from(1u8) {
        let mid = (&lo + &hi) >> 1;
        if leads(&mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let (sign, b) = hi.to_bytes_be();
    assert!(sign == Sign::Plus && b.len() <= 32);
    let mut out = [0u8; 32];
    out[32 - b.len()..].copy_from_slice(&b);
    out
}

struct Fixture {
    slots: u64,
    cands: u64,
    commitment: Hash,
    bounds: [Hash; 3],
    body: Vec<u8>,
}

impl Fixture {
    fn v(&self, i: u64) -> &Hash {
        self.body[32 * i as usize..][..32].try_into().unwrap()
    }
    fn nonce(&self, k: u64) -> &Hash {
        self.body[32 * (self.slots + k) as usize..][..32]
            .try_into()
            .unwrap()
    }
    /// Leader counts of candidate `k` at the three stake levels.
    fn score(&self, k: u64, exact: Option<&BigInt>) -> [u32; 3] {
        let mut n = [0u32; 3];
        for i in 0..self.slots {
            let y = leader_output(&self.commitment, self.v(i), self.nonce(k), i);
            for t in 0..3 {
                let leads = match exact {
                    Some(c) => is_leader_exact(&y, c, STAKES[t], TOTAL),
                    None => y < self.bounds[t],
                };
                n[t] += leads as u32;
            }
        }
        n
    }
    /// Scores of candidates `from..to` across `threads` workers, in order.
    fn scores(
        &self,
        from: u64,
        to: u64,
        threads: usize,
        exact: Option<&BigInt>,
    ) -> (usize, Vec<u8>) {
        let ks: Vec<u64> = (from..to).collect();
        let per = ks.len().div_ceil(threads).max(1);
        let workers = ks.chunks(per).len();
        let out = std::thread::scope(|s| {
            let hs: Vec<_> = ks
                .chunks(per)
                .map(|c| {
                    s.spawn(move || {
                        c.iter()
                            .flat_map(|&k| self.score(k, exact))
                            .flat_map(u32::to_le_bytes)
                            .collect::<Vec<u8>>()
                    })
                })
                .collect();
            hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
        });
        (workers, out)
    }
}

fn parse(bytes: Vec<u8>) -> Fixture {
    if bytes.len() < HEAD {
        die("in.bin is shorter than its 144-byte header");
    }
    let u = |o: usize| u64::from_le_bytes(bytes[o..o + 8].try_into().unwrap());
    let (slots, cands) = (u(0), u(8));
    checked_sizes(cands, slots);
    if bytes.len() as u64 != HEAD as u64 + 32 * (slots + cands) {
        die("in.bin length does not match its header");
    }
    let hash = |o: usize| -> Hash { bytes[o..o + 32].try_into().unwrap() };
    Fixture {
        slots,
        cands,
        commitment: hash(16),
        bounds: [hash(48), hash(80), hash(112)],
        body: bytes[HEAD..].to_vec(),
    }
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

fn gen(cands: u64, slots: u64, dir: &Path, seed: u64) {
    checked_sizes(cands, slots);
    // Pre-open both outputs before any work, without truncating, so an
    // unwritable output is refused before a previous fixture is touched
    // (the gpu_wots rule, issue #449).
    fs::create_dir_all(dir).unwrap_or_else(|e| die(&format!("{}: {e}", dir.display())));
    let mut outs: Vec<(&str, File)> = ["in.bin", "want.bin"]
        .iter()
        .map(|name| {
            let path = dir.join(name);
            let file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .open(&path)
                .unwrap_or_else(|e| die(&format!("{}: {e}", path.display())));
            (*name, file)
        })
        .collect();
    let c = neg_ln_one_minus(COEFF.0, COEFF.1);
    let s = seed.to_le_bytes();
    // Synthetic and public by construction: a real iVRF key whose master
    // seed is a hash of the fixture seed written down in this file. Its
    // slot values are secret-shaped, but no real key is involved.
    let key = IvrfKey::generate(&h("bench/gpu-grind/master", &[&s]), 1, slots);
    let commitment = key.commitment();
    let nonce = |k: u64| h("bench/gpu-grind/nonce", &[&s, &k.to_le_bytes()]);
    let mut bytes = Vec::with_capacity(HEAD + 32 * (slots + cands) as usize);
    bytes.extend_from_slice(&slots.to_le_bytes());
    bytes.extend_from_slice(&cands.to_le_bytes());
    bytes.extend_from_slice(&commitment);
    for stake in STAKES {
        bytes.extend_from_slice(&boundary(&c, stake));
    }
    for i in 0..slots {
        let (out, proof) = key.eval(i, &nonce(0));
        if leader_output(&commitment, &proof.value, &nonce(0), i) != out.leader {
            die("leader framing differs from IvrfKey::eval; no fixture written");
        }
        bytes.extend_from_slice(&proof.value);
    }
    for k in 0..cands {
        bytes.extend_from_slice(&nonce(k));
    }
    let fx = parse(bytes.clone());
    let (_, want) = fx.scores(0, cands, threads(), Some(&c));
    // The boundary compare is what the probes run. It must give exactly
    // the exact check's counts on this fixture, or there is no fixture.
    let (_, fast) = fx.scores(0, cands, threads(), None);
    if fast != want {
        die("boundary compare disagrees with is_leader_exact; no fixture written");
    }
    for ((name, file), data) in outs.iter_mut().zip([&bytes, &want]) {
        let write = |file: &mut File| -> std::io::Result<()> {
            file.set_len(0)?;
            file.seek(SeekFrom::Start(0))?;
            file.write_all(data)
        };
        write(file).unwrap_or_else(|e| die(&format!("{name}: {e}")));
    }
    println!("{cands} candidates, {slots} slots");
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let m = v.len() / 2;
    if v.len() % 2 == 1 {
        v[m]
    } else {
        (v[m - 1] + v[m]) / 2.0 // as statistics.median
    }
}

/// Refuse an oversized file from its metadata, before allocating for it.
fn read_capped(path: &Path, max: u64, what: &str) -> Vec<u8> {
    let len = fs::metadata(path)
        .unwrap_or_else(|e| die(&format!("{what}: {e}")))
        .len();
    if len > max {
        die(&format!("{what} is larger than any valid fixture"));
    }
    fs::read(path).unwrap_or_else(|e| die(&format!("{what}: {e}")))
}

fn bench(dir: &Path, reps: usize) {
    if !(1..=20).contains(&reps) {
        die("reps must be 1..20");
    }
    let max_in = HEAD as u64 + 32 * (MAX_SLOTS + MAX_WORK);
    let fx = parse(read_capped(&dir.join("in.bin"), max_in, "in.bin"));
    let want = read_capped(&dir.join("want.bin"), 12 * MAX_WORK, "want.bin");
    if want.len() as u64 != 12 * fx.cands {
        die("want.bin does not hold three counts per candidate");
    }
    let (mut one, mut all, mut workers) = (vec![], vec![], 0);
    for _ in 0..reps {
        // One thread scores candidate 0 only: at full size one candidate is
        // 432,000 evaluations, and the rate per candidate is what is read.
        let t = Instant::now();
        let (_, out) = fx.scores(0, 1, 1, None);
        one.push(t.elapsed().as_secs_f64());
        if out != want[..12] {
            die("single-thread output differs from want.bin");
        }
        let t = Instant::now();
        let (w, out) = fx.scores(0, fx.cands, threads(), None);
        all.push(t.elapsed().as_secs_f64());
        workers = w;
        if out != want {
            die("multi-thread output differs from want.bin");
        }
    }
    // One line, parsed by run.py: workers, seconds for ONE candidate on one
    // thread (median), seconds for ALL candidates on `workers` threads.
    println!("{workers} {:.9} {:.9}", median(one), median(all));
}

fn main() {
    let a: Vec<String> = tesseract::cli::args();
    let num = |s: &str| {
        s.parse::<u64>()
            .unwrap_or_else(|_| die(&format!("not a number: {s}")))
    };
    match a.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["gen", k, n, d] => gen(num(k), num(n), Path::new(d), 20261223),
        ["gen", k, n, d, s] => gen(num(k), num(n), Path::new(d), num(s)),
        ["bench", d] => bench(Path::new(d), 5),
        ["bench", d, r] => bench(Path::new(d), num(r) as usize),
        _ => die("usage: gpu_grind gen <candidates> <slots> <dir> [seed] | bench <dir> [reps]"),
    }
}
