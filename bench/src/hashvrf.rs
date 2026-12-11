//! A hash-based VRF for slot leader election, built from a Merkle commitment.
//!
//! This is a research prototype for comparison, not a vetted construction.
//!
//! Idea: before an epoch's randomness (nonce) is fixed, a stake pool commits
//! to one secret per slot, `x_i = H("leaf-secret" || seed || i)`, by
//! registering the Merkle root of `H("leaf" || x_i)`. For slot `i` with epoch
//! nonce `eta`, the VRF output is `y = H("out" || x_i || eta)` and the proof is
//! `x_i` plus the Merkle path. Security rests only on SHA3-256:
//!
//! * Uniqueness: the root binds exactly one `x_i` per slot (collision resistance),
//!   so a pool cannot produce two outputs for one slot.
//! * Pseudorandomness: `x_i` stays secret until the pool reveals it in a block
//!   it leads, and the commitment precedes `eta`, so there is nothing to grind.
//! * Post-quantum: Grover only halves preimage security, leaving ~128 bits.
//!
//! Costs: the root must be (re)registered on chain once per epoch and keygen
//! hashes ~2^20 times. A revealed `x_i` is single-use for that slot only.

use sha3::{Digest, Sha3_256};

pub type H = [u8; 32];

fn h(parts: &[&[u8]]) -> H {
    let mut d = Sha3_256::new();
    for p in parts {
        d.update(p);
    }
    d.finalize().into()
}

pub struct HashVrfKey {
    seed: [u8; 32],
    depth: usize,
    /// levels[0] = leaves, levels[depth] = [root]
    levels: Vec<Vec<H>>,
}

pub struct Proof {
    pub secret: H,
    pub path: Vec<H>,
}

pub fn proof_len(depth: usize) -> usize {
    32 * (depth + 1)
}

impl HashVrfKey {
    pub fn generate(seed: [u8; 32], depth: usize) -> Self {
        let n = 1usize << depth;
        let leaves: Vec<H> = (0..n as u64)
            .map(|i| {
                let x = h(&[b"leaf-secret", &seed, &i.to_le_bytes()]);
                h(&[b"leaf", &x])
            })
            .collect();
        let mut levels = vec![leaves];
        while levels.last().unwrap().len() > 1 {
            let prev = levels.last().unwrap();
            let next = prev
                .chunks(2)
                .map(|c| h(&[b"node", &c[0], &c[1]]))
                .collect();
            levels.push(next);
        }
        HashVrfKey {
            seed,
            depth,
            levels,
        }
    }

    pub fn root(&self) -> H {
        self.levels[self.depth][0]
    }

    pub fn prove(&self, slot: u64, nonce: &H) -> (H, Proof) {
        let x = h(&[b"leaf-secret", &self.seed, &slot.to_le_bytes()]);
        let mut idx = slot as usize;
        let mut path = Vec::with_capacity(self.depth);
        for level in self.levels.iter().take(self.depth) {
            path.push(level[idx ^ 1]);
            idx >>= 1;
        }
        (h(&[b"out", &x, nonce]), Proof { secret: x, path })
    }
}

/// Returns the VRF output if the proof is valid for `root`.
pub fn verify(root: &H, depth: usize, slot: u64, nonce: &H, p: &Proof) -> Option<H> {
    if p.path.len() != depth || slot >= (1u64 << depth) {
        return None;
    }
    let mut cur = h(&[b"leaf", &p.secret]);
    let mut idx = slot;
    for sib in &p.path {
        cur = if idx & 1 == 0 {
            h(&[b"node", &cur, sib])
        } else {
            h(&[b"node", sib, &cur])
        };
        idx >>= 1;
    }
    (cur == *root).then(|| h(&[b"out", &p.secret, nonce]))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip_and_reject() {
        let k = HashVrfKey::generate([1; 32], 8);
        let n = [2; 32];
        let (y, p) = k.prove(77, &n);
        assert_eq!(verify(&k.root(), 8, 77, &n, &p), Some(y));
        assert_eq!(verify(&k.root(), 8, 78, &n, &p), None);
        let mut bad = Proof {
            secret: p.secret,
            path: p.path.clone(),
        };
        bad.secret[0] ^= 1;
        assert_eq!(verify(&k.root(), 8, 77, &n, &bad), None);
    }
}
