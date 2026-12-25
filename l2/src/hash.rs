//! SHA-256 under Tesseract's domain framing (`tesseract::wots::Sha256`).

use tesseract::wots::{DomainHash, Sha256};

pub use tesseract::hash::{hex, Hash};

/// `SHA-256(u32le(len tag) || tag || for each part: u64le(len) || part)`.
pub fn h(tag: &str, parts: &[&[u8]]) -> Hash {
    Sha256::h(tag, parts)
}

/// The bytes `s` writes in hex.
pub fn unhex(s: &str) -> Result<Vec<u8>, String> {
    if s.len() % 2 != 0 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("not hex: {s}"));
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| e.to_string()))
        .collect()
}

/// The same, when there must be `N` of them.
pub fn fixed<const N: usize>(s: &str) -> Result<[u8; N], String> {
    unhex(s)?
        .try_into()
        .map_err(|_| format!("expected {N} bytes: {s}"))
}
