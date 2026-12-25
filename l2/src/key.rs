//! Account and attestor keys: a Merkle tree of WOTS+ one-time keys, the
//! SHA-256 instance of `tesseract::wots`. An account's tree has depth
//! `KEY_DEPTH`; an attestor picks its own.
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
use crate::state::TREE_DEPTH;

pub const KEY_DEPTH: usize = 10;
/// One-time keys per account key.
pub const KEY_SLOTS: u64 = 1 << KEY_DEPTH;
/// `pub_seed || r || 35 chain values || KEY_DEPTH path nodes`.
pub const SIG_LEN: usize = sig_len(KEY_DEPTH);

/// Length of a signature under a tree of depth `depth`.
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
        Self::with_depth(seed, KEY_DEPTH, 1 << KEY_DEPTH)
    }

    /// A tree of depth `depth` over `live` one-time keys, and nothing at the
    /// other places. Each key takes about 560 hashes; this uses all cores.
    fn with_depth(seed: &Hash, depth: usize, live: usize) -> Self {
        let secret = h("tesseract/l2/key-secret", &[seed]);
        let ps: Node = h("tesseract/l2/key-pub-seed", &[seed])[..N]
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
        AccountKey {
            secret,
            ps,
            levels,
            signed: HashMap::new(),
        }
    }

    pub fn commitment(&self) -> Hash {
        commitment(&self.ps, &self.levels.last().unwrap()[0])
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
        if pos >= self.levels[0].len() as u64 {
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
        let mut out = Vec::with_capacity(sig_len(self.levels.len() - 1));
        out.extend_from_slice(&self.ps);
        out.extend_from_slice(&r);
        for x in wots::sign::<Sha256>(&self.secret, &self.ps, &addr(pos), &d) {
            out.extend_from_slice(&x);
        }
        for (l, level) in self.levels.iter().rev().skip(1).rev().enumerate() {
            out.extend_from_slice(&level[(pos >> l) as usize ^ 1]);
        }
        Ok(out)
    }
}

/// Stands in the signed digest where an account's signature has the account:
/// the first number no account can have.
const ATTESTOR: u64 = 1 << TREE_DEPTH;

/// An attestor's key for one rollup. Return number `index` from Midnight takes
/// the one-time key at `index`, so nothing on chain has to say which are used,
/// and an attestor must never sign two returns with one number: that lets
/// anyone forge a third. Two rollups need two keys for the same reason.
pub struct AttestorKey {
    key: AccountKey,
    live: u64,
    rollup: Vec<u8>,
}

impl AttestorKey {
    /// The key of depth `depth`, for `2^depth` returns, that `secret` has for
    /// `rollup`.
    pub fn new(secret: &Hash, rollup: &[u8], depth: usize) -> Self {
        Self::partial(secret, rollup, depth, 1 << depth)
    }

    /// The same, good for the first `live` returns only and that much quicker
    /// to make: for simulations.
    pub fn partial(secret: &Hash, rollup: &[u8], depth: usize, live: usize) -> Self {
        let seed = h("tesseract/l2/attestor-key", &[secret, rollup]);
        AttestorKey {
            key: AccountKey::with_depth(&seed, depth, live),
            live: live as u64,
            rollup: rollup.to_vec(),
        }
    }

    /// Forget what was signed. A simulation tries returns the contract
    /// refuses; a real key must never do this.
    pub(crate) fn forget(&mut self) {
        self.key.signed.clear();
    }

    pub fn commitment(&self) -> Hash {
        self.key.commitment()
    }

    /// Sign return number `index`: `amount` lovelace for a new account under
    /// `key`.
    pub fn sign(&mut self, index: u64, key: &Hash, amount: u64) -> Result<Vec<u8>, SignError> {
        if index >= self.live {
            return Err(SignError::Exhausted);
        }
        let record = return_record(key, amount);
        self.key.sign(&self.rollup, ATTESTOR, index, index, &record)
    }
}

/// What an attestor signs for a return, besides the rollup and its number.
fn return_record(key: &Hash, amount: u64) -> Vec<u8> {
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
    implied(
        rollup,
        ATTESTOR,
        index,
        index,
        &return_record(key, amount),
        sig,
    ) == Some(*attestor)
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
    sig.len() == SIG_LEN && implied(rollup, account, nonce, pos, record, sig) == Some(*key)
}

/// The key commitment under which `sig` signs `record` with the one-time key
/// at `pos`, or `None` if it has no such length.
pub fn implied(
    rollup: &[u8],
    account: u64,
    nonce: u64,
    pos: u64,
    record: &[u8],
    sig: &[u8],
) -> Option<Hash> {
    let depth = (sig.len() / N).checked_sub(2 + LEN)?;
    if sig.len() != sig_len(depth) {
        return None;
    }
    let n: Vec<Node> = sig.chunks(N).map(|c| c.try_into().unwrap()).collect();
    let (ps, r) = (&n[0], &n[1]);
    let d = digest(ps, r, rollup, account, nonce, record);
    let mut acc = wots::pk_from_sig::<Sha256>(&n[2..2 + LEN], ps, &addr(pos), &d)?;
    let mut i = pos;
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
                // Nor as anything an account signs.
                let record = return_record(&[7; 32], 5);
                assert!(!verify(&key, b"roll", 0, i, i, &record, &s));
                // Another depth, or bytes too many or too few.
                for (n, cut) in [(16, 0), (0, 16), (1, 0), (0, 1), (0, s.len())] {
                    let t = [&s[..s.len() - cut], &vec![0; n]].concat();
                    assert!(!verify_return(&key, b"roll", i, &[7; 32], 5, &t));
                }
                // Twice is the same bytes, but never two returns.
                assert_eq!(a.sign(i, &[7; 32], 5), Ok(s));
                assert_eq!(a.sign(i, &[7; 32], 6), Err(SignError::PositionUsed));
            }
            let next = a.sign(1 << depth, &[7; 32], 5);
            assert_eq!(next, Err(SignError::Exhausted));
            let other = AttestorKey::new(&who, b"rolm", depth);
            assert_ne!(other.commitment(), key, "a key for each rollup");
        }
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
