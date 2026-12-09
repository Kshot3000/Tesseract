//! Justifications for descendant-support finality certificates.
//!
//! A descendant-support certificate (`vote::Support`) counts a round vote for
//! a block or any descendant toward the certified block. Checking "descends
//! from" needs the headers in between. A node that holds the blocks can read
//! them from its own store. A verifier that does not, such as a light client
//! or a node catching up, needs them shipped with the certificate. GRANDPA
//! justifications carry these headers (`votes_ancestries`) for the same
//! reason.
//!
//! A [`Justification`] is that header set: the distinct headers on the path
//! from each voted block back to the certified block, the certified block
//! excluded. The verifier hashes every header itself and follows `prev`
//! links, so it trusts no hash the prover supplies. Hash linkage is enough
//! for ancestry: a vote signs a header hash, and that header commits to its
//! parent's hash, so a forged link needs a hash collision. Header signatures
//! are not re-checked; ancestry is all the certificate needs.

use std::collections::{HashMap, HashSet};

use crate::block::Header;
use crate::chain::ChainStore;
use crate::hash::Hash;

/// What an ancestry proof needs from a header: its own hash (computed by
/// the verifier from the header's bytes), its parent's hash, its height and
/// its wire size. Implemented for Tesseract's [`Header`] and for the
/// Substrate-format header of Midnight ([`crate::grandpa::SubstrateHeader`]),
/// so the same justification rules serve both chains.
pub trait AncestryHeader: Clone {
    fn id(&self) -> Hash;
    fn parent(&self) -> Hash;
    fn number(&self) -> u64;
    fn wire_len(&self) -> usize;
}

impl AncestryHeader for Header {
    fn id(&self) -> Hash {
        self.hash()
    }
    fn parent(&self) -> Hash {
        self.body.prev
    }
    fn number(&self) -> u64 {
        self.body.block_no
    }
    fn wire_len(&self) -> usize {
        self.size()
    }
}

/// The headers a verifier needs to check that each voted block descends from
/// the certified block.
#[derive(Clone, Debug, Default)]
pub struct Justification {
    /// Distinct headers, ordered by block number then hash (canonical).
    pub headers: Vec<Header>,
}

impl Justification {
    /// Collect the headers from each voted block back to `target` (exclusive)
    /// from `store`. None if some voted block is not `target` and does not
    /// descend from it in `store`.
    pub fn build<'a>(
        store: &ChainStore,
        target: &Hash,
        voted: impl IntoIterator<Item = &'a Hash>,
    ) -> Option<Justification> {
        let mut seen: HashSet<Hash> = HashSet::new();
        let mut headers = Vec::new();
        for b in voted {
            if !store.is_ancestor(target, b) {
                return None;
            }
            let mut h = *b;
            while h != *target && seen.insert(h) {
                let hd = store.header(&h)?.clone();
                h = hd.body.prev;
                headers.push(hd);
            }
        }
        headers.sort_by_key(|a| (a.body.block_no, a.hash()));
        Some(Justification { headers })
    }

    /// Wire size: a 2-byte header count, then each header with a 2-byte
    /// length prefix.
    pub fn encoded_len(&self) -> usize {
        2 + self.headers.iter().map(|h| 2 + h.size()).sum::<usize>()
    }

    /// An ancestry oracle built from the shipped headers alone, for
    /// `vote::verify_telescope_support`: `descends(a, b)` holds iff `b` is
    /// `a`, or `b`'s chain of `prev` links through the shipped headers
    /// reaches `a`. Every hash is computed here from the header bytes.
    pub fn oracle(&self) -> impl Fn(&Hash, &Hash) -> bool {
        let parent: HashMap<Hash, Hash> = self
            .headers
            .iter()
            .map(|h| (h.hash(), h.body.prev))
            .collect();
        let limit = parent.len();
        move |a: &Hash, b: &Hash| {
            let mut h = *b;
            for _ in 0..=limit {
                if h == *a {
                    return true;
                }
                match parent.get(&h) {
                    Some(p) => h = *p,
                    None => return false,
                }
            }
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::HeaderBody;
    use crate::ivrf::IvrfProof;

    fn header(no: u64, prev: Hash) -> Header {
        Header {
            body: HeaderBody {
                scheme_id: 0x03,
                block_no: no,
                slot: no * 3,
                prev,
                body_hash: [no as u8; 32],
                pool_id: [1; 32],
                leader_proof: IvrfProof {
                    value: [2; 32],
                    path: vec![[3; 32]; 4],
                },
                opcert_counter: 0,
            },
            kes_sig: None,
            classical_sig: None,
        }
    }

    /// target <- h1 <- h2 <- h3, and a rival r1 on target's parent.
    fn chain() -> (Hash, Vec<Header>, Header) {
        let parent = [9u8; 32];
        let t = header(10, parent);
        let target = t.hash();
        let h1 = header(11, target);
        let h2 = header(12, h1.hash());
        let h3 = header(13, h2.hash());
        let rival = header(10, [8u8; 32]);
        (target, vec![h1, h2, h3], rival)
    }

    #[test]
    fn oracle_follows_shipped_links_only() {
        let (target, hs, rival) = chain();
        let tip = hs[2].hash();
        let j = Justification {
            headers: hs.clone(),
        };
        let d = j.oracle();
        assert!(d(&target, &target), "the target itself needs no headers");
        assert!(d(&target, &tip));
        assert!(d(&target, &hs[0].hash()));
        assert!(!d(&target, &rival.hash()), "off-branch block");
        assert!(!d(&tip, &target), "ancestry is one-way");
        // A missing middle header breaks the path.
        let gap = Justification {
            headers: vec![hs[0].clone(), hs[2].clone()],
        };
        assert!(!gap.oracle()(&target, &tip));
        assert_eq!(
            j.encoded_len(),
            2 + hs.iter().map(|h| 2 + h.size()).sum::<usize>()
        );
    }

    #[test]
    fn oracle_hashes_headers_itself() {
        // Tampering with a shipped header changes its hash, so it no longer
        // links the voted block it claims to: the prover cannot splice a
        // rival branch onto the target by editing `prev`.
        let (target, mut hs, _) = chain();
        let tip = hs[2].hash();
        hs[1].body.prev = [7u8; 32];
        let j = Justification { headers: hs };
        assert!(!j.oracle()(&target, &tip));
        // A header whose prev is edited to point at the target hashes to a
        // new value, which the honest tip does not reference.
        let (target, mut hs, _) = chain();
        let tip = hs[2].hash();
        hs[1].body.prev = target;
        let j = Justification { headers: hs };
        assert!(!j.oracle()(&target, &tip));
    }

    #[test]
    fn oracle_terminates_on_a_cycle() {
        // Headers cannot form a real hash cycle, but the walk is bounded by
        // the number of shipped headers whatever the input.
        let a = header(1, [5u8; 32]);
        let j = Justification {
            headers: vec![a.clone()],
        };
        assert!(!j.oracle()(&[6u8; 32], &a.hash()));
    }
}
