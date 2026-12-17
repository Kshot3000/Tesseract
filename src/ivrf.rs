//! Indexed VRF (iVRF): hash-based, post-quantum leader election.
//!
//! Ouroboros Praos elects slot leaders with an elliptic-curve VRF (ECVRF over
//! Ed25519), which Shor's algorithm breaks. Following Esgin et al., "A New Look
//! at Blockchain Leader Election: Simple, Efficient, Sustainable and
//! Post-Quantum" (ePrint 2022/993), we replace it with an *indexed* VRF built
//! only from a hash function:
//!
//! * For epoch `e`, a pool derives one secret value per slot,
//!   `v_i = H(seed, e, i)`, and publishes the Merkle root over `H(v_i)`.
//!   That root is the pool's **commitment** for the epoch.
//! * To claim slot `i` it reveals `v_i` and its Merkle path. The outputs are
//!   `H(v_i, nonce)`, so they are **unique** (the commitment pins `v_i`) and
//!   **unpredictable** to anyone who has not seen `v_i`.
//!
//! The one rule that makes this safe: the commitment for epoch `e` must be
//! fixed on chain *before* epoch `e`'s randomness nonce can be influenced.
//! Otherwise a pool could grind its secret values against a known nonce.
//! `ledger.rs` enforces that rule.

use crate::hash::{h, Hash};
use crate::merkle::{self, MerkleTree};
use zeroize::{Zeroize, ZeroizeOnDrop};

/// Secret iVRF key for one pool and one epoch.
/// A pool's iVRF key for one epoch. `seed` is secret until the slot values
/// it derives are revealed one by one; zeroed on drop (SPEC §12).
pub struct IvrfKey {
    seed: Hash,
    epoch: u64,
    tree: MerkleTree,
}

/// What a block reveals to prove it won its slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IvrfProof {
    pub value: Hash,
    pub path: Vec<Hash>,
}

/// The two independent outputs, as in Praos: one for the leader check, one
/// that feeds the next epoch's randomness.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IvrfOutput {
    pub leader: Hash,
    pub nonce: Hash,
}

fn value(seed: &Hash, epoch: u64, index: u64) -> Hash {
    h(
        "tesseract/ivrf/value",
        &[seed, &epoch.to_le_bytes(), &index.to_le_bytes()],
    )
}

fn leaf(v: &Hash) -> Hash {
    h("tesseract/ivrf/leaf", &[v])
}

fn outputs(commitment: &Hash, v: &Hash, nonce: &Hash, index: u64) -> IvrfOutput {
    let i = index.to_le_bytes();
    IvrfOutput {
        leader: h("tesseract/ivrf/leader", &[commitment, v, nonce, &i]),
        nonce: h("tesseract/ivrf/nonce", &[commitment, v, nonce, &i]),
    }
}

impl Drop for IvrfKey {
    fn drop(&mut self) {
        self.seed.zeroize();
    }
}

impl ZeroizeOnDrop for IvrfKey {}

impl IvrfKey {
    /// Build the key for `epoch` with `slots` slots. `master_seed` must be a
    /// uniformly random 32-byte secret kept by the pool. `slots` must be
    /// positive: a zero-slot epoch has no slot a leader proof can be for,
    /// and an empty leaf set is not a tree.
    pub fn generate(master_seed: &Hash, epoch: u64, slots: u64) -> Self {
        assert!(slots > 0, "ivrf slots per epoch must be positive");
        let seed = h(
            "tesseract/ivrf/epoch-seed",
            &[master_seed, &epoch.to_le_bytes()],
        );
        let leaves = (0..slots).map(|i| leaf(&value(&seed, epoch, i))).collect();
        IvrfKey {
            seed,
            epoch,
            tree: MerkleTree::new(leaves),
        }
    }

    pub fn commitment(&self) -> Hash {
        self.tree.root()
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Whether this key can evaluate slot `index` of an epoch of
    /// `slots_per_epoch` slots (issue #399): `index` inside the
    /// epoch itself (issue #453), the tree depth the verifier
    /// demands for that epoch, and a leaf at `index`.
    /// Depth, not exact length, as in issue #349 — a 16-leaf key
    /// under a 10-slot epoch shares depth 4 and is what the
    /// verifier intentionally accepts, but its leaves 10..=15 are
    /// no slots of that epoch, and a zero-slot epoch has none at
    /// all. Checked before any nonce, key, or anchor work by the
    /// forger's `Option` consumers,
    /// which used to panic past the key and, in range at the wrong
    /// depth, spend the forward-only KES key on a header refused
    /// on path length.
    pub fn can_eval(&self, slots_per_epoch: u64, index: u64) -> bool {
        index < slots_per_epoch
            && self.tree.depth() == depth_for(slots_per_epoch)
            && index < u64::try_from(self.tree.len()).unwrap_or(u64::MAX)
    }

    /// Whether this key covers a whole epoch of `slots_per_epoch`
    /// slots (issue #399): the depth above and at least one leaf
    /// per slot, so a count over the epoch is never partial.
    pub fn covers_epoch(&self, slots_per_epoch: u64) -> bool {
        slots_per_epoch > 0
            && self.tree.depth() == depth_for(slots_per_epoch)
            && u64::try_from(self.tree.len()).unwrap_or(u64::MAX) >= slots_per_epoch
    }

    /// [`IvrfKey::eval`] under the [`IvrfKey::can_eval`] check:
    /// `None` for an index outside the epoch or a key whose shape
    /// drifted from it, never a panic or a proof of the wrong depth.
    pub fn eval_checked(
        &self,
        slots_per_epoch: u64,
        index: u64,
        nonce: &Hash,
    ) -> Option<(IvrfOutput, IvrfProof)> {
        self.can_eval(slots_per_epoch, index)
            .then(|| self.eval(index, nonce))
    }

    /// Evaluate at slot `index` (0-based within the epoch) under
    /// `nonce`. Panics past the key's leaves: this form has no
    /// refusal channel, so callers guard the index themselves
    /// (the FFI does) or use [`IvrfKey::eval_checked`].
    pub fn eval(&self, index: u64, nonce: &Hash) -> (IvrfOutput, IvrfProof) {
        let v = value(&self.seed, self.epoch, index);
        let out = outputs(&self.commitment(), &v, nonce, index);
        let proof = IvrfProof {
            value: v,
            // try_from, not `as` (issue #327): an out-of-range index
            // panics here as it does in `prove`, instead of aliasing
            // onto a stored leaf on wasm32.
            path: self
                .tree
                .prove(usize::try_from(index).expect("leaf index out of range")),
        };
        (out, proof)
    }
}

/// Verify a proof against a pool's commitment for an epoch of
/// `slots_per_epoch` slots (issue #465). The declared epoch, not a
/// bare Merkle depth: depth alone cannot tell a 10-slot epoch from
/// a 16-slot one, so a same-depth key's genuine proofs verified at
/// indices past the end of the epoch (and a 1-leaf key at index 0
/// of a zero-slot epoch). An index outside the epoch is refused,
/// and the path must be exactly the depth that epoch demands, so
/// a proof cannot pick its own tree shape either. The verifier-side
/// twin of the producer bound in [`IvrfKey::can_eval`] (#453).
pub fn verify(
    commitment: &Hash,
    slots_per_epoch: u64,
    index: u64,
    nonce: &Hash,
    proof: &IvrfProof,
) -> Option<IvrfOutput> {
    if index >= slots_per_epoch || proof.path.len() != depth_for(slots_per_epoch) {
        return None;
    }
    if !merkle::verify(commitment, &leaf(&proof.value), index, &proof.path) {
        return None;
    }
    Some(outputs(commitment, &proof.value, nonce, index))
}

/// Merkle depth for an epoch of `slots` slots.
pub fn depth_for(slots: u64) -> usize {
    merkle::depth(slots)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eval_verifies_and_is_unique() {
        let k = IvrfKey::generate(&[7; 32], 3, 100);
        let nonce = [1u8; 32];
        for i in [0u64, 1, 42, 99] {
            let (out, proof) = k.eval(i, &nonce);
            assert_eq!(verify(&k.commitment(), 100, i, &nonce, &proof), Some(out));
            // The same proof cannot be reused at another slot.
            assert_eq!(
                verify(&k.commitment(), 100, (i + 1) % 100, &nonce, &proof),
                None
            );
            // A different secret value is rejected: one output per slot.
            let mut forged = proof.clone();
            forged.value[0] ^= 1;
            assert_eq!(verify(&k.commitment(), 100, i, &nonce, &forged), None);
        }
    }

    #[test]
    fn output_depends_on_nonce_and_epoch() {
        let k = IvrfKey::generate(&[7; 32], 3, 16);
        let (a, _) = k.eval(5, &[1; 32]);
        let (b, _) = k.eval(5, &[2; 32]);
        assert_ne!(a.leader, b.leader);
        let k4 = IvrfKey::generate(&[7; 32], 4, 16);
        assert_ne!(k.commitment(), k4.commitment());
    }

    #[test]
    fn wrong_depth_rejected() {
        let k = IvrfKey::generate(&[7; 32], 0, 16);
        let (_, mut p) = k.eval(3, &[0; 32]);
        p.path.pop();
        assert_eq!(verify(&k.commitment(), 16, 3, &[0; 32], &p), None);
    }
}
