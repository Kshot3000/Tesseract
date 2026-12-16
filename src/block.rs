//! Block headers, operational certificates and cold keys.

use ed25519_dalek::VerifyingKey;
use fips205::slh_dsa_sha2_128s as slh;
use fips205::traits::{KeyGen, SerDes, Signer, Verifier};

use crate::hash::{h, Hash};
use crate::hashkes::PeriodAnchor;
use crate::ivrf::IvrfProof;
use crate::kes::KesSig;
use crate::scheme::HEADER_DOMAIN;

pub const COLD_VK_LEN: usize = slh::PK_LEN;
pub const COLD_SIG_LEN: usize = slh::SIG_LEN;
const OPCERT_CTX: &[u8] = b"tesseract/opcert";

/// A pool's long-lived cold key: SLH-DSA-SHA2-128s (FIPS 205). In Cardano this
/// is Ed25519 and is kept offline. It only signs operational certificates,
/// which are registered on chain a few times a year, so SLH-DSA's slow signing
/// (~0.2 s) and 7,856-byte signatures never touch a header. In exchange its
/// security rests on hash functions alone and its public key is 32 bytes.
pub struct ColdKey {
    pub vk: Vec<u8>,
    sk: slh::PrivateKey,
}

// The only secret field, the SLH-DSA private key, zeroizes itself on drop
// (fips205 derives ZeroizeOnDrop; `tests/zeroize.rs` checks it).
impl zeroize::ZeroizeOnDrop for ColdKey {}

impl ColdKey {
    pub fn from_seed(seed: &Hash) -> Self {
        let part = |tag: &str| -> zeroize::Zeroizing<[u8; 16]> {
            zeroize::Zeroizing::new(h(tag, &[seed])[..16].try_into().unwrap())
        };
        let (vk, sk) = slh::KG::keygen_from_seed(
            &part("tesseract/cold/sk-seed"),
            &part("tesseract/cold/sk-prf"),
            &part("tesseract/cold/pk-seed"),
        );
        ColdKey {
            vk: vk.into_bytes().to_vec(),
            sk,
        }
    }

    pub fn pool_id(&self) -> Hash {
        pool_id(&self.vk)
    }

    /// Delegate block signing for header scheme `scheme_id` to a KES key
    /// and, in eras that need one, a classical Ed25519 hot key.
    pub fn issue_opcert(
        &self,
        scheme_id: u8,
        classical_vk: Option<[u8; 32]>,
        kes_pk: Hash,
        counter: u64,
        start_period: u32,
    ) -> OpCert {
        let mut oc = OpCert {
            scheme_id,
            classical_vk,
            kes_pk,
            counter,
            start_period,
            cold_sig: vec![],
        };
        let sig = self
            .sk
            .try_sign(&oc.signed_bytes(), OPCERT_CTX, true)
            .expect("SLH-DSA signing failed");
        oc.cold_sig = sig.to_vec();
        oc
    }
}

pub fn pool_id(cold_vk: &[u8]) -> Hash {
    h("tesseract/pool-id", &[cold_vk])
}

/// True iff `vk` decompresses as an Ed25519 verifying key and is not a
/// weak (small-order) point (issue #427). Those are the strict header
/// verifier's necessary key conditions: `VerifyingKey::from_bytes` refuses
/// an undecodable point, and `verify_strict` refuses a weak key for every
/// signature. Registration and the C ABI issuer share this one predicate,
/// so neither lands or signs a certificate rejected for either condition.
/// It does not prove the operator holds the corresponding secret.
pub fn classical_vk_decodes_nonweak(vk: &[u8; 32]) -> bool {
    VerifyingKey::from_bytes(vk).is_ok_and(|vk| !vk.is_weak())
}

/// Operational certificate: the cold key delegates block signing to a KES key
/// (and, before the PQ-only era, a classical Ed25519 key). It is bound to one
/// header scheme id, so a delegation made for one era can't be replayed in
/// another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpCert {
    pub scheme_id: u8,
    pub classical_vk: Option<[u8; 32]>,
    pub kes_pk: Hash,
    pub counter: u64,
    pub start_period: u32,
    pub cold_sig: Vec<u8>,
}

impl OpCert {
    fn signed_bytes(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(80);
        b.push(self.scheme_id);
        match &self.classical_vk {
            Some(vk) => {
                b.push(1);
                b.extend_from_slice(vk);
            }
            None => b.push(0),
        }
        b.extend_from_slice(&self.kes_pk);
        b.extend_from_slice(&self.counter.to_le_bytes());
        b.extend_from_slice(&self.start_period.to_le_bytes());
        b
    }

    pub fn verify(&self, cold_vk: &[u8]) -> bool {
        let (Ok(vk), Ok(sig)) = (
            <[u8; COLD_VK_LEN]>::try_from(cold_vk),
            <[u8; COLD_SIG_LEN]>::try_from(self.cold_sig.as_slice()),
        ) else {
            return false;
        };
        let Ok(vk) = slh::PublicKey::try_from_bytes(vk) else {
            return false;
        };
        vk.verify(&self.signed_bytes(), &sig, OPCERT_CTX)
    }

    /// Append the wire form. `None`, appending nothing, when the cold
    /// signature is not exactly [`COLD_SIG_LEN`] (issue #443: it was
    /// appended at any length with no prefix, so a hand-built
    /// certificate one byte either way encoded to bytes
    /// `wire::decode_opcert` refuses as truncated or trailing).
    /// Scheme shape and signature validity stay the ledger's and
    /// verifier's checks.
    pub fn encode(&self, out: &mut Vec<u8>) -> Option<()> {
        (self.cold_sig.len() == COLD_SIG_LEN).then(|| self.encode_unchecked(out))
    }

    /// The total form, kept only for `Registration::encode`, whose
    /// bytes are a body-hash input through `encode_body`. Refusing
    /// there is a hash-semantics decision of its own (issue #443
    /// names it open, with the standalone-registration path that
    /// reuses it); this keeps those bytes identical. The genesis
    /// envelope is not a hash input and refuses first (issue #447).
    pub(crate) fn encode_unchecked(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.signed_bytes());
        out.extend_from_slice(&self.cold_sig);
    }
}

/// Everything in a header except its signatures, which all sign `encode()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeaderBody {
    /// Scheme id from `scheme::REGISTRY`. Must equal what the era schedule
    /// says for this slot.
    pub scheme_id: u8,
    pub block_no: u64,
    pub slot: u64,
    pub prev: Hash,
    pub body_hash: Hash,
    pub pool_id: Hash,
    pub leader_proof: IvrfProof,
    /// Which of the pool's on-chain operational certificates signed this
    /// header. Only the latest registered one is accepted.
    pub opcert_counter: u64,
}

impl HeaderBody {
    /// The bytes every header signature covers: a fixed domain string, then
    /// the wire encoding, which starts with the scheme id. So no signature can
    /// be lifted onto a header with another tag, or onto another kind of object.
    pub fn signed_bytes(&self) -> Vec<u8> {
        let mut b = HEADER_DOMAIN.to_vec();
        b.extend_from_slice(&self.encode());
        b
    }

    /// Wire encoding (scheme id first).
    pub fn encode(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(1024);
        b.push(self.scheme_id);
        b.extend_from_slice(&self.block_no.to_le_bytes());
        b.extend_from_slice(&self.slot.to_le_bytes());
        b.extend_from_slice(&self.prev);
        b.extend_from_slice(&self.body_hash);
        b.extend_from_slice(&self.pool_id);
        b.extend_from_slice(&self.leader_proof.value);
        b.push(self.leader_proof.path.len() as u8);
        for p in &self.leader_proof.path {
            b.extend_from_slice(p);
        }
        b.extend_from_slice(&self.opcert_counter.to_le_bytes());
        b
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub body: HeaderBody,
    /// Post-quantum signature (hybrid and PQ-only eras).
    pub kes_sig: Option<KesSig>,
    /// Ed25519 signature (classical and hybrid eras).
    pub classical_sig: Option<[u8; 64]>,
}

impl Header {
    pub fn encode(&self) -> Vec<u8> {
        let mut b = self.body.encode();
        match &self.kes_sig {
            Some(s) => s.encode(&mut b),
            None => b.push(0xff),
        }
        match &self.classical_sig {
            Some(s) => {
                b.push(1);
                b.extend_from_slice(s);
            }
            None => b.push(0),
        }
        b
    }

    pub fn hash(&self) -> Hash {
        h("tesseract/header", &[&self.encode()])
    }

    pub fn size(&self) -> usize {
        self.encode().len()
    }
}

pub fn body_hash(body: &[u8]) -> Hash {
    h("tesseract/body", &[body])
}

/// A registration carried in a block body: an iVRF commitment, an
/// operational certificate or a KES period anchor, published as a transaction rather than applied
/// to the ledger directly. Because it lands in a block, it exists only on
/// that block's branch: a rollback that abandons the block abandons the
/// registration with it, and a competing branch never sees it. Rules 7.0
/// and 7.1 are timed from the slot of the block it lands in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Registration {
    Commitment {
        pool: Hash,
        epoch: u64,
        commitment: Hash,
    },
    OpCert {
        pool: Hash,
        opcert: OpCert,
    },
    /// The per-period half of a pool's hash-KES signatures (SPEC §7b), so
    /// headers under an anchored scheme carry only the per-slot half.
    Anchor {
        pool: Hash,
        anchor: PeriodAnchor,
    },
}

impl Registration {
    /// Whether the params-independent fixed widths the wire form
    /// writes can carry this registration (issue #447): a
    /// commitment is fixed-size, an opcert's cold signature must
    /// be exactly [`COLD_SIG_LEN`], and an anchor's node counts
    /// must fit their one-byte fields. Canonical depths, periods,
    /// scheme ids, signature validity and pool matching stay the
    /// decoder's and ledger's checks.
    pub(crate) fn fits_fixed_widths(&self) -> bool {
        match self {
            Registration::Commitment { .. } => true,
            Registration::OpCert { opcert, .. } => opcert.cold_sig.len() == COLD_SIG_LEN,
            Registration::Anchor { anchor, .. } => anchor.fits_fixed_widths(),
        }
    }

    pub fn encode(&self, out: &mut Vec<u8>) {
        match self {
            Registration::Commitment {
                pool,
                epoch,
                commitment,
            } => {
                out.push(0);
                out.extend_from_slice(pool);
                out.extend_from_slice(&epoch.to_le_bytes());
                out.extend_from_slice(commitment);
            }
            Registration::OpCert { pool, opcert } => {
                out.push(1);
                out.extend_from_slice(pool);
                // Body-hash input: total path, issue #443 open neighbour.
                opcert.encode_unchecked(out);
            }
            Registration::Anchor { pool, anchor } => {
                out.push(2);
                out.extend_from_slice(pool);
                // Body-hash input: total path, issue #435 open neighbour.
                anchor.encode_unchecked(out);
            }
        }
    }
}

/// The body bytes a header's `body_hash` is taken over: the payload,
/// length-prefixed so no split between payload and registrations is
/// ambiguous, then each registration in order.
pub fn encode_body(registrations: &[Registration], payload: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    b.extend_from_slice(payload);
    for r in registrations {
        r.encode(&mut b);
    }
    b
}

/// A full block: a header plus its body — the registrations it carries and
/// an opaque payload. The header's `body_hash` commits to `body_bytes()`,
/// so neither the registrations nor the payload can be swapped without
/// invalidating the header signatures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub header: Header,
    pub registrations: Vec<Registration>,
    /// Opaque body payload, standing in for the transaction data a real
    /// chain's blocks carry. The prototype does not interpret it; it
    /// exists so one body can differ from another body carrying the same
    /// registrations — which is what makes equivocation possible in
    /// slots with no registration in flight (see the network simulator's
    /// `mode=equivocate`).
    pub payload: Vec<u8>,
}

impl Block {
    /// The body bytes the header's `body_hash` is taken over.
    pub fn body_bytes(&self) -> Vec<u8> {
        encode_body(&self.registrations, &self.payload)
    }

    pub fn body_hash(&self) -> Hash {
        body_hash(&self.body_bytes())
    }
}
