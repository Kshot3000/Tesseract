//! Write the test vectors the WebAssembly light client is checked against.
//!
//!     cargo run --release --bin vectors -- <out-dir> [--mainnet]
//!
//! For each KES construction (`anchored`, `wots`), `<out-dir>/<kes>/`
//! gets a simulated chain at the small test parameters:
//!
//! - `genesis.bin`: the encoded genesis (`Genesis::encode`);
//! - `blocks.bin`: every block, each as a u32 LE length and `encode_block`;
//! - `bad-registration.bin`: a block for the tip's next leader slot whose
//!   header is valid but whose body registers a commitment for a pool that
//!   does not exist, so the ledger refuses it after checking the header;
//! - `next.bin`: an honest block on the same tip, for a later slot;
//! - `expected.json`: what the native ledger reached, and how long it took.
//!
//! With `--mainnet`, `<out-dir>/mainnet.json` also gets one of each
//! primitive at Cardano-mainnet sizes (64 KES periods of 129,600 slots,
//! 432,000-slot epochs), for timing verification in a browser. Building the
//! hash-KES key takes about 17 s.
//!
//! Every key here comes from a fixed seed: test material only.

use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write as IoWrite};
use std::path::{Path, PathBuf};
use std::time::Instant;

use tesseract::block::{ColdKey, Registration};
use tesseract::genesis::{simulate, Simulation};
use tesseract::hash::Hash;
use tesseract::hashkes::HashKesSecret;
use tesseract::ivrf::{self, IvrfKey};
use tesseract::kes::KesScheme;
use tesseract::params::Params;
use tesseract::scheme::{self, Era};
use tesseract::wire;

fn hex(b: &[u8]) -> String {
    b.iter().fold(String::new(), |mut s, x| {
        write!(s, "{x:02x}").unwrap();
        s
    })
}

/// One output, pre-opened before any generation work (issue #455).
struct Out {
    path: PathBuf,
    file: File,
}

/// The five outputs of one chain directory.
struct ChainOuts {
    genesis: Out,
    blocks: Out,
    bad_registration: Out,
    next: Out,
    expected: Out,
}

fn die(msg: String) -> ! {
    eprintln!("vectors: {msg}");
    std::process::exit(2)
}

/// Open `path` for writing without truncating it: an unwritable output
/// is refused up front, exit 2 naming the path, while the previous
/// vector set is still intact. This is not atomicity — a failure
/// during the final writes themselves can still leave a partial set,
/// and a refusal may have created earlier missing outputs empty.
fn preopen(path: PathBuf) -> Out {
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .unwrap_or_else(|e| die(format!("{}: {e}", path.display())));
    Out { path, file }
}

fn chain_outs(dir: &Path) -> ChainOuts {
    fs::create_dir_all(dir).unwrap_or_else(|e| die(format!("{}: {e}", dir.display())));
    ChainOuts {
        genesis: preopen(dir.join("genesis.bin")),
        blocks: preopen(dir.join("blocks.bin")),
        bad_registration: preopen(dir.join("bad-registration.bin")),
        next: preopen(dir.join("next.bin")),
        expected: preopen(dir.join("expected.json")),
    }
}

/// Replace through the pre-opened handle, so a shorter regeneration
/// never leaves a tail of a longer previous file.
fn write_out(out: &mut Out, bytes: &[u8]) {
    let write = |file: &mut File| -> std::io::Result<()> {
        file.set_len(0)?;
        file.seek(SeekFrom::Start(0))?;
        file.write_all(bytes)
    };
    write(&mut out.file).unwrap_or_else(|e| die(format!("{}: {e}", out.path.display())));
}

fn chain(outs: &mut ChainOuts, kes: KesScheme) {
    let params = Params::small().with_kes(kes);
    let Simulation {
        genesis,
        blocks,
        mut forgers,
        state,
    } = simulate(&params, 4, 3, 90);
    write_out(&mut outs.genesis, &genesis.encode().unwrap());
    let mut all = Vec::new();
    for b in &blocks {
        let e = wire::encode_block(b);
        all.extend_from_slice(&(e.len() as u32).to_le_bytes());
        all.extend_from_slice(&e);
    }
    write_out(&mut outs.blocks, &all);

    // The native time to rebuild and validate, for comparison.
    let t = Instant::now();
    let mut native = genesis.ledger().unwrap();
    for b in &blocks {
        native.apply_block(b).unwrap();
    }
    let native_ms = t.elapsed().as_secs_f64() * 1e3;
    let (tip, block_no, tip_slot) = native.tip().unwrap();
    assert_eq!(native.tip(), state.tip());
    let epoch = params.epoch_of(tip_slot) + 1;
    let nonce = native.clone().nonce_for(epoch);

    // A block with a good header and a bad registration, then an honest
    // one on the same tip for a later slot.
    // A real certificate, filed under a pool that does not exist.
    let opcert = genesis.pools[0]
        .registrations
        .iter()
        .find_map(|r| match r {
            Registration::OpCert { opcert, .. } => Some(opcert.clone()),
            _ => None,
        })
        .unwrap();
    let bogus = Registration::OpCert {
        pool: [0xee; 32],
        opcert,
    };
    let mut forged = Vec::new();
    let mut slot = tip_slot;
    while forged.len() < 2 {
        slot += 1;
        let Some(i) = (0..forgers.len())
            .find(|&i| forgers[i].check_leader(&mut state.clone(), slot).is_some())
        else {
            continue;
        };
        let regs = if forged.is_empty() {
            vec![bogus.clone()]
        } else {
            vec![]
        };
        if let Some(b) = forgers[i].forge_block(&mut state.clone(), slot, regs) {
            forged.push(b);
        }
    }
    let refused = state.clone().apply_block(&forged[0]).unwrap_err();
    state.clone().apply_block(&forged[1]).unwrap();
    write_out(&mut outs.bad_registration, &wire::encode_block(&forged[0]));
    write_out(&mut outs.next, &wire::encode_block(&forged[1]));
    let next_hash = forged[1].header.hash();

    let json = format!(
        "{{\n  \"kes\": \"{kes:?}\",\n  \"blocks\": {},\n  \"bytes\": {},\n  \
         \"tip\": {{ \"hash\": \"{}\", \"block_no\": {block_no}, \"slot\": {tip_slot} }},\n  \
         \"nonce\": {{ \"epoch\": {epoch}, \"value\": \"{}\" }},\n  \
         \"bad_registration_error\": \"block refused: {refused}\",\n  \
         \"next\": {{ \"hash\": \"{}\", \"slot\": {} }},\n  \
         \"native_ms\": {native_ms:.1}\n}}\n",
        blocks.len(),
        all.len(),
        hex(&tip),
        hex(&nonce),
        hex(&next_hash),
        forged[1].header.body.slot,
    );
    write_out(&mut outs.expected, json.as_bytes());
    println!(
        "{kes:?}: {} blocks, {} bytes, native validation {native_ms:.1} ms",
        blocks.len(),
        all.len()
    );
}

fn mainnet(json_out: &mut Out) {
    let p = Params::cardano_mainnet_like();
    let (periods, spp, spe) = (p.max_kes_periods, p.slots_per_kes_period, p.slots_per_epoch);
    let seed: Hash = [7; 32];
    let msg = b"tesseract light-client timing vector";

    let t = Instant::now();
    let mut kes = HashKesSecret::generate(&seed, periods, spp);
    let pk = kes.public_key();
    let offset = 4321;
    let sig = kes.sign(offset, msg).unwrap();
    println!(
        "mainnet hash-KES key and first signature: {:.1} s",
        t.elapsed().as_secs_f64()
    );
    let mut sig_b = Vec::new();
    sig.encode(&mut sig_b).unwrap();
    let mut anchor_b = Vec::new();
    kes.anchor().encode(&mut anchor_b).unwrap();
    let mut slot_b = Vec::new();
    sig.slot_part().encode(&mut slot_b).unwrap();

    let ivrf_key = IvrfKey::generate(&seed, 0, spe);
    let nonce: Hash = [9; 32];
    let index = 123_456;
    let (out, proof) = ivrf_key.eval(index, &nonce);
    assert!(ivrf::verify(
        &ivrf_key.commitment(),
        ivrf::depth_for(spe),
        index,
        &nonce,
        &proof
    )
    .is_some());

    let cold = ColdKey::from_seed(&seed);
    let id = scheme::id_for(Era::PqOnly, KesScheme::HashAnchored);
    let oc = cold.issue_opcert(id, None, pk, 0, 0);
    let mut oc_b = Vec::new();
    oc.encode(&mut oc_b).unwrap();

    let json = format!(
        "{{\n  \"max_periods\": {periods},\n  \"slots_per_period\": {spp},\n  \
         \"slots_per_epoch\": {spe},\n  \"msg\": \"{}\",\n  \
         \"hkes\": {{ \"pk\": \"{}\", \"period\": 0, \"offset\": {offset}, \"sig\": \"{}\", \
         \"anchor\": \"{}\", \"slot_sig\": \"{}\" }},\n  \
         \"ivrf\": {{ \"commitment\": \"{}\", \"index\": {index}, \"nonce\": \"{}\", \
         \"proof\": \"{}\", \"leader\": \"{}\", \"out_nonce\": \"{}\" }},\n  \
         \"opcert\": {{ \"cold_vk\": \"{}\", \"opcert\": \"{}\" }}\n}}\n",
        hex(msg),
        hex(&pk),
        hex(&sig_b),
        hex(&anchor_b),
        hex(&slot_b),
        hex(&ivrf_key.commitment()),
        hex(&nonce),
        hex(&wire::encode_ivrf_proof(&proof).unwrap()),
        hex(&out.leader),
        hex(&out.nonce),
        hex(&cold.vk),
        hex(&oc_b),
    );
    write_out(json_out, json.as_bytes());

    // Native verification times, to set beside the WebAssembly ones.
    let time = |n: u32, f: &dyn Fn() -> bool| {
        assert!(f());
        let t = Instant::now();
        for _ in 0..n {
            assert!(f());
        }
        t.elapsed().as_secs_f64() * 1e6 / f64::from(n)
    };
    let anchor = kes.anchor();
    let slot = sig.slot_part();
    let (c, d) = (ivrf_key.commitment(), ivrf::depth_for(spe));
    println!(
        "native verify, µs each: hkes full {:.0}, anchor {:.0}, slot half {:.0}, iVRF {:.0}, opcert {:.0}",
        time(200, &|| tesseract::hashkes::verify(&pk, periods, spp, 0, offset, msg, &sig)),
        time(200, &|| tesseract::hashkes::verify_anchor(&pk, periods, &anchor)),
        time(200, &|| tesseract::hashkes::verify_slot(&anchor, spp, 0, offset, msg, &slot)),
        time(200, &|| ivrf::verify(&c, d, index, &nonce, &proof).is_some()),
        time(20, &|| oc.verify(&cold.vk)),
    );
    println!(
        "mainnet sizes: signature {} B, anchor {} B, slot half {} B, iVRF proof {} B, opcert {} B",
        sig_b.len(),
        anchor_b.len(),
        slot_b.len(),
        wire::encode_ivrf_proof(&proof).unwrap().len(),
        oc_b.len()
    );
}

fn main() {
    let args: Vec<String> = tesseract::cli::args();
    let (Some(out), rest) = (args.first(), &args[1.min(args.len())..]) else {
        eprintln!("usage: vectors <out-dir> [--mainnet]");
        std::process::exit(2);
    };
    if rest.iter().any(|a| a != "--mainnet") {
        eprintln!("usage: vectors <out-dir> [--mainnet]");
        std::process::exit(2);
    }
    let out = Path::new(out);
    // Pre-open every output this run will write before any simulation
    // or key generation (issue #455), mainnet.json included.
    let mut anchored = chain_outs(&out.join("anchored"));
    let mut wots = chain_outs(&out.join("wots"));
    let mut mainnet_out = rest
        .iter()
        .any(|a| a == "--mainnet")
        .then(|| preopen(out.join("mainnet.json")));
    chain(&mut anchored, KesScheme::HashAnchored);
    chain(&mut wots, KesScheme::HashWots);
    if let Some(mainnet_out) = &mut mainnet_out {
        mainnet(mainnet_out);
    }
}
