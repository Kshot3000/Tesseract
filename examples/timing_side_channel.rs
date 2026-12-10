//! Timing side-channel measurement harness (issue #172).
//!
//! Bounded, measurement-based timing check of the two paths that consume
//! secret material: `HashKesSecret::sign` and `IvrfKey::eval`. The frozen
//! pre-measurement model, controls and statistics live in
//! `bench/results/timing-side-channel.md`; the analysis is
//! `bench/model/timing_side_channel.py`. This example only measures and
//! writes raw JSONL — it changes no production code and touches no
//! `examples/bench.rs` mode.
//!
//! Usage (from the repo root):
//!   cargo run --release --example timing_side_channel -- <out.jsonl>
//!
//! Design (frozen in the results file, step-1 commit):
//! - KES phase: 8 seed classes (secret varied, public inputs identical) +
//!   3 message-length control classes (64 B / 8 KiB / 32 KiB, shared seed),
//!   interleaved round-robin, 100 warm-up signs then 1,000 measured signs at
//!   offsets 100..=1099 (the no-reuse rule allows only one strictly
//!   increasing offset sequence per key). Per class per repetition the
//!   public digit sum of the header digest is recomputed and recorded.
//! - iVRF phase: 8 seed classes (slots=1024, depth 10) + depth control
//!   (slots 64 vs 16,384, shared seed), batches of 16 `eval` calls,
//!   interleaved, 1,000 batches per class.
//! - Controls phase: crate hash `h()` over 32 B vs 4 KiB (batched like
//!   iVRF) + timer overhead (100k empty `Instant` pairs).
//! - `black_box` on inputs and outputs; every measured op's result is
//!   consumed or asserted.
//!
//! Test keys only: all seeds are derived from documented constants below.

use std::hint::black_box;
use std::io::{BufWriter, Write};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use tesseract::hash::{h, Hash};
use tesseract::hashkes::HashKesSecret;
use tesseract::ivrf::{self, IvrfKey};
use tesseract::wots::{self, Blake2b, Node, N};

const N_SAMPLES: usize = 1_000;
const KES_WARMUP: u64 = 100; // offsets 0..99; measured offsets start at 100
const MAX_PERIODS: u32 = 4;
const SLOTS_PER_PERIOD: u64 = 2_048;
const KES_SEEDS: u64 = 8;
const KES_CTRL_SEED: u64 = 100;
const CTRL_MSG_LENS: [usize; 3] = [64, 8 * 1024, 32 * 1024];

const IVRF_EPOCH: u64 = 7;
const IVRF_SLOTS: u64 = 1_024; // depth 10
const IVRF_INDEX: u64 = 42;
const IVRF_WARMUP: usize = 100;
const IVRF_CTRL_SEED: u64 = 200;
const IVRF_CTRL_SLOTS: [u64; 2] = [64, 16_384]; // depth 6 vs 14
const BATCH: usize = 16;

/// Documented test-material derivation. Not real keys: local bench seeds.
fn seed(k: u64) -> Hash {
    h("tesseract/bench-172/seed", &[&k.to_le_bytes()])
}

/// Deterministic content fill (xorshift64* stream seeded by `tag`). Message
/// content is irrelevant to the measurement (BLAKE2b has no content-dependent
/// timing); only lengths matter for the C1 control.
fn det_fill(n: usize, tag: u64) -> Vec<u8> {
    let mut s = 0x9E3779B97F4A7C15u64 ^ tag.wrapping_mul(0x2545F4914F6CDD1D);
    let mut v = Vec::with_capacity(n);
    for _ in 0..n {
        s ^= s >> 30;
        s = s.wrapping_mul(0xBF58476D1CE4E5B9);
        s ^= s >> 27;
        s = s.wrapping_mul(0x94D049BB133111EB);
        s ^= s >> 31;
        v.push(s as u8);
    }
    v
}

fn ivrf_nonce() -> Hash {
    h("tesseract/bench-172/nonce", &[])
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

struct KesClass {
    name: String,
    key: HashKesSecret,
    msg: Vec<u8>,
    /// Public covariate: sum of WOTS+ digits of the header digest per
    /// measured repetition (recomputed from public information).
    digits: Vec<u32>,
}

/// Re-derive `pub_seed` exactly as `HashKesSecret::generate` does, so the
/// digit-sum covariate matches what the key actually hashes.
fn pub_seed_of(master: &Hash) -> Node {
    h("tesseract/hkes/pub-seed", &[master])[..N]
        .try_into()
        .unwrap()
}

fn digit_sum(ps: &Node, offset: u64, msg: &[u8]) -> u32 {
    let d = wots::message_digest::<Blake2b>(ps, 0, offset, msg);
    wots::digits(&d).iter().sum()
}

fn phase_kes(w: &mut BufWriter<std::fs::File>) {
    println!("kes phase: building {} keys ...", KES_SEEDS + 3);
    let mut classes: Vec<KesClass> = Vec::new();
    // Seed classes: secret material varies, all public inputs identical.
    for k in 0..KES_SEEDS {
        let mut key = HashKesSecret::generate(&seed(k), MAX_PERIODS, SLOTS_PER_PERIOD);
        for off in 0..KES_WARMUP {
            key
                .sign(off, &det_fill(64, 1))
                .expect("warm-up sign failed");
        }
        classes.push(KesClass {
            name: format!("s{k}"),
            key,
            msg: det_fill(64, 1),
            digits: Vec::new(),
        });
    }
    // C1 control classes: one shared seed, only the message length differs.
    let ctrl_seed = seed(KES_CTRL_SEED);
    for (i, &len) in CTRL_MSG_LENS.iter().enumerate() {
        let mut key = HashKesSecret::generate(&ctrl_seed, MAX_PERIODS, SLOTS_PER_PERIOD);
        let msg = det_fill(len, 64 + i as u64);
        for off in 0..KES_WARMUP {
            key.sign(off, &msg).expect("warm-up sign failed");
        }
        classes.push(KesClass {
            name: format!("len{len}"),
            key,
            msg,
            digits: Vec::new(),
        });
    }
    // Public covariate precomputation (outside all timed regions).
    let ps_cache: Vec<Node> = classes
        .iter()
        .map(|c| match c.name.strip_prefix('s') {
            Some(k) => pub_seed_of(&seed(k.parse::<u64>().unwrap())),
            None => pub_seed_of(&ctrl_seed),
        })
        .collect();
    for (ci, c) in classes.iter_mut().enumerate() {
        for rep in 0..N_SAMPLES {
            c.digits
                .push(digit_sum(&ps_cache[ci], KES_WARMUP + rep as u64, &c.msg));
        }
    }

    println!("kes phase: measuring {} classes x {} samples ...", classes.len(), N_SAMPLES);
    for rep in 0..N_SAMPLES {
        let offset = KES_WARMUP + rep as u64;
        for c in classes.iter_mut() {
            let off = black_box(offset);
            let msg = black_box(&c.msg[..]);
            let t0 = Instant::now();
            let sig = c.key.sign(off, msg).expect("sign returned None");
            let ns = t0.elapsed().as_nanos();
            black_box(&sig);
            writeln!(
                w,
                r#"{{"phase":"kes","rep":{rep},"class":"{}","ns":{ns},"digits":{}}}"#,
                c.name, c.digits[rep]
            )
            .expect("write failed");
        }
    }
    w.flush().expect("flush failed");
}

struct IvrfClass {
    name: String,
    key: IvrfKey,
}

fn phase_ivrf(w: &mut BufWriter<std::fs::File>) {
    let nonce = ivrf_nonce();
    let mut classes: Vec<IvrfClass> = Vec::new();
    for k in 0..KES_SEEDS {
        classes.push(IvrfClass {
            name: format!("s{k}"),
            key: IvrfKey::generate(&seed(k), IVRF_EPOCH, IVRF_SLOTS),
        });
    }
    // C2 depth control: shared seed, only the tree depth differs.
    let ctrl = seed(IVRF_CTRL_SEED);
    for &slots in IVRF_CTRL_SLOTS.iter() {
        classes.push(IvrfClass {
            name: format!("d{}", ivrf::depth_for(slots)),
            key: IvrfKey::generate(&ctrl, IVRF_EPOCH, slots),
        });
    }
    // Correctness of every class's eval/verify round trip, once, untimed.
    for c in classes.iter() {
        let (out, proof) = c.key.eval(IVRF_INDEX, &nonce);
        let slots = if c.name.starts_with('s') {
            IVRF_SLOTS
        } else {
            let d: usize = c.name[1..].parse().unwrap();
            1u64 << d
        };
        assert_eq!(
            ivrf::verify(&c.key.commitment(), ivrf::depth_for(slots), IVRF_INDEX, &nonce, &proof),
            Some(out),
            "class {} eval/verify round trip failed",
            c.name
        );
        for _ in 0..IVRF_WARMUP {
            let (o, p) = c.key.eval(IVRF_INDEX, &nonce);
            black_box((&o, &p));
        }
    }

    println!("ivrf phase: measuring {} classes x {} batches ...", classes.len(), N_SAMPLES);
    for rep in 0..N_SAMPLES {
        for c in classes.iter() {
            let idx = black_box(IVRF_INDEX);
            let nce = black_box(&nonce);
            let t0 = Instant::now();
            let mut sink = 0u8;
            for _ in 0..BATCH {
                let (o, p) = c.key.eval(idx, nce);
                sink ^= black_box(o.leader[0]) ^ black_box(p.path[0][0]);
            }
            let ns = t0.elapsed().as_nanos();
            black_box(sink);
            writeln!(
                w,
                r#"{{"phase":"ivrf","rep":{rep},"class":"{}","batch_ns":{ns}}}"#,
                c.name
            )
            .expect("write failed");
        }
    }
    w.flush().expect("flush failed");
}

fn phase_controls(w: &mut BufWriter<std::fs::File>) {
    // C3: harness control — same batch structure, public work varies.
    let small = det_fill(32, 90);
    let large = det_fill(4 * 1024, 91);
    println!("controls phase: C3 + timer overhead ...");
    for rep in 0..N_SAMPLES {
        for (name, input) in [("c3-32b", small.as_slice()), ("c3-4k", large.as_slice())] {
            let data = black_box(input);
            let t0 = Instant::now();
            let mut sink = 0u8;
            for _ in 0..BATCH {
                let r = h("tesseract/bench-172/c3", &[data]);
                sink ^= r[0];
            }
            let ns = t0.elapsed().as_nanos();
            black_box(sink);
            writeln!(
                w,
                r#"{{"phase":"ctrl","rep":{rep},"class":"{name}","batch_ns":{ns}}}"#
            )
            .expect("write failed");
        }
    }
    // Timer overhead: empty Instant pairs.
    let mut total = 0u128;
    for _ in 0..100_000 {
        let t0 = black_box(Instant::now());
        let dt = Instant::now().duration_since(t0);
        total += black_box(dt).as_nanos();
    }
    writeln!(
        w,
        r#"{{"timer_overhead_ns_per_pair":{}}}"#,
        total as f64 / 100_000.0
    )
    .expect("write failed");
    w.flush().expect("flush failed");
}

fn main() {
    let out_path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "bench/results/timing-side-channel-run1.jsonl".to_string());
    let file = std::fs::File::create(&out_path).expect("create output failed");
    let mut w = BufWriter::new(file);

    let seeds: Vec<String> = (0..KES_SEEDS).map(|k| format!("\"{}\"", hex(&seed(k)))).collect();
    writeln!(
        w,
        r#"{{"meta":{{"harness":"timing_side_channel","issue":172,"timestamp_unix":{},"n_samples":{},"kes_warmup":{},"batch":{},"kes":{{"max_periods":{},"slots_per_period":{},"seeds":{},"msg_fill":"det_fill(64,1) for seed classes; det_fill(len, 64+i) for length classes","ctrl_lengths":{},"ctrl_seed":"seed({})"}},"ivrf":{{"epoch":{},"slots":{},"index":{},"nonce":"{}","ctrl_slots":{},"ctrl_seed":"seed({})"}}}}}}"#,
        unix_now(),
        N_SAMPLES,
        KES_WARMUP,
        BATCH,
        MAX_PERIODS,
        SLOTS_PER_PERIOD,
        format!("[{}]", seeds.join(",")),
        format!("[{}]", CTRL_MSG_LENS.iter().map(|l| l.to_string()).collect::<Vec<_>>().join(",")),
        KES_CTRL_SEED,
        IVRF_EPOCH,
        IVRF_SLOTS,
        IVRF_INDEX,
        hex(&ivrf_nonce()),
        format!("[{}]", IVRF_CTRL_SLOTS.iter().map(|l| l.to_string()).collect::<Vec<_>>().join(",")),
        IVRF_CTRL_SEED,
    )
    .expect("write failed");

    phase_kes(&mut w);
    phase_ivrf(&mut w);
    phase_controls(&mut w);
    println!("wrote {out_path}");
}