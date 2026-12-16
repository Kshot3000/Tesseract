//! WOTS+ test vectors shared by the Rust reference and the Midnight Preview
//! demo contract (`demo/midnight-preview`).
//!
//!     cargo run --release --example wots_vectors
//!
//! Writes `demo/midnight-preview/vectors/wots-{sha256,blake2b}.json`. The
//! SHA-256 file is the one the Compact contract must agree with byte for
//! byte; the BLAKE2b file is Tesseract's own instance, which Compact cannot
//! compute (no BLAKE2b in Compact's standard library), kept so the two can
//! be compared. Secrets here are fixed test seeds, not keys of any kind.
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write as IoWrite};

use tesseract::hash::hex;
use tesseract::wots::{self, Blake2b, DomainHash, Node, Sha256, LEN};

/// The contract takes 32-byte messages.
const MSG: &[u8; 32] = b"Tesseract WOTS+ on Midnight demo";

/// One vector: a one-time key at address [1, period, offset] (a hash-KES
/// bottom key), a message, its digest, the signature, and what verification
/// must conclude.
struct Case {
    name: &'static str,
    period: u32,
    offset: u64,
    message: Vec<u8>,
    /// Changes applied to the honest signature or inputs.
    tamper: Tamper,
}

#[derive(Clone, Copy)]
enum Tamper {
    None,
    /// Flip one bit of chain value 0.
    SigBit,
    /// Verify the honest signature against a different message.
    OtherMessage,
    /// Verify the honest signature at the next slot offset.
    OtherOffset,
}

fn arr(v: &[Node]) -> String {
    let items: Vec<String> = v.iter().map(|n| format!("\"{}\"", hex(n))).collect();
    format!("[{}]", items.join(", "))
}

fn vectors<H: DomainHash>(instance: &str, note: &str) -> String {
    let secret = [0x5e; 32];
    let pub_seed: Node = *b"tesseract-demo-1";
    let cases = [
        Case {
            name: "valid",
            period: 0,
            offset: 7,
            message: MSG.to_vec(),
            tamper: Tamper::None,
        },
        Case {
            name: "valid-second-key",
            period: 3,
            offset: 1,
            message: vec![0; 32],
            tamper: Tamper::None,
        },
        Case {
            name: "tampered-signature",
            period: 0,
            offset: 7,
            message: MSG.to_vec(),
            tamper: Tamper::SigBit,
        },
        Case {
            name: "wrong-message",
            period: 0,
            offset: 7,
            message: MSG.to_vec(),
            tamper: Tamper::OtherMessage,
        },
        Case {
            name: "wrong-offset",
            period: 0,
            offset: 7,
            message: MSG.to_vec(),
            tamper: Tamper::OtherOffset,
        },
        // The "valid" key signing a second message: a genuine signature,
        // and exactly the one-time-key reuse the contract must refuse once
        // the key has verified a different digest.
        Case {
            name: "reuse-same-key",
            period: 0,
            offset: 7,
            message: b"A second message, same WOTS+ key".to_vec(),
            tamper: Tamper::None,
        },
    ];
    let mut out = String::new();
    writeln!(out, "{{").unwrap();
    writeln!(out, "  \"instance\": \"{instance}\",").unwrap();
    writeln!(out, "  \"note\": \"{note}\",").unwrap();
    writeln!(
        out,
        "  \"params\": {{\"n\": {}, \"w\": {}, \"len\": {LEN}, \"framing\": \"H(u32le(len tag) || tag || for each part: u64le(len part) || part), truncated to n for th\"}},",
        wots::N,
        wots::W
    )
    .unwrap();
    writeln!(out, "  \"test_secret\": \"{}\",", hex(&secret)).unwrap();
    writeln!(out, "  \"pub_seed\": \"{}\",", hex(&pub_seed)).unwrap();
    writeln!(out, "  \"cases\": [").unwrap();
    for (k, c) in cases.iter().enumerate() {
        assert_eq!(c.message.len(), 32, "the contract takes 32-byte messages");
        let addr = [1, u64::from(c.period), c.offset];
        let pk = wots::public_key::<H>(&secret, &pub_seed, &addr);
        let commitment = wots::key_commitment::<H>(&pub_seed, &pk);
        let digest = wots::message_digest::<H>(&pub_seed, c.period, c.offset, &c.message);
        let mut sig = wots::sign::<H>(&secret, &pub_seed, &addr, &digest);
        // What the verifier is given.
        let (mut v_msg, mut v_offset) = (c.message.clone(), c.offset);
        match c.tamper {
            Tamper::None => {}
            Tamper::SigBit => sig[0][0] ^= 1,
            Tamper::OtherMessage => {
                let last = v_msg.len() - 1;
                v_msg[last] ^= 1;
            }
            Tamper::OtherOffset => v_offset += 1,
        }
        let v_addr = [1, u64::from(c.period), v_offset];
        let v_digest = wots::message_digest::<H>(&pub_seed, c.period, v_offset, &v_msg);
        let implied = wots::pk_from_sig::<H>(&sig, &pub_seed, &v_addr, &v_digest).unwrap();
        let valid = implied == pk;
        assert_eq!(valid, matches!(c.tamper, Tamper::None), "{}", c.name);
        // One chain step, spelled out, to check a hash layout against.
        let step0 = wots::th::<H>(
            "tesseract/hkes/f",
            &pub_seed,
            &[1, 0, 7, 0, 0],
            &[&[0u8; 16]],
        );
        writeln!(out, "    {{").unwrap();
        writeln!(out, "      \"name\": \"{}\",", c.name).unwrap();
        writeln!(out, "      \"layer\": 1,").unwrap();
        writeln!(out, "      \"period\": {},", c.period).unwrap();
        writeln!(out, "      \"offset\": {v_offset},").unwrap();
        writeln!(out, "      \"message\": \"{}\",", hex(&v_msg)).unwrap();
        writeln!(out, "      \"digest\": \"{}\",", hex(&v_digest)).unwrap();
        let digits: Vec<String> = wots::digits(&v_digest).iter().map(u32::to_string).collect();
        writeln!(out, "      \"digits\": [{}],", digits.join(", ")).unwrap();
        writeln!(out, "      \"public_key\": \"{}\",", hex(&pk)).unwrap();
        writeln!(out, "      \"key_commitment\": \"{}\",", hex(&commitment)).unwrap();
        writeln!(out, "      \"signature\": {},", arr(&sig)).unwrap();
        writeln!(out, "      \"implied_public_key\": \"{}\",", hex(&implied)).unwrap();
        writeln!(out, "      \"th_f_step_example\": \"{}\",", hex(&step0)).unwrap();
        writeln!(out, "      \"valid\": {valid}").unwrap();
        writeln!(out, "    }}{}", if k + 1 < cases.len() { "," } else { "" }).unwrap();
    }
    writeln!(out, "  ]").unwrap();
    writeln!(out, "}}").unwrap();
    out
}

fn main() {
    // Strict CLI (issue #249): any argument used to be ignored, so a
    // typo'd or misremembered flag still produced this bench's numbers.
    if let Some(a) = tesseract::cli::args().into_iter().next() {
        eprintln!("unknown argument {a} — wots_vectors takes no arguments");
        std::process::exit(2);
    }
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/midnight-preview/vectors");
    // Create the directory and pre-open every output before any
    // generation work (issue #451), without truncating: an unwritable
    // output is refused up front, exit 2 naming the path, and a
    // failure on the later file can no longer have already destroyed
    // the previous set's earlier file. This is not atomicity — a
    // failure during the final writes themselves can still leave a
    // partial set.
    let die = |msg: String| -> ! {
        eprintln!("wots_vectors: {msg}");
        std::process::exit(2)
    };
    fs::create_dir_all(&dir).unwrap_or_else(|e| die(format!("{}: {e}", dir.display())));
    let mut outs: Vec<(&str, File)> = ["wots-sha256.json", "wots-blake2b.json"]
        .iter()
        .map(|name| {
            let path = dir.join(name);
            let file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .open(&path)
                .unwrap_or_else(|e| die(format!("{}: {e}", path.display())));
            (*name, file)
        })
        .collect();
    let bodies = [
        vectors::<Sha256>(
            "sha256",
            "Tesseract's WOTS+ construction with SHA-256 in place of BLAKE2b: what Compact's persistentHash computes. Not a Tesseract key format.",
        ),
        vectors::<Blake2b>(
            "blake2b",
            "Tesseract's WOTS+ as every Tesseract key uses it. Compact has no BLAKE2b, so the contract cannot check these.",
        ),
    ];
    for ((name, file), body) in outs.iter_mut().zip(&bodies) {
        // Replace through the pre-opened handle, so a shorter
        // regeneration never leaves a tail of a longer previous file.
        let write = |file: &mut File| -> std::io::Result<()> {
            file.set_len(0)?;
            file.seek(SeekFrom::Start(0))?;
            file.write_all(body.as_bytes())
        };
        let path = dir.join(name);
        write(file).unwrap_or_else(|e| die(format!("{}: {e}", path.display())));
        println!("wrote {}", path.display());
    }
}
