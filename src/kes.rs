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
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::hash::{h, Hash};
use crate::merkle::{self, MerkleTree};

pub const VK_LEN: usize = ml_dsa_44::PK_LEN;
pub const SIG_LEN: usize = ml_dsa_44::SIG_LEN;
const CTX: &[u8] = b"tesseract/kes";

/// Secret state of an ML-DSA KES key: `chain` is the current period's
/// chain value, from which this and every later period's ML-DSA key
/// derives. Zeroed when the key evolves past it and on drop (SPEC §12).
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
    /// Append the wire form. `None`, appending nothing, when the
    /// verification key or signature is not its exact length or the
    /// path count is past one byte (issue #443: the form carries no
    /// vk/sig lengths, so a byte moved across their boundary used to
    /// encode byte-identically, and 256 nodes wrote a count byte of
    /// 0).
    pub fn encode(&self, out: &mut Vec<u8>) -> Option<()> {
        self.fits_fixed_widths().then(|| self.encode_unchecked(out))
    }

    /// Whether the params-independent fixed widths can be written
    /// exactly (issues #439, #443): vk and signature at their exact
    /// lengths, path count in one byte. Canonical depth, period and
    /// validity stay the decoder's and verifier's checks.
    pub(crate) fn fits_fixed_widths(&self) -> bool {
        self.vk.len() == VK_LEN
            && self.sig.len() == SIG_LEN
            && u8::try_from(self.path.len()).is_ok()
    }

    /// The total form, kept only for the header hash path
    /// (`KesSig` through `Header::encode` and `Header::hash`, and
    /// blocks). Refusing there is a hash-semantics decision of its
    /// own (issues #435, #443 name it open); this keeps those bytes
    /// identical. The justification envelope is not a hash input and
    /// refuses first (issue #439).
    pub(crate) fn encode_unchecked(&self, out: &mut Vec<u8>) {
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

impl Drop for KesSecret {
    fn drop(&mut self) {
        self.chain.zeroize();
    }
}

impl ZeroizeOnDrop for KesSecret {}

impl KesSecret {
    /// Create a key valid for `max_periods` periods (rounded up to a power of
    /// two for the tree). `seed` must be uniformly random and secret.
    pub fn generate(seed: &Hash, max_periods: u32) -> Self {
        assert!(max_periods > 0);
        let start = h("tesseract/kes/chain0", &[seed]);
        let mut chain = Zeroizing::new(start);
        let mut leaves = Vec::with_capacity(max_periods as usize);
        for _ in 0..max_periods {
            let (vk, _) = leaf_keypair(&chain);
            leaves.push(vk_leaf(&vk.into_bytes()));
            *chain = next(&chain);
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

    /// Move to the next period, overwriting the current one's chain secret
    /// with zeros. Returns false once the key is exhausted.
    pub fn evolve(&mut self) -> bool {
        if self.period + 1 >= self.max_periods {
            return false;
        }
        let n = Zeroizing::new(next(&self.chain));
        self.chain.zeroize();
        self.chain = *n;
        self.period += 1;
        true
    }

    /// Evolve forward until `period`. A key can never go backwards, and
    /// a refusal — an earlier period, or one the key does not have —
    /// leaves the key as it was (issue #329, as in the hash KES).
    pub fn evolve_to(&mut self, period: u32) -> bool {
        if period < self.period || period >= self.max_periods {
            return false;
        }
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

/// Verify under a declared lifetime, not a bare tree depth
/// (issue #317): 5 and 8 periods share depth 3, so depth alone let
/// an 8-period key's period-7 signature satisfy a 5-period verifier.
pub fn verify(pk: &Hash, max_periods: u32, period: u32, msg: &[u8], s: &KesSignature) -> bool {
    if period >= max_periods
        || s.period != period
        || s.path.len() != merkle::depth(u64::from(max_periods))
    {
        return false;
    }
    if !merkle::verify(pk, &vk_leaf(&s.vk), u64::from(period), &s.path) {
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

// ------------------------------------------------------------ scheme choice

use crate::hashkes::{self, HashKesSecret, HashKesSignature, HashKesState, PeriodAnchor, SlotSig};

/// Which KES construction the chain uses. A protocol parameter: every pool
/// on a chain uses the same one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KesScheme {
    /// Merkle tree of ML-DSA-44 keys, one per period (~3.9 KB signatures).
    MlDsa44,
    /// WOTS+ one-time key per slot under a two-layer hash tree (~1.5 KB signatures).
    HashWots,
    /// The same hash KES keys, but a header carries only the per-slot half
    /// of the signature (~0.8 KB). The per-period half, a
    /// [`PeriodAnchor`], is registered on chain once per pool per KES
    /// period (SPEC §7b).
    HashAnchored,
}

impl KesScheme {
    /// True for the constructions built on [`HashKesSecret`] (one-time
    /// keys, so signing progress must be checkpointed).
    pub fn is_hash(self) -> bool {
        matches!(self, KesScheme::HashWots | KesScheme::HashAnchored)
    }
}

pub enum KesKey {
    MlDsa(KesSecret),
    Hash(HashKesSecret),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KesSig {
    MlDsa(KesSignature),
    Hash(HashKesSignature),
    /// Per-slot half of a hash-KES signature; its period anchor is on chain.
    Slot(SlotSig),
}

impl KesSig {
    /// Whether every params-independent fixed width can be written
    /// exactly (issue #439): the ML-DSA verification key and
    /// signature at their exact lengths — the wire form carries no
    /// lengths, so a byte moved across their boundary is the same
    /// bytes — with its path count in one byte, or the hash forms'
    /// own #435 widths. Canonical depths, periods and ranges stay
    /// the decoder's check.
    pub(crate) fn fits_fixed_widths(&self) -> bool {
        match self {
            KesSig::MlDsa(s) => s.fits_fixed_widths(),
            KesSig::Hash(s) => s.fits_fixed_widths(),
            KesSig::Slot(s) => s.fits_fixed_widths(),
        }
    }

    pub fn encode(&self, out: &mut Vec<u8>) {
        // Header bytes are hash inputs, so this path stays total
        // (and truncating for hand-built values) until that
        // hash-semantics decision is taken; issues #435 and #443 name
        // it open. The standalone encoders and the justification
        // envelope (issue #439) refuse.
        match self {
            KesSig::MlDsa(s) => {
                out.push(0);
                s.encode_unchecked(out)
            }
            KesSig::Hash(s) => {
                out.push(1);
                s.encode_unchecked(out)
            }
            KesSig::Slot(s) => {
                out.push(2);
                s.encode_unchecked(out)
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
            KesScheme::HashWots | KesScheme::HashAnchored => {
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

    /// Sign for slot `offset` within the current period, in the form
    /// `scheme` puts in a header.
    pub fn sign(&mut self, scheme: KesScheme, offset: u64, msg: &[u8]) -> Option<KesSig> {
        match (self, scheme) {
            (KesKey::MlDsa(k), KesScheme::MlDsa44) => Some(KesSig::MlDsa(k.sign(msg))),
            (KesKey::Hash(k), KesScheme::HashWots) => k.sign(offset, msg).map(KesSig::Hash),
            (KesKey::Hash(k), KesScheme::HashAnchored) => {
                k.sign(offset, msg).map(|s| KesSig::Slot(s.slot_part()))
            }
            _ => None,
        }
    }

    /// The period anchor for relative KES `period`, which must not be
    /// before the key's current period (forward security: earlier periods'
    /// secrets are gone). None for the ML-DSA KES.
    pub fn anchor_at(&mut self, period: u32) -> Option<PeriodAnchor> {
        match self {
            // The current period's anchor comes from the bottom tree the
            // key signs with, built once.
            KesKey::Hash(k) if period == k.period() => Some(k.anchor()),
            KesKey::Hash(k) => k.anchor_at(period),
            KesKey::MlDsa(_) => None,
        }
    }
}

/// Verify a header signature under the chain's scheme.
pub fn verify_any(
    params: &crate::params::Params,
    pk: &Hash,
    period: u32,
    offset: u64,
    msg: &[u8],
    sig: &KesSig,
) -> bool {
    let (max_periods, slots_per_period) = (params.max_kes_periods, params.slots_per_kes_period);
    // One period domain for every scheme (issue #461): the ML-DSA
    // branch below has no per-slot key to check the offset against,
    // so without this bound a genuine signature verified at offsets
    // no period contains, while the hash branch refused them.
    if offset >= slots_per_period {
        return false;
    }
    match (params.kes_scheme(), sig) {
        (KesScheme::MlDsa44, KesSig::MlDsa(s)) => verify(pk, max_periods, period, msg, s),
        (KesScheme::HashWots, KesSig::Hash(s)) => {
            hashkes::verify(pk, max_periods, slots_per_period, period, offset, msg, s)
        }
        // An anchored signature needs the registered anchor: see
        // `verify_anchored`.
        _ => false,
    }
}

/// Verify a full hash-KES signature in an anchored-scheme header whose
/// period has no anchor on the branch yet, and return the anchor it proves
/// (SPEC §7b, self-anchoring headers). None if the signature is invalid.
pub fn verify_self_anchored(
    params: &crate::params::Params,
    pk: &Hash,
    period: u32,
    offset: u64,
    msg: &[u8],
    sig: &HashKesSignature,
) -> Option<PeriodAnchor> {
    hashkes::verify_and_anchor(
        pk,
        params.max_kes_periods,
        params.slots_per_kes_period,
        period,
        offset,
        msg,
        sig,
    )
}

/// Verify an anchored header signature against the pool's registered
/// anchor for the period. The anchor was checked against the pool's KES
/// public key when it was registered (`hashkes::verify_anchor`).
pub fn verify_anchored(
    params: &crate::params::Params,
    anchor: &PeriodAnchor,
    period: u32,
    offset: u64,
    msg: &[u8],
    sig: &SlotSig,
) -> bool {
    // The params know the lifetime, so enforce it here too rather
    // than resting only on the anchor-registration precondition
    // (issue #317).
    period < params.max_kes_periods
        && hashkes::verify_slot(
            anchor,
            params.slots_per_kes_period,
            period,
            offset,
            msg,
            sig,
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_verify_across_periods() {
        let mut k = KesSecret::generate(&[9; 32], 8);
        let pk = k.public_key();
        for p in 0..8 {
            let s = k.sign(b"header");
            assert!(verify(&pk, 8, p, b"header", &s));
            assert!(!verify(&pk, 8, p, b"other", &s));
            if p > 0 {
                assert!(!verify(&pk, 8, p - 1, b"header", &s));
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
        assert!(!verify(&pk, 8, 2, b"header", &forged));
        assert!(!k.evolve_to(2));
    }
}
