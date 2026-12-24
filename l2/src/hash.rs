//! SHA-256 under Tesseract's domain framing (`tesseract::wots::Sha256`).

use tesseract::wots::{DomainHash, Sha256};

pub use tesseract::hash::{hex, Hash};

/// `SHA-256(u32le(len tag) || tag || for each part: u64le(len) || part)`.
pub fn h(tag: &str, parts: &[&[u8]]) -> Hash {
    Sha256::h(tag, parts)
}
