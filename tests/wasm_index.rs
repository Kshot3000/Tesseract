//! Issue #327: Merkle/iVRF indices are `u64` end to end. On wasm32 the
//! old `index as usize` dropped bits >= 32 before the path fold, so the
//! light client accepted a proof folded for `index mod 2^32` at
//! `index + k*2^32` (with the full-index leader output) and refused the
//! honest high proof — the opposite of a 64-bit node. These tests pin
//! the depth-33+ semantics natively; the `u64` signatures make the
//! truncation unrepresentable, and the pre/post wasm32 probe is recorded
//! in the PR. A commitment is an arbitrary registered hash, so a crafted
//! path is the cheap honest shape of a huge-epoch proof.

use tesseract::hash::{h, Hash};
use tesseract::ivrf::{self, IvrfProof};
use tesseract::merkle;

fn fold(leaf: Hash, mut i: u64, path: &[Hash]) -> Hash {
    let mut acc = leaf;
    for sib in path {
        acc = if i & 1 == 0 {
            h("tesseract/merkle/node", &[&acc, sib])
        } else {
            h("tesseract/merkle/node", &[sib, &acc])
        };
        i >>= 1;
    }
    acc
}

fn crafted(depth: u8) -> (Hash, IvrfProof) {
    let v = [7u8; 32];
    let leaf = h("tesseract/ivrf/leaf", &[&v]);
    let path: Vec<Hash> = (0..depth).map(|i| [i + 1; 32]).collect();
    (leaf, IvrfProof { value: v, path })
}

#[test]
fn high_index_proof_verifies_and_low_alias_does_not() {
    let (leaf, proof) = crafted(33);
    let nonce = [1u8; 32];
    let hi = 1u64 << 32;
    let low_root = fold(leaf, 0, &proof.path);
    let hi_root = fold(leaf, hi, &proof.path);
    // A declared 2^33-slot epoch is depth 33 (issue #465: verify
    // takes the epoch, not the bare depth).
    let slots = 1u64 << 33;
    assert!(ivrf::verify(&low_root, slots, 0, &nonce, &proof).is_some());
    // The wasm32 alias: the low fold presented at 2^32.
    assert_eq!(ivrf::verify(&low_root, slots, hi, &nonce, &proof), None);
    // The honest high fold, and not at the truncated index.
    assert!(ivrf::verify(&hi_root, slots, hi, &nonce, &proof).is_some());
    assert_eq!(ivrf::verify(&hi_root, slots, 0, &nonce, &proof), None);
    // Index 2^33 is past the declared epoch, so it now refuses at
    // the epoch bound before any fold; pin the pure Merkle refusal
    // of that same beyond-depth index directly, since the epoch
    // bound masks it above.
    assert_eq!(ivrf::verify(&hi_root, slots, 1 << 33, &nonce, &proof), None);
    assert!(!merkle::verify(&hi_root, &leaf, 1 << 33, &proof.path));
}

#[test]
fn merkle_index_is_exact_at_depth_64() {
    let (leaf, proof) = crafted(64);
    let root = fold(leaf, u64::MAX, &proof.path);
    assert!(merkle::verify(&root, &leaf, u64::MAX, &proof.path));
    assert!(!merkle::verify(
        &root,
        &leaf,
        u64::from(u32::MAX),
        &proof.path
    ));
}
