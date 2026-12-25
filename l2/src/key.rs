//! Attestor keys: a Merkle tree of WOTS+ one-time keys, the SHA-256 instance
//! of `tesseract::wots`. Accounts have ML-DSA keys instead (`mldsa`): an
//! attestor signs a numbered list, once each, and Cardano can check that in one
//! transaction, with signatures a third as long.
//!
//! The number of a return from Midnight picks the one-time key, so a key is
//! used once on chain. Signing two different returns under one number still
//! lets anyone forge a third one for it; [`AttestorKey::sign`] refuses to.
//!
//! The signed digest is randomised (`r`, derived from the secret and the
//! return), so someone who picks what an attestor signs cannot look for a
//! colliding pair in advance: the 16-byte digest needs a target collision, not
//! a birthday one.

use std::collections::HashMap;

use tesseract::wots::{self, Node, Sha256, LEN, N};

use crate::hash::{h, Hash};

/// Length of a signature under a tree of depth `depth`:
/// `pub_seed || r || 35 chain values || depth path nodes`.
pub const fn sig_len(depth: usize) -> usize {
    N * (2 + LEN + depth)
}

/// WOTS+ address of the one-time key at `pos`. Layers 0 and 1 are the hash
/// KES's; layer 2 is this one.
fn addr(pos: u64) -> [u64; 3] {
    [2, 0, pos]
}

fn key_node(ps: &Node, level: u64, index: u64, l: &Node, r: &Node) -> Node {
    wots::th::<Sha256>("tesseract/l2/key-node", ps, &[level, index], &[l, r])
}

/// The 32 bytes the settlement record holds for a key.
pub fn commitment(ps: &Node, root: &Node) -> Hash {
    h("tesseract/l2/pk", &[ps, root])
}

/// Says in a digest that an attestor signs.
const ATTESTOR: u64 = 1 << 20;

/// The digest signed for return number `index` on the rollup `rollup`.
fn digest(ps: &Node, r: &Node, rollup: &[u8], index: u64, payload: &[u8]) -> Node {
    wots::th::<Sha256>(
        "tesseract/l2/msg",
        ps,
        &[ATTESTOR, index],
        &[r, rollup, payload],
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignError {
    /// The key has no one-time key for this number.
    Exhausted,
    /// The number was already used for something else.
    NumberUsed,
}

/// An attestor's key for one rollup. Return number `index` from Midnight takes
/// the one-time key at `index`, so nothing on chain has to say which are used.
/// Two rollups need two keys, or two returns would share a number.
///
/// Keeps what it signed under each number; an attestor must persist that
/// before a signature leaves the machine.
pub struct AttestorKey {
    secret: Hash,
    ps: Node,
    /// `levels[0]` are the one-time public keys.
    levels: Vec<Vec<Node>>,
    live: u64,
    rollup: Vec<u8>,
    signed: HashMap<u64, Node>,
}

impl AttestorKey {
    /// The key of depth `depth`, for `2^depth` returns, that `secret` has for
    /// `rollup`.
    pub fn new(secret: &Hash, rollup: &[u8], depth: usize) -> Self {
        Self::partial(secret, rollup, depth, 1 << depth)
    }

    /// The same, good for the first `live` returns only and that much quicker
    /// to make: for simulations. Each one-time key takes about 560 hashes;
    /// this uses all cores.
    pub fn partial(secret: &Hash, rollup: &[u8], depth: usize, live: usize) -> Self {
        let seed = h("tesseract/l2/attestor-key", &[secret, rollup]);
        let secret = h("tesseract/l2/key-secret", &[&seed]);
        let ps: Node = h("tesseract/l2/key-pub-seed", &[&seed])[..N]
            .try_into()
            .unwrap();
        let mut leaves = vec![[0; N]; 1 << depth];
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let share = live.div_ceil(cores);
        std::thread::scope(|s| {
            for (t, part) in leaves[..live].chunks_mut(share).enumerate() {
                let (secret, ps) = (&secret, &ps);
                s.spawn(move || {
                    for (i, leaf) in part.iter_mut().enumerate() {
                        let pos = (t * share + i) as u64;
                        *leaf = wots::public_key::<Sha256>(secret, ps, &addr(pos));
                    }
                });
            }
        });
        let mut levels = vec![leaves];
        for l in 0..depth {
            let next = levels[l]
                .chunks(2)
                .enumerate()
                .map(|(i, c)| key_node(&ps, l as u64 + 1, i as u64, &c[0], &c[1]))
                .collect();
            levels.push(next);
        }
        AttestorKey {
            secret,
            ps,
            levels,
            live: live as u64,
            rollup: rollup.to_vec(),
            signed: HashMap::new(),
        }
    }

    /// Forget what was signed. A simulation tries returns the contract
    /// refuses; a real key must never do this.
    pub(crate) fn forget(&mut self) {
        self.signed.clear();
    }

    pub fn commitment(&self) -> Hash {
        commitment(&self.ps, &self.levels.last().unwrap()[0])
    }

    /// Sign return number `index`: `amount` lovelace for a new account under
    /// `key`. Signing the same thing again returns the same bytes.
    pub fn sign(&mut self, index: u64, key: &Hash, amount: u64) -> Result<Vec<u8>, SignError> {
        if index >= self.live {
            return Err(SignError::Exhausted);
        }
        let payload = payload(key, amount);
        let r: Node = h(
            "tesseract/l2/rand",
            &[
                &self.secret,
                &self.rollup,
                &ATTESTOR.to_le_bytes(),
                &index.to_le_bytes(),
                &payload,
            ],
        )[..N]
            .try_into()
            .unwrap();
        let d = digest(&self.ps, &r, &self.rollup, index, &payload);
        if *self.signed.entry(index).or_insert(d) != d {
            return Err(SignError::NumberUsed);
        }
        let mut out = Vec::with_capacity(sig_len(self.levels.len() - 1));
        out.extend_from_slice(&self.ps);
        out.extend_from_slice(&r);
        for x in wots::sign::<Sha256>(&self.secret, &self.ps, &addr(index), &d) {
            out.extend_from_slice(&x);
        }
        for (l, level) in self.levels.iter().rev().skip(1).rev().enumerate() {
            out.extend_from_slice(&level[(index >> l) as usize ^ 1]);
        }
        Ok(out)
    }
}

/// What an attestor signs for a return, besides the rollup and its number.
fn payload(key: &Hash, amount: u64) -> Vec<u8> {
    [&key[..], &amount.to_le_bytes()].concat()
}

/// Does `sig` sign return number `index` under the attestor key committed to
/// by `attestor`? The signature says how deep the tree is. That is safe: a
/// node's hash holds its level, so a tree has one depth for its root.
pub fn verify_return(
    attestor: &Hash,
    rollup: &[u8],
    index: u64,
    key: &Hash,
    amount: u64,
    sig: &[u8],
) -> bool {
    implied(rollup, index, &payload(key, amount), sig) == Some(*attestor)
}

/// The key commitment under which `sig` signs `payload` as return number
/// `index`, or `None` if it has no such length.
fn implied(rollup: &[u8], index: u64, payload: &[u8], sig: &[u8]) -> Option<Hash> {
    let depth = (sig.len() / N).checked_sub(2 + LEN)?;
    if sig.len() != sig_len(depth) {
        return None;
    }
    let n: Vec<Node> = sig.chunks(N).map(|c| c.try_into().unwrap()).collect();
    let (ps, r) = (&n[0], &n[1]);
    let d = digest(ps, r, rollup, index, payload);
    let mut acc = wots::pk_from_sig::<Sha256>(&n[2..2 + LEN], ps, &addr(index), &d)?;
    let mut i = index;
    for (l, sib) in n[2 + LEN..].iter().enumerate() {
        let (a, b) = if i & 1 == 0 { (&acc, sib) } else { (sib, &acc) };
        i >>= 1;
        acc = key_node(ps, l as u64 + 1, i, a, b);
    }
    Some(commitment(ps, &acc))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attestors_sign_each_return_once() {
        let who = [3; 32];
        for depth in [0, 1, 4] {
            let mut a = AttestorKey::new(&who, b"roll", depth);
            let key = a.commitment();
            for i in 0..1 << depth {
                let s = a.sign(i, &[7; 32], 5).unwrap();
                assert_eq!(s.len(), sig_len(depth));
                assert!(verify_return(&key, b"roll", i, &[7; 32], 5, &s));
                assert!(!verify_return(&key, b"rolm", i, &[7; 32], 5, &s));
                assert!(!verify_return(&key, b"roll", i + 1, &[7; 32], 5, &s));
                assert!(!verify_return(&key, b"roll", i, &[8; 32], 5, &s));
                assert!(!verify_return(&key, b"roll", i, &[7; 32], 6, &s));
                assert!(!verify_return(&[0; 32], b"roll", i, &[7; 32], 5, &s));
                // Another depth, or bytes too many or too few.
                for (n, cut) in [(16, 0), (0, 16), (1, 0), (0, 1), (0, s.len())] {
                    let t = [&s[..s.len() - cut], &vec![0; n]].concat();
                    assert!(!verify_return(&key, b"roll", i, &[7; 32], 5, &t));
                }
                // Twice is the same bytes, but never two returns.
                assert_eq!(a.sign(i, &[7; 32], 5), Ok(s));
                assert_eq!(a.sign(i, &[7; 32], 6), Err(SignError::NumberUsed));
            }
            let next = a.sign(1 << depth, &[7; 32], 5);
            assert_eq!(next, Err(SignError::Exhausted));
            let other = AttestorKey::new(&who, b"rolm", depth);
            assert_ne!(other.commitment(), key, "a key for each rollup");
        }
    }

    #[test]
    fn every_flipped_signature_byte_is_refused() {
        let mut k = AttestorKey::new(&[2; 32], b"r", 4);
        let key = k.commitment();
        let s = k.sign(3, &[7; 32], 5).unwrap();
        for i in 0..s.len() {
            for mask in [0x01, 0x80, 0xff] {
                let mut t = s.clone();
                t[i] ^= mask;
                assert!(!verify_return(&key, b"r", 3, &[7; 32], 5, &t), "byte {i}");
            }
        }
    }
}
