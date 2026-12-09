//! Chain profiles: binding post-quantum votes to one chain and one protocol.
//!
//! Cardano and Midnight share voters. Midnight's block producers include
//! registered Cardano stake pool operators, and the same operators would
//! vote in Cardano's Peras rounds. Two things then go wrong unless every vote
//! is bound to its chain and protocol:
//!
//! * **Replay.** A vote signed for one chain or protocol must not verify on
//!   another. Every vote here signs a digest that commits to the chain's
//!   genesis hash and a protocol tag, so a Peras vote is never a GRANDPA
//!   precommit, and a Midnight testnet precommit is never a mainnet one.
//! * **One-time key reuse.** A hash-KES vote key is a tree of one-time
//!   (WOTS+) keys, one per round. If an operator used the same key for a
//!   Peras vote in round r and a GRANDPA precommit in round r, one one-time
//!   key would sign two different messages, and that leaks enough of it to
//!   forge. Domain separation of the message does not prevent this; separate
//!   keys do. [`vote_key_seed`] derives an independent vote key per
//!   (chain, protocol, key epoch) from the operator's master secret, so the
//!   one-vote-per-round guard of each key covers one protocol on one chain.
//!   GRANDPA's prevote and precommit get separate keys for the same reason:
//!   both are cast in every round.
//!
//! PROTOTYPE: the binding and the derivation are this repository's own
//! conventions, not a Cardano or Midnight specification.

use crate::hash::{h, Hash};

/// A chain's identity: its genesis block hash.
pub type ChainId = Hash;

/// The vote-carrying protocols of the two chains.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Protocol {
    /// Cardano's Ouroboros Peras round votes (fast settlement).
    CardanoPeras,
    /// Midnight's GRANDPA prevotes.
    MidnightPrevote,
    /// Midnight's GRANDPA precommits (the votes a justification carries).
    MidnightPrecommit,
    /// Midnight's AURA block seals (`aura.rs`): not a vote, but the same
    /// rule applies, since an AURA author signs with one-time keys too.
    MidnightAura,
}

impl Protocol {
    pub fn tag(self) -> &'static str {
        match self {
            Protocol::CardanoPeras => "tesseract/profile/cardano-peras/v1",
            Protocol::MidnightPrevote => "tesseract/profile/midnight-grandpa-prevote/v1",
            Protocol::MidnightPrecommit => "tesseract/profile/midnight-grandpa-precommit/v1",
            Protocol::MidnightAura => "tesseract/profile/midnight-aura-seal/v1",
        }
    }
}

/// The 32-byte point a vote signs: the protocol tag, the chain, then the
/// protocol's own fields. `vote::cast` adds the round and scheme id.
pub fn bind(chain: &ChainId, proto: Protocol, fields: &[&[u8]]) -> Hash {
    let mut parts: Vec<&[u8]> = Vec::with_capacity(fields.len() + 1);
    parts.push(chain);
    parts.extend_from_slice(fields);
    h(proto.tag(), &parts)
}

/// Seed of an operator's vote key for one protocol on one chain in one key
/// epoch (a Peras key-rotation epoch, or a GRANDPA authority set id).
/// Feed it to `HashKesSecret::generate`. Distinct inputs give independent
/// keys, so no one-time key ever serves two protocols or two chains.
pub fn vote_key_seed(master: &Hash, chain: &ChainId, proto: Protocol, key_epoch: u64) -> Hash {
    h(
        "tesseract/profile/vote-key/v1",
        &[
            master,
            chain,
            proto.tag().as_bytes(),
            &key_epoch.to_le_bytes(),
        ],
    )
}

/// Test and example chain ids. Real deployments use the genesis hashes.
pub fn demo_chain(name: &str) -> ChainId {
    h("tesseract/profile/demo-chain", &[name.as_bytes()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_points_are_separated_by_chain_and_protocol() {
        let m = [7u8; 32];
        let (cardano, midnight) = (demo_chain("cardano"), demo_chain("midnight"));
        let protos = [
            Protocol::CardanoPeras,
            Protocol::MidnightPrevote,
            Protocol::MidnightPrecommit,
            Protocol::MidnightAura,
        ];
        let mut seeds = std::collections::HashSet::new();
        let mut points = std::collections::HashSet::new();
        for c in [cardano, midnight] {
            for p in protos {
                for e in 0..2 {
                    assert!(seeds.insert(vote_key_seed(&m, &c, p, e)));
                }
                assert!(points.insert(bind(&c, p, &[&[1u8; 32]])));
            }
        }
    }
}
