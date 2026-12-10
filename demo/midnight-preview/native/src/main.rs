//! Native builder for the demo's field-hash WOTS+ tree.
//!
//! The same scheme as `src/wots-field.ts` and `src/wots-tree.ts`. Every hash
//! is Midnight's `transientHash`: the Poseidon sponge of `midnight-circuits`
//! (width 3, rate 2, the input length in the capacity element), as
//! `midnight_transient_crypto::hash::transient_hash` calls it. Inputs are laid
//! out in the field encoding Compact gives the tuple types the contract
//! hashes: a `Bytes<n>` is its 31-byte little-endian chunks, highest chunk
//! first; a `Uint<64>` and a `Field` are one element each.
//!
//! Two shortcuts make it fast, neither changing a single output:
//! - the round precomputation, which `transient_hash` redoes on every call,
//!   is done once;
//! - a chain step absorbs (tag, ps, layer, period, key) before anything that
//!   varies within a key, so the sponge state after those chunks is computed
//!   once per key and each step costs 2 permutations instead of 5.
//!
//! `selfcheck` compares the sponge with `transient_hash` itself, and
//! `vectors-tree.ts` compares the tree with the JavaScript runtime and the
//! circuits before using it. Nothing here is trusted on its own.
//!
//! Usage:
//!   wots-tree-native tree <secret-hex> <ps-hex> <layer> <period> <height> [threads]
//!     prints JSON {"height":h,...,"levels":[[leaf hex...],...,[root hex]]}
//!   wots-tree-native selfcheck
//!   wots-tree-native bench <n>
use midnight_circuits::hash::poseidon::round_skips::PreComputedRoundCPU;
use midnight_circuits::hash::poseidon::permutation_cpu;
use midnight_curves::Fq as S;
use midnight_transient_crypto::curve::Fr;
use midnight_transient_crypto::hash::transient_hash;
use std::time::Instant;

const LEN: usize = 35;
const W: u64 = 16;
const CHUNK: usize = 31;
const RATE: usize = 2;
/// Elements in a chain-step input: tag (2), ps (1), layer, period, key,
/// chain, step, x.
const STEP_LEN: u64 = 9;

/// Poseidon with its round precomputation done once.
struct Sponge {
    pre: PreComputedRoundCPU<S>,
}

impl Sponge {
    fn new() -> Self {
        Sponge {
            pre: PreComputedRoundCPU::init(),
        }
    }

    fn start(len: u64) -> [S; 3] {
        [S::from(0u64), S::from(0u64), S::from(len)]
    }

    fn absorb(&self, reg: &mut [S; 3], chunk: &[S]) {
        for (r, x) in reg.iter_mut().zip(chunk) {
            *r += x;
        }
        permutation_cpu(&self.pre, reg);
    }

    /// transient_hash(xs)
    fn hash(&self, xs: &[S]) -> S {
        let mut reg = Self::start(xs.len() as u64);
        for c in xs.chunks(RATE) {
            self.absorb(&mut reg, c);
        }
        reg[0]
    }
}

fn pad32(s: &str) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[..s.len()].copy_from_slice(s.as_bytes());
    out
}

/// A `Bytes<n>` in Compact's field encoding.
fn bytes(out: &mut Vec<S>, b: &[u8]) {
    let chunks: Vec<S> = b
        .chunks(CHUNK)
        .map(|c| Fr::from_le_bytes(c).expect("a 31-byte chunk fits the field").0)
        .collect();
    out.extend(chunks.into_iter().rev());
}

fn u(x: u64) -> S {
    S::from(x)
}

fn parse_hex(s: &str) -> Vec<u8> {
    assert!(s.len() % 2 == 0, "hex has an even length");
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}

/// A field element as 0x-prefixed big-endian hex.
fn to_hex(x: S) -> String {
    let mut le = Fr(x).as_le_bytes();
    le.reverse();
    let s: String = le.iter().map(|b| format!("{b:02x}")).collect();
    let s = s.trim_start_matches('0');
    format!("0x{}", if s.is_empty() { "0" } else { s })
}

/// What every hash of one tree shares: ps, layer, period and the tags.
struct TreeCtx {
    sp: Sponge,
    ps: [u8; 16],
    layer: u64,
    period: u64,
    /// [tag, ps] for the step, compress and node tags (3 elements each).
    f: Vec<S>,
    pk: Vec<S>,
    node: Vec<S>,
}

impl TreeCtx {
    fn new(ps: [u8; 16], layer: u64, period: u64) -> Self {
        let mk = |tag: &str| {
            let mut v = Vec::new();
            bytes(&mut v, &pad32(tag));
            bytes(&mut v, &ps);
            v
        };
        TreeCtx {
            sp: Sponge::new(),
            ps,
            layer,
            period,
            f: mk("tesseract/hkes-fh/f"),
            pk: mk("tesseract/hkes-fh/wots-pk"),
            node: mk("tesseract/hkes-fh/node"),
        }
    }

    /// The sponge state after the step prefix [tag, ps, layer, period, key].
    fn step_prefix(&self, key: u64) -> [S; 3] {
        let mut reg = Sponge::start(STEP_LEN);
        let pre = [self.f[0], self.f[1], self.f[2], u(self.layer), u(self.period), u(key)];
        for c in pre.chunks(RATE) {
            self.sp.absorb(&mut reg, c);
        }
        reg
    }

    /// th_F("tesseract/hkes-fh/f", ps, [layer, period, key, chain, step], x),
    /// from the key's step prefix.
    fn step(&self, prefix: &[S; 3], chain: u64, j: u64, x: S) -> S {
        let mut reg = *prefix;
        self.sp.absorb(&mut reg, &[u(chain), u(j)]);
        self.sp.absorb(&mut reg, &[x]);
        reg[0]
    }

    /// The same step, hashed whole (for selfcheck).
    fn step_whole(&self, key: u64, chain: u64, j: u64, x: S) -> Vec<S> {
        let mut v = self.f.clone();
        v.extend_from_slice(&[u(self.layer), u(self.period), u(key), u(chain), u(j), x]);
        v
    }

    /// Chain i's secret start: [tag, secret, ps, layer, period, key, chain].
    fn secret_start(&self, secret: &[u8; 32], key: u64, chain: u64) -> S {
        let mut v = Vec::with_capacity(9);
        bytes(&mut v, &pad32("tesseract/hkes-fh/sk"));
        bytes(&mut v, secret);
        bytes(&mut v, &self.ps);
        v.extend_from_slice(&[u(self.layer), u(self.period), u(key), u(chain)]);
        self.sp.hash(&v)
    }

    /// Leaf `key`: the compressed public key of its 35 chain ends.
    fn leaf(&self, secret: &[u8; 32], key: u64) -> S {
        let prefix = self.step_prefix(key);
        let mut v = self.pk.clone();
        v.extend_from_slice(&[u(self.layer), u(self.period), u(key)]);
        for i in 0..LEN as u64 {
            let mut x = self.secret_start(secret, key, i);
            for j in 0..W - 1 {
                x = self.step(&prefix, i, j, x);
            }
            v.push(x);
        }
        self.sp.hash(&v)
    }

    /// th_F("tesseract/hkes-fh/node", ps, [layer, period, level, parent], [l, r])
    fn node(&self, level: u64, parent: u64, l: S, r: S) -> S {
        let mut v = self.node.clone();
        v.extend_from_slice(&[u(self.layer), u(self.period), u(level), u(parent), l, r]);
        self.sp.hash(&v)
    }
}

fn th(xs: &[S]) -> S {
    transient_hash(&xs.iter().map(|x| Fr(*x)).collect::<Vec<_>>()).0
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("tree") => {
            let secret: [u8; 32] = parse_hex(&args[2]).try_into().expect("a 32-byte secret");
            let ps: [u8; 16] = parse_hex(&args[3]).try_into().expect("a 16-byte ps");
            let layer: u64 = args[4].parse().unwrap();
            let period: u64 = args[5].parse().unwrap();
            let height: u32 = args[6].parse().unwrap();
            let threads: usize = args
                .get(7)
                .map(|t| t.parse().unwrap())
                .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get()));
            let n = 1usize << height;
            let t0 = Instant::now();
            let mut leaves = vec![u(0); n];
            let per = n.div_ceil(threads);
            std::thread::scope(|s| {
                for (t, part) in leaves.chunks_mut(per).enumerate() {
                    s.spawn(move || {
                        let cx = TreeCtx::new(ps, layer, period);
                        for (k, out) in part.iter_mut().enumerate() {
                            *out = cx.leaf(&secret, (t * per + k) as u64);
                        }
                    });
                }
            });
            let leaf_ms = t0.elapsed().as_millis();
            let cx = TreeCtx::new(ps, layer, period);
            let mut levels = vec![leaves];
            for lvl in 0..height as u64 {
                let prev = levels.last().unwrap();
                let next: Vec<S> = (0..prev.len() / 2)
                    .map(|k| cx.node(lvl, k as u64, prev[2 * k], prev[2 * k + 1]))
                    .collect();
                levels.push(next);
            }
            let total_ms = t0.elapsed().as_millis();
            let lv: Vec<String> = levels
                .iter()
                .map(|l| {
                    let xs: Vec<String> = l.iter().map(|x| format!("\"{}\"", to_hex(*x))).collect();
                    format!("[{}]", xs.join(","))
                })
                .collect();
            println!(
                "{{\"height\":{height},\"threads\":{threads},\"leafMs\":{leaf_ms},\"totalMs\":{total_ms},\"levels\":[{}]}}",
                lv.join(",")
            );
        }
        Some("selfcheck") => {
            // The sponge against transient_hash, for every input length up to
            // 80 and inputs that are not small integers.
            let sp = Sponge::new();
            let mut x = u(0x5eed);
            let mut checked = 0;
            for n in 0..=80usize {
                let xs: Vec<S> = (0..n)
                    .map(|i| {
                        x = sp.hash(&[x, u(i as u64)]);
                        x
                    })
                    .collect();
                assert_eq!(sp.hash(&xs), th(&xs), "sponge differs at length {n}");
                checked += 1;
            }
            // The cached step prefix against the whole step input.
            let cx = TreeCtx::new(*b"tesseract-demo-1", 1, 3);
            for key in [0u64, 1, 7, 1023, 131071] {
                let prefix = cx.step_prefix(key);
                for (chain, j) in [(0u64, 0u64), (34, 14), (17, 9)] {
                    x = sp.hash(&[x, u(key)]);
                    let whole = cx.step_whole(key, chain, j, x);
                    assert_eq!(whole.len() as u64, STEP_LEN);
                    assert_eq!(cx.step(&prefix, chain, j, x), th(&whole), "step differs");
                    checked += 1;
                }
            }
            println!("{{\"selfcheck\":\"ok\",\"checked\":{checked}}}");
        }
        Some("bench") => {
            let n: u64 = args[2].parse().unwrap();
            let cx = TreeCtx::new([7u8; 16], 1, 0);
            let prefix = cx.step_prefix(0);
            let mut x = u(1);
            let t0 = Instant::now();
            for j in 0..n {
                x = cx.step(&prefix, 0, j, x);
            }
            let fast = t0.elapsed().as_secs_f64() * 1e6 / n as f64;
            let t0 = Instant::now();
            for j in 0..n / 10 {
                x = th(&cx.step_whole(0, 0, j, x));
            }
            let plain = t0.elapsed().as_secs_f64() * 1e6 / (n / 10) as f64;
            println!("{{\"steps\":{n},\"usPerStep\":{fast:.2},\"usPerTransientHash\":{plain:.2}}}");
        }
        _ => {
            eprintln!(
                "usage: wots-tree-native tree <secret-hex> <ps-hex> <layer> <period> <height> [threads] | selfcheck | bench <n>"
            );
            std::process::exit(2);
        }
    }
}
