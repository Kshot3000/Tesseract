//! Block headers, operational certificates and cold keys.

use fips205::slh_dsa_sha2_128s as slh;
use fips205::traits::{KeyGen, SerDes, Signer, Verifier};

use crate::hash::{h, Hash};
use crate::ivrf::IvrfProof;
use crate::kes::KesSignature;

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

impl ColdKey {
    pub fn from_seed(seed: &Hash) -> Self {
        let part = |tag: &str| -> [u8; 16] { h(tag, &[seed])[..16].try_into().unwrap() };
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

    pub fn issue_opcert(&self, kes_pk: Hash, counter: u64, start_period: u32) -> OpCert {
        let mut oc = OpCert {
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

/// Operational certificate: the cold key delegates block signing to a KES key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpCert {
    pub kes_pk: Hash,
    pub counter: u64,
    pub start_period: u32,
    pub cold_sig: Vec<u8>,
}

impl OpCert {
    fn signed_bytes(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(44);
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

    pub fn encode(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.signed_bytes());
        out.extend_from_slice(&self.cold_sig);
    }
}

/// Everything in a header except the KES signature, which signs these bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeaderBody {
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
    pub fn encode(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(4096);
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
    pub kes_sig: KesSignature,
}

impl Header {
    pub fn encode(&self) -> Vec<u8> {
        let mut b = self.body.encode();
        self.kes_sig.encode(&mut b);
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
