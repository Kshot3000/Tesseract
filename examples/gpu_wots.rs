//! Fixture and Rust baseline for the GPU WOTS+ verification experiment
//! (`bench/gpu-wots/`). Research only: synthetic, public test keys; nothing
//! here touches a real key, the chain or consensus.
//!
//! cargo run --release --example gpu_wots -- gen <count> <dir> [seed] [blake2b|sha256]
//!   Writes <dir>/in.bin (records), <dir>/want.bin (what Tesseract's own
//!   `wots::pk_from_sig` returns for each record under the selected hash,
//!   the oracle; default blake2b, issue #546 adds sha256) and
//!   <dir>/keys.bin (each signer's public key). Every 7th record is tampered
//!   (one bit of the signature or of the digest), so its implied key must
//!   differ from the signer's. Every 97th record from the 5th on is an edge
//!   case: an all-zero digest, an all-ones digest, or all-ones addresses.
//!
//! cargo run --release --example gpu_wots -- bench <dir> [reps] [blake2b|sha256]
//!   Times `pk_from_sig` over the same records on one thread and on every
//!   core, the baseline any GPU number must be read against.
//!
//! Record: ps (16) | addr 3 x u64le (24) | digest (16) | 35 chain values (560) = 616 bytes.
use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use std::time::Instant;
use tesseract::hash::h;
use tesseract::wots::{self, Blake2b, DomainHash, Node, Sha256, LEN, N};

const REC: usize = N + 24 + N + LEN * N;
const MAX: usize = 1 << 18;

/// Parse a trailing hash selector: "blake2b" (the original path) or
/// "sha256" (issue #546). Anything else dies, so a typo never silently
/// measures the wrong hash.
fn parse_hash(s: &str) -> &'static str {
    match s {
        "blake2b" => "blake2b",
        "sha256" => "sha256",
        _ => die(&format!(
            "unknown hash {s:?} (expected blake2b or sha256) — usage: gpu_wots gen <count> <dir> [seed] [blake2b|sha256] | bench <dir> [reps] [blake2b|sha256]"
        )),
    }
}

fn die(msg: &str) -> ! {
    eprintln!("gpu_wots: {msg}");
    std::process::exit(2)
}

fn node(tag: &str, seed: u64, i: u64) -> Node {
    h(tag, &[&seed.to_le_bytes(), &i.to_le_bytes()])[..N]
        .try_into()
        .unwrap()
}

struct Rec {
    ps: Node,
    addr: [u64; 3],
    msg: Node,
    sig: Vec<Node>,
}

fn parse(bytes: &[u8]) -> Vec<Rec> {
    if bytes.is_empty() || bytes.len() % REC != 0 || bytes.len() / REC > MAX {
        die("in.bin must hold 1..262144 records of 616 bytes");
    }
    bytes
        .chunks(REC)
        .map(|r| {
            let u = |k: usize| u64::from_le_bytes(r[N + 8 * k..N + 8 * k + 8].try_into().unwrap());
            Rec {
                ps: r[..N].try_into().unwrap(),
                addr: [u(0), u(1), u(2)],
                msg: r[N + 24..2 * N + 24].try_into().unwrap(),
                sig: r[2 * N + 24..]
                    .chunks(N)
                    .map(|c| c.try_into().unwrap())
                    .collect(),
            }
        })
        .collect()
}

fn verify_all<H: DomainHash>(recs: &[Rec]) -> Vec<Node> {
    recs.iter()
        .map(|r| wots::pk_from_sig::<H>(&r.sig, &r.ps, &r.addr, &r.msg).unwrap())
        .collect()
}

fn gen<H: DomainHash>(count: usize, dir: &Path, seed: u64) {
    if count == 0 || count > MAX {
        die("count must be 1..262144");
    }
    // Create the directory and pre-open every output before any
    // generation work (issue #449), without truncating: an unwritable
    // output is refused up front, and a failure on a later file can no
    // longer have already destroyed the previous fixture's earlier
    // files. This is not atomicity — a failure during the final writes
    // themselves can still leave a partial fixture.
    fs::create_dir_all(dir).unwrap_or_else(|e| die(&format!("{}: {e}", dir.display())));
    let mut outs: Vec<(&str, File)> = ["in.bin", "want.bin", "keys.bin"]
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
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let per = count.div_ceil(threads);
    let parts: Vec<(Vec<u8>, Vec<u8>, Vec<u8>)> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..threads)
            .map(|t| {
                s.spawn(move || {
                    let (mut inp, mut want, mut keys) = (vec![], vec![], vec![]);
                    for i in (t * per)..((t + 1) * per).min(count) {
                        let i = i as u64;
                        // Synthetic public test keys: the "secret" is a hash of
                        // the fixture seed, written down by this file.
                        let secret = h(
                            "bench/gpu-wots/secret",
                            &[&seed.to_le_bytes(), &i.to_le_bytes()],
                        );
                        let ps = node("bench/gpu-wots/ps", seed, i);
                        // Edge cases every 97 records (5, 6, 7 mod 97): an
                        // all-zero digest (message chains run 15 steps;
                        // checksum digits [1, 14, 0]), an all-ones digest
                        // (no message steps, 15 per checksum chain), and
                        // the largest address words.
                        let addr = if i % 97 == 7 {
                            [u64::MAX; 3]
                        } else {
                            [1, i / 4096, i % 4096]
                        };
                        let mut msg = match i % 97 {
                            5 => [0u8; N],
                            6 => [0xffu8; N],
                            _ => node("bench/gpu-wots/msg", seed, i),
                        };
                        let mut sig = wots::sign::<H>(&secret, &ps, &addr, &msg);
                        let key = wots::pk_from_sig::<H>(&sig, &ps, &addr, &msg).unwrap();
                        if i % 7 == 3 {
                            let b = (i as usize * 31) % (LEN * N + N);
                            if b < N {
                                msg[b] ^= 1 << (i % 8);
                            } else {
                                sig[(b - N) / N][(b - N) % N] ^= 1 << (i % 8);
                            }
                        }
                        inp.extend_from_slice(&ps);
                        for a in addr {
                            inp.extend_from_slice(&a.to_le_bytes());
                        }
                        inp.extend_from_slice(&msg);
                        for c in &sig {
                            inp.extend_from_slice(c);
                        }
                        want.extend_from_slice(
                            &wots::pk_from_sig::<H>(&sig, &ps, &addr, &msg).unwrap(),
                        );
                        keys.extend_from_slice(&key);
                    }
                    (inp, want, keys)
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for (k, (name, file)) in outs.iter_mut().enumerate() {
        let all: Vec<u8> = parts
            .iter()
            .flat_map(|p| [&p.0, &p.1, &p.2][k].iter().copied())
            .collect();
        // Replace through the pre-opened handle, so a shorter fixture
        // never leaves a tail of a longer previous one.
        let write = |file: &mut File| -> std::io::Result<()> {
            file.set_len(0)?;
            file.seek(SeekFrom::Start(0))?;
            file.write_all(&all)
        };
        write(file).unwrap_or_else(|e| die(&format!("{name}: {e}")));
    }
    // The tampered records must be rejected; check the fixture before use.
    let want = fs::read(dir.join("want.bin")).unwrap();
    let keys = fs::read(dir.join("keys.bin")).unwrap();
    let rejected = (0..count)
        .filter(|&i| want[16 * i..16 * i + 16] != keys[16 * i..16 * i + 16])
        .count();
    let tampered = (0..count as u64).filter(|i| i % 7 == 3).count();
    if rejected != tampered {
        die(&format!(
            "fixture: {rejected} rejected, expected {tampered}"
        ));
    }
    println!("{count} records, {tampered} tampered");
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
        die(&format!("{what} is larger than the 262144-record cap"));
    }
    fs::read(path).unwrap_or_else(|e| die(&format!("{what}: {e}")))
}

fn bench<H: DomainHash>(dir: &Path, reps: usize) {
    if !(1..=20).contains(&reps) {
        die("reps must be 1..20");
    }
    let recs = parse(&read_capped(
        &dir.join("in.bin"),
        (MAX * REC) as u64,
        "in.bin",
    ));
    let want = read_capped(&dir.join("want.bin"), (MAX * N) as u64, "want.bin");
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    // Actual workers spawned, which is below the core count for small batches.
    let per = recs.len().div_ceil(threads);
    let workers = recs.chunks(per).len();
    let mut one = vec![];
    let mut all = vec![];
    for _ in 0..reps {
        let t = Instant::now();
        let out = verify_all::<H>(&recs);
        one.push(t.elapsed().as_secs_f64());
        if out.concat() != want {
            die("single-thread output differs from want.bin");
        }
        let t = Instant::now();
        let out: Vec<Node> = std::thread::scope(|s| {
            let hs: Vec<_> = recs
                .chunks(per)
                .map(|c| s.spawn(move || verify_all::<H>(c)))
                .collect();
            hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
        });
        all.push(t.elapsed().as_secs_f64());
        if out.concat() != want {
            die("multi-thread output differs from want.bin");
        }
    }
    // One line, parsed by run.py: workers, 1-thread median s, all-core median s.
    println!("{workers} {:.9} {:.9}", median(one), median(all));
}

fn main() {
    let a: Vec<String> = tesseract::cli::args();
    let num = |s: &str| {
        s.parse::<u64>()
            .unwrap_or_else(|_| die(&format!("not a number: {s}")))
    };
    match a.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["gen", n, d] => gen::<Blake2b>(num(n) as usize, Path::new(d), 20261211),
        ["gen", n, d, s] => match parse_hash_or_seed(s) {
            Parsed::Hash("sha256") => gen::<Sha256>(num(n) as usize, Path::new(d), 20261211),
            Parsed::Hash(_) => gen::<Blake2b>(num(n) as usize, Path::new(d), 20261211),
            Parsed::Seed(seed) => gen::<Blake2b>(num(n) as usize, Path::new(d), seed),
        },
        ["gen", n, d, s, h] => match parse_hash(h) {
            "sha256" => gen::<Sha256>(num(n) as usize, Path::new(d), num(s)),
            _ => gen::<Blake2b>(num(n) as usize, Path::new(d), num(s)),
        },
        ["bench", d] => bench::<Blake2b>(Path::new(d), 5),
        ["bench", d, r] => match parse_hash_or_seed(r) {
            Parsed::Hash("sha256") => bench::<Sha256>(Path::new(d), 5),
            Parsed::Hash(_) => bench::<Blake2b>(Path::new(d), 5),
            Parsed::Seed(reps) => bench::<Blake2b>(Path::new(d), reps as usize),
        },
        ["bench", d, r, h] => match parse_hash(h) {
            "sha256" => bench::<Sha256>(Path::new(d), num(r) as usize),
            _ => bench::<Blake2b>(Path::new(d), num(r) as usize),
        },
        _ => die(
            "usage: gpu_wots gen <count> <dir> [seed] [blake2b|sha256] | bench <dir> [reps] [blake2b|sha256]",
        ),
    }
}

enum Parsed {
    Hash(&'static str),
    Seed(u64),
}

/// A trailing argument is either a hash name or a number (seed / reps);
/// a hash name wins only when it is exactly "blake2b" or "sha256".
fn parse_hash_or_seed(s: &str) -> Parsed {
    if s == "blake2b" || s == "sha256" {
        Parsed::Hash(parse_hash(s))
    } else {
        Parsed::Seed(
            s.parse::<u64>().unwrap_or_else(|_| {
                die(&format!("expected a number or blake2b/sha256, got {s:?}"))
            }),
        )
    }
}
