//! How much do bigger headers slow block diffusion? (white paper §8.1, the
//! open question on Δ under 1.6 to 2.3 KB headers; `bench/results/header-diffusion.md`)
//!
//!     cargo run --release --example diffusion
//!     cargo run --release --example diffusion -- nodes=3000 peers=20 runs=20
//!     cargo run --release --example diffusion -- latmul=0.5
//!
//! `latmul` scales every inter-region one-way latency (issue #109
//! sensitivity); the 8 ms within-region value is unchanged. The default
//! (1.0) reproduces the published figures in `bench/results/header-diffusion.md`.
//!
//! A model, not a measurement of Cardano's network. A random relay graph
//! (each node dials `peers` others) over five regions, with assumed one-way
//! latencies between them and an assumed uplink per node. A block spreads
//! header-first, as in Ouroboros network diffusion:
//!
//! 1. A node that has adopted a block announces its header to every peer;
//!    the header goes out over the node's uplink, one copy after another.
//! 2. A peer that receives a header it has not seen validates it, then
//!    asks the first announcer for the body (one-way request latency).
//! 3. The announcer sends the body over its uplink; the requester
//!    validates the body, adopts the block and announces it in turn.
//!
//! Every uplink is one FIFO queue shared by headers and bodies. The only
//! thing that changes between configurations is the header's size and
//! its validation time, so the differences between rows isolate what
//! the header costs. Everything else (latencies, bandwidths, body
//! validation time, the graph) is an assumption, stated in the output.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Regions and the share of relays in each (assumed).
const REGIONS: [(&str, f64); 5] = [
    ("Europe", 0.40),
    ("N. America east", 0.25),
    ("N. America west", 0.10),
    ("Asia", 0.15),
    ("Oceania", 0.10),
];
/// One-way latency between regions in ms (assumed: about half of typical
/// public-cloud round trips).
const LAT_MS: [[f64; 5]; 5] = [
    [8.0, 40.0, 70.0, 80.0, 130.0],
    [40.0, 8.0, 35.0, 90.0, 100.0],
    [70.0, 35.0, 8.0, 55.0, 70.0],
    [80.0, 90.0, 55.0, 8.0, 60.0],
    [130.0, 100.0, 70.0, 60.0, 8.0],
];

struct Config {
    name: &'static str,
    header_bytes: f64,
    header_verify_ms: f64,
}

#[derive(Clone, Copy, PartialEq, PartialOrd)]
struct T(f64);
impl Eq for T {}
#[allow(clippy::derive_ord_xor_partial_ord)]
impl Ord for T {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.0.partial_cmp(&o.0).unwrap()
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Ev {
    /// Header from `from` arrives at `to`.
    Header { to: usize, from: usize },
    /// Body request from `to` arrives at `from`.
    Request { from: usize, to: usize },
    /// Body arrives at `to`.
    Body { to: usize },
}

struct Net {
    region: Vec<usize>,
    uplink_mbps: Vec<f64>,
    peers: Vec<Vec<usize>>,
}

/// `None` when the shape cannot be built as stated (issue #251): a node
/// must add `dial` new distinct links, but inbound links from earlier
/// nodes can leave it fewer than `dial` unlinked nodes — the rejection
/// loop below then never finishes (`nodes=3 peers=2` spun forever).
/// Refusing beats silently dialling fewer peers than the printed model
/// claims. The check fires only where the old code never terminated, so
/// every shape that used to finish builds the identical graph.
fn build(n: usize, dial: usize, slow_share: f64, slow_mbps: f64, rng: &mut Rng) -> Option<Net> {
    let region = (0..n)
        .map(|_| {
            let mut x = rng.unit();
            REGIONS
                .iter()
                .position(|(_, w)| {
                    x -= w;
                    x < 0.0
                })
                .unwrap_or(REGIONS.len() - 1)
        })
        .collect();
    // Uplinks (assumed): `slow_share` of relays at `slow_mbps`, the rest
    // split between 100 Mbit/s and 1 Gbit/s.
    let uplink_mbps = (0..n)
        .map(|_| {
            let x = rng.unit();
            if x < slow_share {
                slow_mbps
            } else if x < slow_share + (1.0 - slow_share) / 2.0 {
                100.0
            } else {
                1000.0
            }
        })
        .collect();
    let mut peers = vec![Vec::new(); n];
    for u in 0..n {
        if n - 1 - peers[u].len() < dial {
            return None;
        }
        let mut k = 0;
        while k < dial {
            let v = rng.below(n);
            if v != u && !peers[u].contains(&v) {
                peers[u].push(v);
                peers[v].push(u);
                k += 1;
            }
        }
    }
    Some(Net {
        region,
        uplink_mbps,
        peers,
    })
}

/// Transmission time in ms. The division order matters (issue #255):
/// `bytes * 8.0 / (mbps * 1000.0)` overflows the denominator for a
/// huge finite `slowmbps` (1e308) and silently reports every
/// transmission as 0 ms; this order keeps the tiny finite value.
fn tx_ms(bytes: f64, mbps: f64) -> f64 {
    bytes * 8.0 / 1000.0 / mbps
}

/// Whether every relay can reach every other. Checked explicitly so a
/// disconnected seed-7 graph (`nodes=19 peers=1`) is not conflated
/// with float overflow in one assert (issue #255).
fn connected(net: &Net) -> bool {
    let mut seen = vec![false; net.peers.len()];
    let mut stack = vec![0];
    seen[0] = true;
    while let Some(u) = stack.pop() {
        for &v in &net.peers[u] {
            if !seen[v] {
                seen[v] = true;
                stack.push(v);
            }
        }
    }
    seen.iter().all(|&x| x)
}

/// Adoption time (ms after forging) of every node for one block forged
/// at `origin`. `lat_ms` holds the (possibly scaled) one-way region
/// latencies; `LAT_MS` is the unscaled assumption.
fn diffuse(
    net: &Net,
    origin: usize,
    c: &Config,
    body_bytes: f64,
    body_verify_ms: f64,
    lat_ms: &[[f64; 5]; 5],
) -> Vec<f64> {
    let n = net.peers.len();
    let lat = |a: usize, b: usize| lat_ms[net.region[a]][net.region[b]];
    let tx = |node: usize, bytes: f64| tx_ms(bytes, net.uplink_mbps[node]);
    let mut adopted = vec![f64::INFINITY; n];
    let mut seen = vec![false; n];
    let mut uplink_free = vec![0.0f64; n];
    let mut q: BinaryHeap<Reverse<(T, Ev)>> = BinaryHeap::new();
    let announce = |u: usize, t: f64, up: &mut Vec<f64>, q: &mut BinaryHeap<Reverse<(T, Ev)>>| {
        for &v in &net.peers[u] {
            let start = up[u].max(t);
            up[u] = start + tx(u, c.header_bytes);
            q.push(Reverse((
                T(up[u] + lat(u, v)),
                Ev::Header { to: v, from: u },
            )));
        }
    };
    adopted[origin] = 0.0;
    seen[origin] = true;
    announce(origin, 0.0, &mut uplink_free, &mut q);
    while let Some(Reverse((T(t), ev))) = q.pop() {
        match ev {
            Ev::Header { to, from } => {
                if seen[to] {
                    continue;
                }
                seen[to] = true;
                let asked = t + c.header_verify_ms;
                q.push(Reverse((
                    T(asked + lat(to, from)),
                    Ev::Request { from, to },
                )));
            }
            Ev::Request { from, to } => {
                let start = uplink_free[from].max(t);
                uplink_free[from] = start + tx(from, body_bytes);
                q.push(Reverse((
                    T(uplink_free[from] + lat(from, to)),
                    Ev::Body { to },
                )));
            }
            Ev::Body { to } => {
                let at = t + body_verify_ms;
                adopted[to] = at;
                announce(to, at, &mut uplink_free, &mut q);
            }
        }
    }
    adopted
}

fn centile(sorted: &[f64], p: f64) -> f64 {
    sorted[((sorted.len() - 1) as f64 * p).round() as usize]
}

/// Strict `key=value` parsing (issue #249, the #210 rules): unknown,
/// duplicate, shapeless or empty arguments exit 2 before any work.
/// Every value used to be read as f64 and cast, so `nodes=60.9` ran 60,
/// unknown keys were ignored, duplicates were shadowed first-wins, and
/// `slow=1.5 latmul=-1` printed a table for 150% slow uplinks at
/// negative latency.
fn parse_args() -> Vec<(String, String)> {
    const KEYS: [&str; 6] = ["nodes", "peers", "runs", "slow", "slowmbps", "latmul"];
    let mut out: Vec<(String, String)> = Vec::new();
    for a in std::env::args().skip(1) {
        let Some((k, v)) = a.split_once('=') else {
            eprintln!(
                "unknown argument {a} — expected key=value ({})",
                KEYS.join(", ")
            );
            std::process::exit(2);
        };
        if !KEYS.contains(&k) {
            eprintln!(
                "unknown argument {a} — expected key=value ({})",
                KEYS.join(", ")
            );
            std::process::exit(2);
        }
        if v.is_empty() {
            eprintln!("{a} — value must be non-empty");
            std::process::exit(2);
        }
        if out.iter().any(|(seen, _)| seen == k) {
            eprintln!("duplicate {k}= — give it once");
            std::process::exit(2);
        }
        out.push((k.to_string(), v.to_string()));
    }
    out
}

fn arg<'a>(name: &str, default: &'a str, args: &'a [(String, String)]) -> &'a str {
    args.iter()
        .find(|(k, _)| k == name)
        .map_or(default, |(_, v)| v.as_str())
}

fn count(name: &str, v: &str) -> usize {
    match v.parse::<usize>() {
        Ok(n) if n >= 1 => n,
        _ => {
            eprintln!("{name}={v} — expected an integer of at least 1");
            std::process::exit(2);
        }
    }
}

fn real(name: &str, v: &str) -> f64 {
    match v.parse::<f64>() {
        Ok(x) if x.is_finite() => x,
        _ => {
            eprintln!("{name}={v} — expected a finite number");
            std::process::exit(2);
        }
    }
}

/// Issue #397: a well-formed count whose per-item `Vec` cannot exist
/// (a `Vec` holds at most `isize::MAX` bytes) used to panic with
/// capacity overflow, exit 101. Representability only, derived from
/// the element type the count sizes — no cap on merely large runs.
fn check_representable(name: &str, n: usize, elem: usize) {
    if elem > 0 && n > isize::MAX as usize / elem {
        eprintln!("{name}={n} — {n} items of {elem} bytes cannot fit a Vec");
        std::process::exit(2);
    }
}

fn main() {
    let args = parse_args();
    let n = count("nodes", arg("nodes", "3000", &args));
    let dial = count("peers", arg("peers", "10", &args));
    let runs = count("runs", arg("runs", "20", &args));
    let slow = real("slow", arg("slow", "0.2", &args));
    let slow_mbps = real("slowmbps", arg("slowmbps", "20", &args));
    // Sensitivity (issue #109): `latmul` scales every inter-region one-way
    // latency; the 8 ms within-region value is unchanged. 1.0 (default)
    // reproduces the published figures.
    let latmul = real("latmul", arg("latmul", "1", &args));
    // Degenerate shapes refuse instead of panicking or printing a table
    // no run produced. A graph dense enough that inbound links leave a
    // node fewer than `peers` new peers is refused by `build` below
    // (issue #251); it used to spin there forever.
    if n < 2 || dial >= n {
        eprintln!("nodes={n} peers={dial} — need at least 2 nodes and peers < nodes");
        std::process::exit(2);
    }
    if !(0.0..=1.0).contains(&slow) {
        eprintln!("slow={slow} — a share of relays, expected 0 to 1");
        std::process::exit(2);
    }
    if slow_mbps <= 0.0 || latmul < 0.0 {
        eprintln!("slowmbps={slow_mbps} latmul={latmul} — bandwidth must be positive, latency scale non-negative");
        std::process::exit(2);
    }
    let lat_ms: [[f64; 5]; 5] = if latmul == 1.0 {
        LAT_MS
    } else {
        let mut m = LAT_MS;
        for (i, row) in m.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                if i != j {
                    *cell *= latmul;
                }
            }
        }
        m
    };
    // Finite arguments are not enough (issue #255, the float sibling of
    // #253's u64 wraps): `latmul=1e308` is finite, but the scaled
    // latencies are not, and the old code panicked on the resulting
    // infinite adoption times after printing the model header.
    // Representability only — no cap on any finite latency.
    if lat_ms.iter().flatten().any(|x| !x.is_finite()) {
        eprintln!("latmul={latmul:?} — scaled inter-region latencies are not finite in f64");
        std::process::exit(2);
    }
    check_representable("nodes", n, std::mem::size_of::<Vec<usize>>());
    check_representable("runs", runs, std::mem::size_of::<usize>());
    // Header validation times: Tesseract's are measured on one core
    // (bench/results/parallel-sync.md, in-order apply_block); Praos's is
    // an assumption of the same order (Ed25519 + ECVRF + KES).
    let configs = [
        Config {
            name: "Praos today (~0.9 KB, assumed 0.3 ms check)",
            header_bytes: 900.0,
            header_verify_ms: 0.3,
        },
        Config {
            name: "Tesseract anchored (1,598 B, 0.065 ms)",
            header_bytes: 1598.0,
            header_verify_ms: 0.065,
        },
        Config {
            name: "Tesseract hash KES (2,280 B, 0.121 ms)",
            header_bytes: 2280.0,
            header_verify_ms: 0.121,
        },
        Config {
            name: "ML-DSA-44 KES (4,693 B, ~0.15 ms)",
            header_bytes: 4693.0,
            header_verify_ms: 0.15,
        },
        Config {
            name: "CIP draft estimate (~6 KB, ~0.15 ms)",
            header_bytes: 6000.0,
            header_verify_ms: 0.15,
        },
    ];
    // Built once, before any output: both tables always used the same
    // seed-7 graph and origins, and a shape `build` refuses (#251) must
    // exit 2 with no report, not after printing the model header.
    let mut rng = Rng(7);
    let Some(net) = build(n, dial, slow, slow_mbps, &mut rng) else {
        eprintln!(
            "nodes={n} peers={dial} — too dense: inbound links leave a relay fewer than {dial} new peers to dial"
        );
        std::process::exit(2);
    };
    let origins: Vec<usize> = (0..runs).map(|_| rng.below(n)).collect();
    if !connected(&net) {
        eprintln!("nodes={n} peers={dial} — the seed-7 graph is disconnected, so no block reaches every relay");
        std::process::exit(2);
    }
    let tables = [
        ("full 90 KB blocks", 90_000.0, 50.0),
        ("empty blocks (header-bound)", 1_000.0, 5.0),
    ];
    // Transmission boundary (issue #255): the largest header or body
    // over every uplink actually in the graph must take finite time.
    // Only `slowmbps` can fail this (the other uplinks are fixed), and
    // an unused `slowmbps` (`slow=0`) is not refused.
    let max_bytes = configs
        .iter()
        .map(|c| c.header_bytes)
        .chain(tables.iter().map(|&(_, b, _)| b))
        .fold(0.0f64, f64::max);
    if net
        .uplink_mbps
        .iter()
        .any(|&mbps| !tx_ms(max_bytes, mbps).is_finite())
    {
        eprintln!("slowmbps={slow_mbps:?} — transmission times are not finite in f64");
        std::process::exit(2);
    }
    // Both tables are computed before anything prints (issue #255):
    // finite latencies and transmission times can still overflow when
    // queued and accumulated over hops (`latmul=1e306`), and that must
    // exit 2 with no report, not panic after the model header or print
    // inf/NaN rows. No arbitrary cap: refusal is by finiteness of
    // the model's adoption and derived times, not argument size.
    let non_finite = || -> ! {
        eprintln!(
            "nodes={n} peers={dial} runs={runs} slow={slow:?} slowmbps={slow_mbps:?} \
             latmul={latmul:?} — diffusion times are not finite in f64; \
             refusing instead of printing inf/NaN"
        );
        std::process::exit(2);
    };
    let mut report = Vec::new();
    for (label, body_bytes, body_ms) in tables {
        let mut rows = Vec::new();
        let mut base95 = None;
        for c in &configs {
            let mut means = [0.0; 4];
            for &o in &origins {
                let mut t = diffuse(&net, o, c, body_bytes, body_ms, &lat_ms);
                if t.iter().any(|x| !x.is_finite()) {
                    non_finite();
                }
                t.sort_by(f64::total_cmp);
                // Divide before summing: finite adoptions whose sum
                // over runs overflowed used to print inf means and a
                // NaN delta at exit 0 (`runs=20 latmul=1e305`).
                for (m, p) in means.iter_mut().zip([0.5, 0.9, 0.95, 0.99]) {
                    *m += centile(&t, p) / runs as f64;
                }
            }
            let b = *base95.get_or_insert(means[2]);
            let delta = (means[2] - b) / b * 100.0;
            if means.iter().any(|x| !x.is_finite()) || !delta.is_finite() {
                non_finite();
            }
            rows.push((c.name, means, delta));
        }
        report.push((label, rows));
    }
    println!(
        "Header-first diffusion model: {n} relays, each dials {dial} peers (about {} links each), \
         {runs} blocks from random origins, same graph and origins for every row.",
        2 * dial
    );
    let lat_note = if latmul == 1.0 {
        String::new()
    } else {
        format!("; inter-region latency scaled x{latmul} (8 ms within a region unchanged)")
    };
    println!(
        "Assumed: regions {:?}; one-way latency 8 ms within a region, 35 to 130 ms between\
         {lat_note}; uplinks {:.0}% at {slow_mbps} Mbit/s, the rest half 100 Mbit/s, half 1 Gbit/s; \
         body validation 50 ms (full block), 5 ms (empty).\n",
        REGIONS.map(|(r, _)| r),
        slow * 100.0
    );
    for (label, rows) in report {
        println!(
            "{label}: time until a share of relays has adopted the block, ms (mean over blocks)"
        );
        println!(
            "{:<48} {:>8} {:>8} {:>8} {:>8}  {:>9}",
            "header", "p50", "p90", "p95", "p99", "Δp95"
        );
        for (name, m, delta) in rows {
            println!(
                "{:<48} {:>8.1} {:>8.1} {:>8.1} {:>8.1}  {:>+8.1}%",
                name, m[0], m[1], m[2], m[3], delta
            );
        }
        println!();
    }
}
