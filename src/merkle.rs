//! Binary Merkle tree over 32-byte leaves, used by both the iVRF and the KES.

use crate::hash::{h, Hash};

/// A full tree, stored level by level. `levels[0]` is the (padded) leaf level.
#[derive(Clone)]
pub struct MerkleTree {
    levels: Vec<Vec<Hash>>,
    n_leaves: usize,
}

fn node(l: &Hash, r: &Hash) -> Hash {
    h("tesseract/merkle/node", &[l, r])
}

/// Merkle depth of a tree with `n` leaves (rounded up to a power of two):
/// 0 for zero or one leaf, otherwise `ceil(log2 n)`. Exact for every
/// `u64` (issue #300): the copies this replaces computed
/// `n.next_power_of_two().trailing_zeros()`, which panics in debug builds
/// above 2^63 — reachable because `genesis::params_sane` does not bound
/// `slots_per_epoch` above, so a peer header could panic a decoder SPEC
/// §6a requires to be total — and in release only landed on the exact 64
/// because the wrapped power of two is zero.
pub fn depth(n: u64) -> usize {
    if n <= 1 {
        0
    } else {
        64 - (n - 1).leading_zeros() as usize
    }
}

fn empty_leaf() -> Hash {
    h("tesseract/merkle/empty", &[])
}

impl MerkleTree {
    pub fn new(leaves: Vec<Hash>) -> Self {
        assert!(!leaves.is_empty(), "Merkle tree needs at least one leaf");
        let n_leaves = leaves.len();
        let width = n_leaves.next_power_of_two();
        let mut level = leaves;
        level.resize(width, empty_leaf());
        let mut levels = vec![level];
        while levels.last().unwrap().len() > 1 {
            let prev = levels.last().unwrap();
            let next = prev.chunks(2).map(|c| node(&c[0], &c[1])).collect();
            levels.push(next);
        }
        MerkleTree { levels, n_leaves }
    }

    pub fn root(&self) -> Hash {
        self.levels.last().unwrap()[0]
    }

    pub fn depth(&self) -> usize {
        self.levels.len() - 1
    }

    pub fn len(&self) -> usize {
        self.n_leaves
    }

    pub fn is_empty(&self) -> bool {
        self.n_leaves == 0
    }

    /// Authentication path (sibling hashes, bottom-up) for leaf `index`.
    pub fn prove(&self, index: usize) -> Vec<Hash> {
        assert!(index < self.n_leaves, "leaf index out of range");
        let mut path = Vec::with_capacity(self.depth());
        let mut i = index;
        for level in &self.levels[..self.depth()] {
            path.push(level[i ^ 1]);
            i >>= 1;
        }
        path
    }
}

/// Check that `leaf` sits at `index` under `root`. The path length fixes the
/// tree depth, so callers must check it against the depth they expect.
/// The index is `u64`, not `usize` (issue #327): on wasm32 a `usize`
/// index dropped bits >= 32 before the fold, so the light client
/// accepted an iVRF proof folded for `index mod 2^32` at
/// `index + k*2^32` — with the full-index output — and refused the
/// honest high proof, the opposite of a 64-bit node on a genesis
/// both accepted.
pub fn verify(root: &Hash, leaf: &Hash, index: u64, path: &[Hash]) -> bool {
    if path.len() < 64 && index >> path.len() != 0 {
        return false;
    }
    let mut acc = *leaf;
    let mut i = index;
    for sib in path {
        acc = if i & 1 == 0 {
            node(&acc, sib)
        } else {
            node(sib, &acc)
        };
        i >>= 1;
    }
    &acc == root
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaves(n: usize) -> Vec<Hash> {
        (0..n)
            .map(|i| h("t", &[&(i as u64).to_le_bytes()]))
            .collect()
    }

    #[test]
    fn every_leaf_verifies_and_wrong_ones_do_not() {
        for n in [1, 2, 3, 7, 8, 33] {
            let ls = leaves(n);
            let t = MerkleTree::new(ls.clone());
            for (i, l) in ls.iter().enumerate() {
                let p = t.prove(i);
                assert!(verify(&t.root(), l, i as u64, &p));
                assert!(!verify(&t.root(), &[0u8; 32], i as u64, &p));
                if n > 1 {
                    assert!(!verify(&t.root(), l, ((i + 1) % n) as u64, &p));
                }
            }
        }
    }

    #[test]
    fn node_vectors_match_the_gpu_merkle_probe() {
        // The same two vectors are pinned in bench/gpu-merkle/test_probe.py
        // against the standalone C++/CUDA parent hash, so a framing or
        // domain-tag change here (or there) fails instead of the probe
        // silently benchmarking a hash consensus no longer uses.
        assert_eq!(
            crate::hash::hex(&node(&[0u8; 32], &[0u8; 32])),
            "611ee5be362419a19ec0e05dadef54ba01368ead376d9f03993d2a8359354f0e"
        );
        let l: Hash = std::array::from_fn(|i| i as u8);
        let r: Hash = std::array::from_fn(|i| (i + 32) as u8);
        assert_eq!(
            crate::hash::hex(&node(&l, &r)),
            "4ec382e46b71a39741e813bec6efa17095dcac1e6b24dad94c4cc592b8ecdd05"
        );
    }

    #[test]
    fn index_beyond_depth_is_rejected() {
        let ls = leaves(4);
        let t = MerkleTree::new(ls.clone());
        let p = t.prove(1);
        assert!(!verify(&t.root(), &ls[1], 1 + 4, &p));
    }
}
