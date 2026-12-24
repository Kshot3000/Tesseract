//! Account keys: a Merkle tree of `2^KEY_DEPTH` WOTS+ one-time keys, the
//! SHA-256 instance of `tesseract::wots`.
//!
//! The ledger's nonce picks the one-time key (`state::Account::position`),
//! so a position is consumed once on chain. Signing two different records at
//! one position before either lands still lets anyone forge a third one for
//! that position; [`AccountKey::sign`] refuses to do it.
//!
//! The signed digest is randomised (`r`, derived from the secret and the
//! record), so someone who picks what a user signs cannot look for a
//! colliding pair of records in advance: the 16-byte digest needs a target
//! collision, not a birthday one.

use std::collections::HashMap;

use tesseract::wots::{self, Node, Sha256, LEN, N};

use crate::hash::{h, Hash};

pub const KEY_DEPTH: usize = 10;
/// One-time keys per account key.
pub const KEY_SLOTS: u64 = 1 << KEY_DEPTH;
/// `pub_seed || r || 35 chain values || KEY_DEPTH path nodes`.
pub const SIG_LEN: usize = N * (2 + LEN + KEY_DEPTH);

/// WOTS+ address of the one-time key at `pos`. Layers 0 and 1 are the hash
/// KES's; layer 2 is this one.
fn addr(pos: u64) -> [u64; 3] {
    [2, 0, pos]
}

fn key_node(ps: &Node, level: u64, index: u64, l: &Node, r: &Node) -> Node {
    wots::th::<Sha256>("tesseract/l2/key-node", ps, &[level, index], &[l, r])
}

/// The 32 bytes an account stores for its key.
pub fn commitment(ps: &Node, root: &Node) -> Hash {
    h("tesseract/l2/pk", &[ps, root])
}

/// The digest signed for `record` as the `nonce`-th transaction of
/// `account` on the rollup `rollup`.
pub fn digest(ps: &Node, r: &Node, rollup: &[u8], account: u64, nonce: u64, record: &[u8]) -> Node {
    wots::th::<Sha256>(
        "tesseract/l2/msg",
        ps,
        &[account, nonce],
        &[r, rollup, record],
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignError {
    /// The key has no one-time key at this position.
    Exhausted,
    /// The position already signed something else.
    PositionUsed,
}

/// A user's key. Keeps what it signed at each position; a wallet must
/// persist that before a signature leaves the machine.
pub struct AccountKey {
    secret: Hash,
    ps: Node,
    /// `levels[0]` are the one-time public keys.
    levels: Vec<Vec<Node>>,
    signed: HashMap<u64, Node>,
}

impl AccountKey {
    pub fn from_seed(seed: &Hash) -> Self {
        let secret = h("tesseract/l2/key-secret", &[seed]);
        let ps: Node = h("tesseract/l2/key-pub-seed", &[seed])[..N]
            .try_into()
            .unwrap();
        let mut levels = vec![(0..KEY_SLOTS)
            .map(|p| wots::public_key::<Sha256>(&secret, &ps, &addr(p)))
            .collect::<Vec<_>>()];
        for l in 0..KEY_DEPTH {
            let next = levels[l]
                .chunks(2)
                .enumerate()
                .map(|(i, c)| key_node(&ps, l as u64 + 1, i as u64, &c[0], &c[1]))
                .collect();
            levels.push(next);
        }
        AccountKey {
            secret,
            ps,
            levels,
            signed: HashMap::new(),
        }
    }

    pub fn commitment(&self) -> Hash {
        commitment(&self.ps, &self.levels[KEY_DEPTH][0])
    }

    /// Sign `record` at `pos` as transaction `nonce` of `account`. Signing
    /// the same thing again returns the same bytes.
    pub fn sign(
        &mut self,
        rollup: &[u8],
        account: u64,
        nonce: u64,
        pos: u64,
        record: &[u8],
    ) -> Result<Vec<u8>, SignError> {
        if pos >= KEY_SLOTS {
            return Err(SignError::Exhausted);
        }
        let r: Node = h(
            "tesseract/l2/rand",
            &[
                &self.secret,
                rollup,
                &account.to_le_bytes(),
                &nonce.to_le_bytes(),
                record,
            ],
        )[..N]
            .try_into()
            .unwrap();
        let d = digest(&self.ps, &r, rollup, account, nonce, record);
        if *self.signed.entry(pos).or_insert(d) != d {
            return Err(SignError::PositionUsed);
        }
        let mut out = Vec::with_capacity(SIG_LEN);
        out.extend_from_slice(&self.ps);
        out.extend_from_slice(&r);
        for x in wots::sign::<Sha256>(&self.secret, &self.ps, &addr(pos), &d) {
            out.extend_from_slice(&x);
        }
        for l in 0..KEY_DEPTH {
            out.extend_from_slice(&self.levels[l][(pos >> l) as usize ^ 1]);
        }
        Ok(out)
    }
}

/// Does `sig` sign `record` as transaction `nonce` of `account`, with the
/// one-time key at `pos` of the key committed to by `key`?
pub fn verify(
    key: &Hash,
    rollup: &[u8],
    account: u64,
    nonce: u64,
    pos: u64,
    record: &[u8],
    sig: &[u8],
) -> bool {
    if sig.len() != SIG_LEN || pos >= KEY_SLOTS {
        return false;
    }
    let n: Vec<Node> = sig.chunks(N).map(|c| c.try_into().unwrap()).collect();
    let (ps, r) = (&n[0], &n[1]);
    let d = digest(ps, r, rollup, account, nonce, record);
    let Some(mut acc) = wots::pk_from_sig::<Sha256>(&n[2..2 + LEN], ps, &addr(pos), &d) else {
        return false;
    };
    for (l, sib) in n[2 + LEN..].iter().enumerate() {
        let i = pos >> l;
        let (a, b) = if i & 1 == 0 { (&acc, sib) } else { (sib, &acc) };
        acc = key_node(ps, l as u64 + 1, i >> 1, a, b);
    }
    commitment(ps, &acc) == *key
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_verifies_and_refuses_reuse() {
        let mut k = AccountKey::from_seed(&[1; 32]);
        let key = k.commitment();
        for pos in [0u64, 5, KEY_SLOTS - 1] {
            let s = k.sign(b"roll", 7, 40 + pos, pos, b"record").unwrap();
            assert_eq!(s.len(), SIG_LEN);
            assert!(verify(&key, b"roll", 7, 40 + pos, pos, b"record", &s));
            // Everything the digest binds.
            assert!(!verify(&key, b"rolm", 7, 40 + pos, pos, b"record", &s));
            assert!(!verify(&key, b"roll", 8, 40 + pos, pos, b"record", &s));
            assert!(!verify(&key, b"roll", 7, 41 + pos, pos, b"record", &s));
            assert!(!verify(&key, b"roll", 7, 40 + pos, pos, b"recorf", &s));
            assert!(!verify(&key, b"roll", 7, 40 + pos, pos ^ 1, b"record", &s));
            assert!(!verify(&[0; 32], b"roll", 7, 40 + pos, pos, b"record", &s));
            // Idempotent, but one record per position.
            assert_eq!(k.sign(b"roll", 7, 40 + pos, pos, b"record"), Ok(s));
            assert_eq!(
                k.sign(b"roll", 7, 40 + pos, pos, b"other"),
                Err(SignError::PositionUsed)
            );
        }
        assert_eq!(
            k.sign(b"roll", 7, 0, KEY_SLOTS, b"record"),
            Err(SignError::Exhausted)
        );
    }

    #[test]
    fn every_flipped_signature_byte_is_refused() {
        let mut k = AccountKey::from_seed(&[2; 32]);
        let key = k.commitment();
        let s = k.sign(b"r", 1, 3, 3, b"m").unwrap();
        for i in 0..s.len() {
            for mask in [0x01, 0x80, 0xff] {
                let mut t = s.clone();
                t[i] ^= mask;
                assert!(!verify(&key, b"r", 1, 3, 3, b"m", &t), "byte {i}");
            }
        }
    }
}
