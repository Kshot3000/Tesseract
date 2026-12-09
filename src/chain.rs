//! Chain selection: keep competing branches and follow the best one.
//!
//! Every accepted block stores the ledger state *after* it, so a header on any
//! branch is validated against its own parent's state. The selection rule is
//! Praos's: prefer the longer chain, but never roll back more than `k` blocks
//! from the current tip. A *slot tie* — two valid blocks for the same slot
//! on the same parent — is broken by leader output (Praos's tie-break):
//! the numerically smaller output wins, and an exact tie — the same output
//! on both blocks, as with one pool's equivocated blocks at one slot —
//! keeps the current chain. Equal-length forks whose tips are for
//! different slots are NOT switched: an earlier version of this rule
//! switched on any equal-length fork and the network simulator showed it
//! tripling honest rollbacks (59 → 180 in the default run) as nodes
//! flip-flopped between forks that a single longer block would have
//! settled anyway (SPEC §8a).
//!
//! A node syncing from scratch cannot trust length alone — an adversary
//! can present a long chain that is sparse where it matters — so the
//! store also implements Ouroboros Genesis's *density rule* as an
//! explicit bootstrap selection (`adopt_genesis`): two chains are
//! compared by how many blocks each has in the `s` slots after their
//! fork point (`s` = the stability window, 3k/f), the denser chain wins,
//! and length breaks a density tie. The online rule above is unchanged;
//! the density rule is a separate decision a syncing node makes when it
//! adopts a chain wholesale (SPEC §8a).

use std::collections::HashMap;

use crate::block::{Block, Header};
use crate::hash::{h, Hash};
use crate::ledger::{Error, Ledger};

const GENESIS: Hash = [0; 32];

struct Entry {
    header: Header,
    state: Ledger,
    parent: Hash,
    block_no: u64,
    /// Leader output of this block under its parent's state, recorded at
    /// insertion so equal-length ties can be broken without re-verifying.
    leader: Option<Hash>,
}

pub struct ChainStore {
    genesis: Ledger,
    blocks: HashMap<Hash, Entry>,
    tip: Hash,
    /// Maximum rollback (Praos security parameter; Cardano mainnet: 2160).
    pub k: u64,
    /// Deepest rollback this store has performed.
    pub max_rollback: u64,
    pub rollbacks: u64,
    /// Latest block a finality gadget finalized (genesis until one does).
    /// The tip always descends from it.
    finalized: Hash,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Added {
    /// Valid, and now the tip. `rolled_back` blocks were abandoned.
    NewTip { rolled_back: u64 },
    /// Valid, kept on a side branch.
    SideBranch,
    /// Valid and longer, but switching would roll back more than `k`.
    TooDeep,
    /// Already stored.
    Duplicate,
    /// Valid and longer, but not a descendant of the finalized block:
    /// kept on a side branch and never followed.
    ConflictsWithFinal,
}

/// Why [`ChainStore::finalize`] refused a block.
#[derive(Debug, PartialEq, Eq)]
pub enum FinalizeError {
    /// The block is not in the store.
    Unknown,
    /// The block does not descend from the already finalized block: a
    /// finality safety violation as seen by this node.
    Conflict,
}

impl ChainStore {
    pub fn new(genesis: Ledger, k: u64) -> Self {
        ChainStore {
            genesis,
            blocks: HashMap::new(),
            tip: GENESIS,
            k,
            max_rollback: 0,
            rollbacks: 0,
            finalized: GENESIS,
        }
    }

    /// Number of stored blocks, on every branch.
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    /// The latest finalized block (the all-zero genesis marker if none).
    pub fn finalized(&self) -> Hash {
        self.finalized
    }

    /// Chain length up to and including the finalized block.
    pub fn finalized_height(&self) -> u64 {
        self.height_of(&self.finalized).unwrap_or(0)
    }

    /// True if `a` is `b` or one of its ancestors. Both must be stored
    /// (genesis counts as stored and is everyone's ancestor).
    pub fn is_ancestor(&self, a: &Hash, b: &Hash) -> bool {
        if a == &GENESIS {
            return true;
        }
        let Some(a_no) = self.blocks.get(a).map(|e| e.block_no) else {
            return false;
        };
        let mut h = *b;
        while h != GENESIS {
            if &h == a {
                return true;
            }
            let Some(e) = self.blocks.get(&h) else {
                return false;
            };
            if e.block_no <= a_no {
                return false;
            }
            h = e.parent;
        }
        false
    }

    /// Mark `h` final. It must descend from the current finalized block. If
    /// the tip does not descend from `h`, the store switches to the longest
    /// stored chain through `h` (ties: smallest hash), whatever the rollback
    /// limit `k`: finality overrides longest-chain selection. Returns the
    /// number of blocks rolled back.
    pub fn finalize(&mut self, h: &Hash) -> Result<u64, FinalizeError> {
        if !self.contains(h) {
            return Err(FinalizeError::Unknown);
        }
        if !self.is_ancestor(&self.finalized, h) {
            return Err(FinalizeError::Conflict);
        }
        self.finalized = *h;
        if self.is_ancestor(h, &self.tip) {
            return Ok(0);
        }
        let best = self
            .blocks
            .iter()
            .filter(|(b, _)| self.is_ancestor(h, b))
            .max_by(|(ha, ea), (hb, eb)| ea.block_no.cmp(&eb.block_no).then(hb.cmp(ha)))
            .map(|(b, _)| *b)
            .unwrap_or(*h);
        let rolled_back = self.rollback_depth(&best);
        if rolled_back > 0 {
            self.rollbacks += 1;
            self.max_rollback = self.max_rollback.max(rolled_back);
        }
        self.tip = best;
        Ok(rolled_back)
    }

    /// Ledger state at the current tip.
    pub fn tip_state(&self) -> &Ledger {
        self.state(&self.tip)
    }

    pub fn tip_hash(&self) -> Hash {
        self.tip
    }

    pub fn height(&self) -> u64 {
        self.blocks.get(&self.tip).map_or(0, |e| e.block_no + 1)
    }

    /// Ledger state after block `h` (genesis for the all-zero hash).
    pub fn state_at(&self, h: &Hash) -> Option<&Ledger> {
        self.contains(h).then(|| self.state(h))
    }

    /// Chain length up to and including block `h`.
    pub fn height_of(&self, h: &Hash) -> Option<u64> {
        if h == &GENESIS {
            return Some(0);
        }
        self.blocks.get(h).map(|e| e.block_no + 1)
    }

    fn state(&self, h: &Hash) -> &Ledger {
        if h == &GENESIS {
            &self.genesis
        } else {
            &self.blocks[h].state
        }
    }

    pub fn header(&self, h: &Hash) -> Option<&Header> {
        self.blocks.get(h).map(|e| &e.header)
    }

    /// Leader output recorded for a stored block (see the tie-break rule).
    pub fn leader_output_of(&self, h: &Hash) -> Option<Hash> {
        self.blocks.get(h).and_then(|e| e.leader)
    }

    pub fn contains(&self, h: &Hash) -> bool {
        h == &GENESIS || self.blocks.contains_key(h)
    }

    /// Validate `header` against its parent and store it. The parent must be
    /// stored already.
    pub fn add(&mut self, header: &Header) -> Result<Added, Error> {
        self.add_validated(header, |state| state.apply(header))
    }

    /// Validate a full block (header plus the registrations its body
    /// carries) against its parent and store it. The registrations land
    /// only in the stored state after this block, so they exist only on
    /// this block's branch.
    pub fn add_block(&mut self, block: &Block) -> Result<Added, Error> {
        self.add_validated(&block.header, |state| state.apply_block(block))
    }

    fn add_validated(
        &mut self,
        header: &Header,
        apply: impl FnOnce(&mut Ledger) -> Result<(), Error>,
    ) -> Result<Added, Error> {
        let hash = header.hash();
        if self.blocks.contains_key(&hash) {
            return Ok(Added::Duplicate);
        }
        let parent = header.body.prev;
        if !self.contains(&parent) {
            return Err(Error::WrongPrev);
        }
        // The leader output under the parent's state, for tie-breaking.
        // Computed on a throwaway clone: resolving it may finalise epoch
        // nonces, and the stored parent state must not move.
        let leader = self.state(&parent).clone().leader_output(&header.body);
        let mut state = self.state(&parent).clone();
        apply(&mut state)?;
        let block_no = header.body.block_no;
        if let Some((cp_no, cp)) = state.params.checkpoint {
            if block_no == cp_no && checkpoint_value(&hash, &state.params.era_schedule) != cp {
                return Err(Error::CheckpointMismatch);
            }
        }
        self.blocks.insert(
            hash,
            Entry {
                header: header.clone(),
                state,
                parent,
                block_no,
                leader,
            },
        );

        let height = self.height();
        if block_no + 1 < height {
            return Ok(Added::SideBranch);
        }
        if block_no + 1 == height {
            // Slot tie only: same slot and same parent as the current tip,
            // and the candidate's leader output strictly smaller. Anything
            // else at equal length stays a side branch (see module docs).
            let wins = match self.blocks.get(&self.tip) {
                Some(tip) => {
                    tip.header.body.slot == header.body.slot
                        && tip.parent == parent
                        && matches!((leader, tip.leader), (Some(c), Some(t)) if c < t)
                }
                None => false,
            };
            if !wins {
                return Ok(Added::SideBranch);
            }
        }
        if !self.is_ancestor(&self.finalized, &hash) {
            return Ok(Added::ConflictsWithFinal);
        }
        let rolled_back = self.rollback_depth(&hash);
        if rolled_back > self.k {
            return Ok(Added::TooDeep);
        }
        if rolled_back > 0 {
            self.rollbacks += 1;
            self.max_rollback = self.max_rollback.max(rolled_back);
        }
        self.tip = hash;
        Ok(Added::NewTip { rolled_back })
    }

    /// Slot of a stored block (0 for genesis, which precedes slot 0's
    /// blocks conceptually but anchors the window arithmetic).
    fn slot_of(&self, h: &Hash) -> u64 {
        if h == &GENESIS {
            0
        } else {
            self.blocks[h].header.body.slot
        }
    }

    /// Deepest block shared by the chains ending at `a` and `b`
    /// (genesis when they share nothing else).
    fn fork_point(&self, a: &Hash, b: &Hash) -> Hash {
        let ours = self.ancestry(a);
        let theirs = self.ancestry(b);
        let common = ours.iter().zip(&theirs).take_while(|(x, y)| x == y).count();
        if common == 0 {
            GENESIS
        } else {
            ours[common - 1]
        }
    }

    /// Number of blocks on the chain ending at `tip` that descend from
    /// `fork` and land within `window` slots after the fork block's slot
    /// — the chain's density in the Genesis comparison window.
    pub fn density_after(&self, tip: &Hash, fork: &Hash, window: u64) -> u64 {
        let limit = self.slot_of(fork) + window;
        let chain = self.ancestry(tip);
        let start = chain.iter().position(|h| h == fork).map_or(0, |i| i + 1);
        chain[start..]
            .iter()
            .filter(|h| self.slot_of(h) <= limit)
            .count() as u64
    }

    /// Would the Genesis density rule prefer the chain ending at
    /// `candidate` over the current tip's chain? Compared from their
    /// fork point over `s` slots (the stability window, 3k/f): denser
    /// wins, a density tie goes to the longer chain, and a full tie
    /// keeps the current chain.
    pub fn genesis_prefers(&self, candidate: &Hash, s: u64) -> bool {
        if candidate == &self.tip || !self.contains(candidate) {
            return false;
        }
        let fork = self.fork_point(&self.tip, candidate);
        let ours = self.density_after(&self.tip, &fork, s);
        let theirs = self.density_after(candidate, &fork, s);
        if theirs != ours {
            return theirs > ours;
        }
        self.height_of(candidate).unwrap_or(0) > self.height()
    }

    /// Adopt the chain ending at `candidate` if the Genesis density
    /// rule (window `s`) prefers it and switching rolls back at most
    /// `k` blocks, as with any other switch. Returns whether the tip
    /// moved. This is the bootstrap decision of a node syncing from
    /// scratch; online nodes keep following the longest-chain rule in
    /// `add` (SPEC §8a).
    pub fn adopt_genesis(&mut self, candidate: &Hash, s: u64) -> bool {
        if !self.genesis_prefers(candidate, s) {
            return false;
        }
        let rolled_back = self.rollback_depth(candidate);
        if rolled_back > self.k {
            return false;
        }
        if rolled_back > 0 {
            self.rollbacks += 1;
            self.max_rollback = self.max_rollback.max(rolled_back);
        }
        self.tip = *candidate;
        true
    }

    /// Hashes from genesis to the tip.
    pub fn chain(&self) -> Vec<Hash> {
        self.ancestry(&self.tip)
    }

    fn ancestry(&self, from: &Hash) -> Vec<Hash> {
        let mut out = Vec::new();
        let mut h = *from;
        while h != GENESIS {
            out.push(h);
            h = self.blocks[&h].parent;
        }
        out.reverse();
        out
    }

    /// How many blocks of the current chain switching to `candidate` abandons.
    fn rollback_depth(&self, candidate: &Hash) -> u64 {
        let ours = self.chain();
        let theirs = self.ancestry(candidate);
        let common = ours.iter().zip(&theirs).take_while(|(a, b)| a == b).count();
        (ours.len() - common) as u64
    }
}

/// Value of the cutover checkpoint for a block: binds the block hash to the
/// era schedule, so nodes that disagree about either can't agree on it.
pub fn checkpoint_value(block_hash: &Hash, schedule: &crate::scheme::EraSchedule) -> Hash {
    h("tesseract/checkpoint", &[block_hash, &schedule.hash()])
}
