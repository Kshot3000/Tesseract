//! Post-quantum key-evolving signatures (KES) for block signing.
//!
//! Cardano signs block headers with a KES key so that a key stolen today
//! cannot forge blocks for *earlier* periods (forward security). Today's KES is
//! a sum-composition over Ed25519. Here each period gets its own ML-DSA-44
//! (FIPS 204) key pair, and the public key is the Merkle root over the hashes
//! of all period verification keys.
//!
//! Forward security comes from how leaf seeds are derived: a one-way chain
//! `s_{t+1} = H(s_t)`, with leaf seed `H'(s_t)` for period `t`. Evolving the key
//! overwrites `s_t`, and nothing left in memory lets the holder go back.
//!
//! Signature = period + ML-DSA verification key + ML-DSA signature + Merkle path.
//! With 64 periods that is 1312 + 2420 + 6*32 + 4 = 3928 bytes.

use fips204::ml_dsa_44;
use fips204::traits::{KeyGen, SerDes, Signer, Verifier};

use crate::hash::{h, Hash};
use crate::merkle::{self, MerkleTree};

pub const VK_LEN: usize = ml_dsa_44::PK_LEN;
pub const SIG_LEN: usize = ml_dsa_44::SIG_LEN;
const CTX: &[u8] = b"tesseract/kes";

pub struct KesSecret {
    period: u32,
    max_periods: u32,
    chain: Hash,
    tree: MerkleTree,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KesSignature {
    pub period: u32,
    pub vk: Vec<u8>,
    pub sig: Vec<u8>,
    pub path: Vec<Hash>,
}

impl KesSignature {
    pub fn encode(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.period.to_le_bytes());
        out.extend_from_slice(&self.vk);
        out.extend_from_slice(&self.sig);
        out.push(self.path.len() as u8);
        for p in &self.path {
            out.extend_from_slice(p);
        }
    }
}

fn leaf_keypair(chain: &Hash) -> (ml_dsa_44::PublicKey, ml_dsa_44::PrivateKey) {
    ml_dsa_44::KG::keygen_from_seed(&h("tesseract/kes/leaf-seed", &[chain]))
}

fn next(chain: &Hash) -> Hash {
    h("tesseract/kes/next", &[chain])
}

fn vk_leaf(vk: &[u8]) -> Hash {
    h("tesseract/kes/vk", &[vk])
}

impl KesSecret {
    /// Create a key valid for `max_periods` periods (rounded up to a power of
    /// two for the tree). `seed` must be uniformly random and secret.
    pub fn generate(seed: &Hash, max_periods: u32) -> Self {
        assert!(max_periods > 0);
        let start = h("tesseract/kes/chain0", &[seed]);
        let mut chain = start;
        let mut leaves = Vec::with_capacity(max_periods as usize);
        for _ in 0..max_periods {
            let (vk, _) = leaf_keypair(&chain);
            leaves.push(vk_leaf(&vk.into_bytes()));
            chain = next(&chain);
        }
        KesSecret {
            period: 0,
            max_periods,
            chain: start,
            tree: MerkleTree::new(leaves),
        }
    }

    pub fn public_key(&self) -> Hash {
        self.tree.root()
    }

    pub fn period(&self) -> u32 {
        self.period
    }

    pub fn depth(&self) -> usize {
        self.tree.depth()
    }

    /// Move to the next period, erasing the current one's secret.
    /// Returns false once the key is exhausted.
    pub fn evolve(&mut self) -> bool {
        if self.period + 1 >= self.max_periods {
            return false;
        }
        self.chain = next(&self.chain);
        self.period += 1;
        true
    }

    /// Evolve forward until `period`. A key can never go backwards.
    pub fn evolve_to(&mut self, period: u32) -> bool {
        while self.period < period {
            if !self.evolve() {
                return false;
            }
        }
        self.period == period
    }

    pub fn sign(&self, msg: &[u8]) -> KesSignature {
        let (vk, sk) = leaf_keypair(&self.chain);
        // Hedged signing: fresh OS randomness mixed into ML-DSA's nonce.
        let sig = sk.try_sign(msg, CTX).expect("ML-DSA signing failed");
        KesSignature {
            period: self.period,
            vk: vk.into_bytes().to_vec(),
            sig: sig.to_vec(),
            path: self.tree.prove(self.period as usize),
        }
    }
}

pub fn verify(pk: &Hash, depth: usize, period: u32, msg: &[u8], s: &KesSignature) -> bool {
    if s.period != period || s.path.len() != depth {
        return false;
    }
    if !merkle::verify(pk, &vk_leaf(&s.vk), period as usize, &s.path) {
        return false;
    }
    let (Ok(vk_bytes), Ok(sig)) = (
        <[u8; VK_LEN]>::try_from(s.vk.as_slice()),
        <[u8; SIG_LEN]>::try_from(s.sig.as_slice()),
    ) else {
        return false;
    };
    let Ok(vk) = ml_dsa_44::PublicKey::try_from_bytes(vk_bytes) else {
        return false;
    };
    vk.verify(msg, &sig, CTX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_verify_across_periods() {
        let mut k = KesSecret::generate(&[9; 32], 8);
        let pk = k.public_key();
        let d = k.depth();
        for p in 0..8 {
            let s = k.sign(b"header");
            assert!(verify(&pk, d, p, b"header", &s));
            assert!(!verify(&pk, d, p, b"other", &s));
            if p > 0 {
                assert!(!verify(&pk, d, p - 1, b"header", &s));
            }
            let more = k.evolve();
            assert_eq!(more, p < 7);
        }
    }

    #[test]
    fn evolved_key_cannot_sign_for_past_period() {
        let mut k = KesSecret::generate(&[9; 32], 8);
        let pk = k.public_key();
        assert!(k.evolve_to(5));
        let s = k.sign(b"header");
        // Relabelling the period does not help: the Merkle path pins it.
        let mut forged = s.clone();
        forged.period = 2;
        assert!(!verify(&pk, k.depth(), 2, b"header", &forged));
        assert!(!k.evolve_to(2));
    }
}

// ------------------------------------------------------------ scheme choice

use crate::hashkes::{self, HashKesSecret, HashKesSignature, HashKesState, TopMaterial};

/// Which KES construction the chain uses. A protocol parameter: every pool
/// on a chain uses the same one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KesScheme {
    /// Merkle tree of ML-DSA-44 keys, one per period (~3.9 KB signatures).
    MlDsa44,
    /// WOTS+ one-time key per slot under a two-layer hash tree (~1.5 KB signatures).
    HashWots,
}

pub enum KesKey {
    MlDsa(KesSecret),
    Hash(HashKesSecret),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KesSig {
    MlDsa(KesSignature),
    Hash(HashKesSignature),
}

impl KesSig {
    pub fn encode(&self, out: &mut Vec<u8>) {
        match self {
            KesSig::MlDsa(s) => {
                out.push(0);
                s.encode(out)
            }
            KesSig::Hash(s) => {
                out.push(1);
                s.encode(out)
            }
        }
    }
}

impl KesKey {
    pub fn generate(
        scheme: KesScheme,
        seed: &Hash,
        max_periods: u32,
        slots_per_period: u64,
    ) -> Self {
        match scheme {
            KesScheme::MlDsa44 => KesKey::MlDsa(KesSecret::generate(seed, max_periods)),
            KesScheme::HashWots => {
                KesKey::Hash(HashKesSecret::generate(seed, max_periods, slots_per_period))
            }
        }
    }

    pub fn public_key(&self) -> Hash {
        match self {
            KesKey::MlDsa(k) => k.public_key(),
            KesKey::Hash(k) => k.public_key(),
        }
    }

    pub fn evolve_to(&mut self, period: u32) -> bool {
        match self {
            KesKey::MlDsa(k) => k.evolve_to(period),
            KesKey::Hash(k) => k.evolve_to(period),
        }
    }

    /// Signing-progress checkpoint for the hash KES (see
    /// `hashkes::HashKesState`); None for the ML-DSA KES, whose per-period
    /// keys are not one-time keys.
    pub fn hash_checkpoint(&self) -> Option<HashKesState> {
        match self {
            KesKey::Hash(k) => Some(k.checkpoint()),
            KesKey::MlDsa(_) => None,
        }
    }

    /// Regenerate a hash-KES key from `seed` restored to a checkpoint, so a
    /// restarted forger cannot re-sign a slot (see `HashKesSecret::restore`).
    pub fn restore_hash(
        seed: &Hash,
        max_periods: u32,
        slots_per_period: u64,
        state: &HashKesState,
    ) -> Option<Self> {
        HashKesSecret::restore(seed, max_periods, slots_per_period, state).map(KesKey::Hash)
    }

    /// The once-per-period top material for the hash KES (SPEC §4b): the
    /// part of the signature that every header of a period would otherwise
    /// repeat. None for the ML-DSA KES, which carries its period key in each
    /// signature.
    pub fn top_material(&mut self, period: u32) -> Option<TopMaterial> {
        match self {
            KesKey::Hash(k) => k.top_material(period),
            KesKey::MlDsa(_) => None,
        }
    }

    /// The once-per-period top material for a period the key has not evolved
    /// to yet, built without advancing the signing state (see
    /// [`HashKesSecret::top_material_ahead`]). A pool uses this to
    /// pre-register the next period's material while it is still signing the
    /// current one. None for the ML-DSA KES.
    pub fn top_material_ahead(&self, period: u32) -> Option<TopMaterial> {
        match self {
            KesKey::Hash(k) => k.top_material_ahead(period),
            KesKey::MlDsa(_) => None,
        }
    }

    /// Sign for slot `offset` within the current period.
    pub fn sign(&mut self, offset: u64, msg: &[u8]) -> Option<KesSig> {
        match self {
            KesKey::MlDsa(k) => Some(KesSig::MlDsa(k.sign(msg))),
            KesKey::Hash(k) => k.sign(offset, msg).map(KesSig::Hash),
        }
    }
}

/// Verify a header signature under the chain's scheme. `top` is the
/// registered top material for the header's period; it must be present for
/// the hash KES and is ignored by the ML-DSA KES.
pub fn verify_any(
    params: &crate::params::Params,
    pk: &Hash,
    period: u32,
    offset: u64,
    msg: &[u8],
    sig: &KesSig,
    top: Option<&TopMaterial>,
) -> bool {
    let (max_periods, slots_per_period) = (params.max_kes_periods, params.slots_per_kes_period);
    match (params.kes_scheme(), sig) {
        (KesScheme::MlDsa44, KesSig::MlDsa(s)) => {
            let d = (max_periods as u64).next_power_of_two().trailing_zeros() as usize;
            verify(pk, d, period, msg, s)
        }
        (KesScheme::HashWots, KesSig::Hash(s)) => {
            let Some(top) = top else {
                return false;
            };
            hashkes::verify(
                pk,
                max_periods,
                slots_per_period,
                period,
                offset,
                msg,
                s,
                top,
            )
        }
        _ => false,
    }
}
