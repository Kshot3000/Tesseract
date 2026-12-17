//! WOTS+ one-time signatures over a tweakable hash (SPEC §4b).
//!
//! Parameters: n = 16 bytes, Winternitz w = 16, so a 16-byte message
//! digest gives 32 base-16 digits plus a 3-digit checksum: 35 hash chains of
//! 15 steps. This is the NIST category 1 setting SLH-DSA-128 uses.
//!
//! The construction is generic over the hash ([`DomainHash`]):
//!
//! * [`Blake2b`] is Tesseract's hash (`src/hash.rs`) and the one every
//!   Tesseract key uses (`src/hashkes.rs`).
//! * [`Sha256`] is the same construction, the same framing, tags and
//!   addresses, with SHA-256 in place of BLAKE2b-256. It exists because
//!   Midnight's contract language, Compact, has no BLAKE2b: its
//!   `persistentHash` over fixed-width values is SHA-256 of their
//!   concatenation (integers little-endian), so a Compact circuit can
//!   compute this instance byte for byte (`demo/midnight-preview`). It is
//!   **not** a Tesseract key format; no Tesseract key uses it.
//!
//! Every hash call is framed the same way for both instances:
//! `H(u32le(len tag) || tag || for each part: u64le(len part) || part)`,
//! and the tweakable hash `th` truncates it to n bytes.
//!
//! PROTOTYPE CRYPTOGRAPHY: written for this project, not reviewed.

use crate::hash::Hash;

pub const N: usize = 16;
pub const W: u32 = 16;
pub const LEN1: usize = 32; // 128-bit digest in base 16
pub const LEN2: usize = 3; // checksum digits: max 32 * 15 = 480 < 16^3
pub const LEN: usize = LEN1 + LEN2;

pub type Node = [u8; N];

/// A 256-bit hash with Tesseract's domain framing.
pub trait DomainHash {
    /// `H(u32le(len tag) || tag || for each part: u64le(len) || part)`.
    fn h(tag: &str, parts: &[&[u8]]) -> Hash;
}

/// BLAKE2b-256: Tesseract's hash (`hash::h`).
pub struct Blake2b;

impl DomainHash for Blake2b {
    fn h(tag: &str, parts: &[&[u8]]) -> Hash {
        crate::hash::h(tag, parts)
    }
}

/// SHA-256 with the same framing: what Compact's `persistentHash` computes
/// over the same fields.
pub struct Sha256;

impl DomainHash for Sha256 {
    fn h(tag: &str, parts: &[&[u8]]) -> Hash {
        use sha2::Digest;
        let mut d = sha2::Sha256::new();
        d.update((tag.len() as u32).to_le_bytes());
        d.update(tag.as_bytes());
        for p in parts {
            d.update((p.len() as u64).to_le_bytes());
            d.update(p);
        }
        d.finalize().into()
    }
}

/// Tweakable hash: domain tag, public seed and a structured address,
/// truncated to n bytes.
pub fn th<H: DomainHash>(tag: &str, pub_seed: &Node, addr: &[u64], data: &[&[u8]]) -> Node {
    let mut a = Vec::with_capacity(addr.len() * 8);
    for x in addr {
        a.extend_from_slice(&x.to_le_bytes());
    }
    let mut parts: Vec<&[u8]> = vec![pub_seed, &a];
    parts.extend_from_slice(data);
    H::h(tag, &parts)[..N].try_into().unwrap()
}

// A key's address is [layer, period, key index]; a chain step adds
// [chain, step]. Layer 0 is a hash-KES top key, layer 1 a bottom key.

/// Secret start of chain `i` of the key at `addr`.
pub fn sk<H: DomainHash>(secret: &Hash, addr: &[u64; 3], i: usize) -> Node {
    let a = [addr[0], addr[1], addr[2], i as u64];
    let mut b = Vec::with_capacity(32);
    for x in a {
        b.extend_from_slice(&x.to_le_bytes());
    }
    H::h("tesseract/hkes/wots-sk", &[secret, &b])[..N]
        .try_into()
        .unwrap()
}

/// `steps` steps of chain `i` from position `start`. Panics if
/// `start + steps` overflows `u32` (issue #487): this form has no
/// refusal channel, and the unchecked range wrapped empty in
/// release and returned the input unhashed.
pub fn chain<H: DomainHash>(
    x: Node,
    start: u32,
    steps: u32,
    ps: &Node,
    addr: &[u64; 3],
    i: usize,
) -> Node {
    let end = start
        .checked_add(steps)
        .expect("WOTS+ chain range overflows u32");
    let mut x = x;
    for j in start..end {
        x = th::<H>(
            "tesseract/hkes/f",
            ps,
            &[addr[0], addr[1], addr[2], i as u64, j as u64],
            &[&x],
        );
    }
    x
}

/// The 35 base-16 digits of a 16-byte digest: 32 message digits, high
/// nibble first, then the checksum `sum(15 - d)` in 3 digits, big-endian.
pub fn digits(msg: &Node) -> [u32; LEN] {
    let mut d = [0u32; LEN];
    for (k, byte) in msg.iter().enumerate() {
        d[2 * k] = (byte >> 4) as u32;
        d[2 * k + 1] = (byte & 15) as u32;
    }
    let csum: u32 = d[..LEN1].iter().map(|x| W - 1 - x).sum();
    d[LEN1] = (csum >> 8) & 15;
    d[LEN1 + 1] = (csum >> 4) & 15;
    d[LEN1 + 2] = csum & 15;
    d
}

/// Compress the 35 chain ends into the n-byte WOTS+ public key.
pub fn compress<H: DomainHash>(ends: &[Node; LEN], ps: &Node, addr: &[u64; 3]) -> Node {
    let flat: Vec<u8> = ends.iter().flatten().copied().collect();
    th::<H>("tesseract/hkes/wots-pk", ps, addr, &[&flat])
}

/// The public key of the one-time key at `addr`.
pub fn public_key<H: DomainHash>(secret: &Hash, ps: &Node, addr: &[u64; 3]) -> Node {
    let ends: [Node; LEN] =
        std::array::from_fn(|i| chain::<H>(sk::<H>(secret, addr, i), 0, W - 1, ps, addr, i));
    compress::<H>(&ends, ps, addr)
}

/// Sign a 16-byte digest with the one-time key at `addr`. Signing two
/// different digests with one key lets anyone forge; callers must sign once.
pub fn sign<H: DomainHash>(secret: &Hash, ps: &Node, addr: &[u64; 3], msg: &Node) -> Vec<Node> {
    let d = digits(msg);
    (0..LEN)
        .map(|i| chain::<H>(sk::<H>(secret, addr, i), 0, d[i], ps, addr, i))
        .collect()
}

/// The public key a signature implies for `msg`, or `None` if the
/// signature does not have 35 chain values. Verification compares it with
/// the expected key.
pub fn pk_from_sig<H: DomainHash>(
    sig: &[Node],
    ps: &Node,
    addr: &[u64; 3],
    msg: &Node,
) -> Option<Node> {
    if sig.len() != LEN {
        return None;
    }
    let d = digits(msg);
    let ends: [Node; LEN] =
        std::array::from_fn(|i| chain::<H>(sig[i], d[i], W - 1 - d[i], ps, addr, i));
    Some(compress::<H>(&ends, ps, addr))
}

/// The 16-byte digest a hash-KES key signs for message `msg` at
/// (`period`, `offset`).
pub fn message_digest<H: DomainHash>(ps: &Node, period: u32, offset: u64, msg: &[u8]) -> Node {
    th::<H>("tesseract/hkes/msg", ps, &[period as u64, offset], &[msg])
}

/// A 32-byte commitment to a public seed and a root (a hash-KES public key
/// is this over the top root; a one-time key's commitment over its key).
pub fn key_commitment<H: DomainHash>(ps: &Node, root: &Node) -> Hash {
    H::h("tesseract/hkes/pk", &[ps, root])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::hex;

    fn roundtrip<H: DomainHash>() {
        let (secret, ps) = ([7u8; 32], [3u8; N]);
        let addr = [1, 2, 5];
        let pk = public_key::<H>(&secret, &ps, &addr);
        let d = message_digest::<H>(&ps, 2, 5, b"hello");
        let sig = sign::<H>(&secret, &ps, &addr, &d);
        assert_eq!(pk_from_sig::<H>(&sig, &ps, &addr, &d), Some(pk));
        let d2 = message_digest::<H>(&ps, 2, 5, b"hellp");
        assert_ne!(pk_from_sig::<H>(&sig, &ps, &addr, &d2), Some(pk));
        assert_ne!(pk_from_sig::<H>(&sig, &ps, &[1, 2, 6], &d), Some(pk));
        assert_eq!(pk_from_sig::<H>(&sig[1..], &ps, &addr, &d), None);
    }

    #[test]
    fn both_instances_sign_and_verify() {
        roundtrip::<Blake2b>();
        roundtrip::<Sha256>();
    }

    #[test]
    fn the_instances_differ_only_in_the_hash() {
        // The SHA-256 instance's framing, checked against a direct SHA-256
        // of the framed bytes.
        use sha2::Digest;
        let mut f = Vec::new();
        f.extend_from_slice(&3u32.to_le_bytes());
        f.extend_from_slice(b"tag");
        f.extend_from_slice(&2u64.to_le_bytes());
        f.extend_from_slice(b"ab");
        let direct: Hash = sha2::Sha256::digest(&f).into();
        assert_eq!(Sha256::h("tag", &[b"ab"]), direct);
        assert_ne!(Sha256::h("tag", &[b"ab"]), Blake2b::h("tag", &[b"ab"]));
        // SHA-256 of the empty string under the framing of an empty tag:
        // u32le(0) only.
        assert_eq!(
            hex(&Sha256::h("", &[])),
            hex(&<[u8; 32]>::from(sha2::Sha256::digest([0u8; 4])))
        );
    }

    #[test]
    fn checksum_digits() {
        // All-zero digest: every message digit 0, checksum 32 * 15 = 480 =
        // 0x1e0.
        let d = digits(&[0; N]);
        assert_eq!(&d[LEN1..], &[1, 14, 0]);
        // All-0xff: checksum 0.
        let d = digits(&[0xff; N]);
        assert!(d[..LEN1].iter().all(|&x| x == 15));
        assert_eq!(&d[LEN1..], &[0, 0, 0]);
    }
}
