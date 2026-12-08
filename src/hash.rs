//! Domain-separated Blake2b-256, the only hash used in Tesseract.
//!
//! Every use of the hash gets its own domain tag so that a value computed for
//! one purpose (say, a Merkle leaf) can never be replayed as another (say, an
//! iVRF output). Grover's algorithm only gives a square-root speedup against
//! preimages, so a 256-bit hash keeps ~128-bit security against quantum attackers.

use blake2::digest::consts::U32;
use blake2::{Blake2b, Digest};

pub type Hash = [u8; 32];

/// Hash `parts` under domain `tag`. Each part is length-prefixed, so
/// `h(t, [a, b])` and `h(t, [a||b])` never collide.
pub fn h(tag: &str, parts: &[&[u8]]) -> Hash {
    let mut d = Blake2b::<U32>::new();
    d.update((tag.len() as u32).to_le_bytes());
    d.update(tag.as_bytes());
    for p in parts {
        d.update((p.len() as u64).to_le_bytes());
        d.update(p);
    }
    d.finalize().into()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
