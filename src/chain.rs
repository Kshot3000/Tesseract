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
//!
//! On top of length, a chain carries *weight* in the sense of
//! Ouroboros Peras: a block that a quorum of voters certified (see
//! `record_boost`) counts for `1 + boost` instead of 1, and selection
//! follows the *heaviest* chain. With no boosts recorded, weight is
//! exactly length and every rule above behaves as it always has — the
//! simulator's pre-Peras numbers are reproduced bit for bit. A boost is
//! a local observation (this node saw a certificate), recorded after
//! the block itself arrived, so it never changes a stored block's
//! validity; it only changes which stored chain the node follows, and
//! the usual limits still apply: never switch away from the finalized
//! block, never roll back more than `k`. Boosts are sticky — a
//! certificate, once seen, is not un-seen — which is what keeps
//! weight-based switching from flip-flopping the way the unrestricted
//! leader-output rule did: a rival must earn its own certificates or
//! outgrow the boost, not merely arrive second (SPEC §8a).
//!
//! Storage is bounded by *settlement*, not by chain length:
//! `prune_settled` drops the ledger state — the expensive part of an
//! entry — of every ancestor of the tip that is more than `k` blocks
//! behind it, keeping the header/parent skeleton so chain structure
//! still resolves. Side-branch states are kept (a side branch can
//! become the tip through finality or Genesis adoption, and no switch
//! lands on a stateless tip — `adopt_genesis`/`adopt_heaviest` refuse a
//! stateless candidate and `finalize` checks its switch destination). A block whose parent state was
//! pruned can no longer be validated and is rejected with
//! `Error::PrunedParent`, which is safe because any chain through it
//! would roll back more than `k` anyway. Pruning is explicit — the
//! node operator decides when to pay for it — and the simulator calls
//! it only under its opt-in `prune=<slots>` control (SPEC §8a).

use std::collections::HashMap;

use crate::block::{Block, Header, Registration};
use crate::hash::{h, Hash};
use crate::ledger::{Error, Ledger};

const GENESIS: Hash = [0; 32];

struct Entry {
    header: Header,
    /// Digest of the exact body this entry was stored from
    /// ([`exact_body`]), `None` when only the header was ever added.
    /// A digest, not the body: pruning keeps a header/parent skeleton,
    /// and exact-duplicate identity must not retain every payload.
    body: Option<Hash>,
    /// Ledger state after this block; `None` once pruned as settled.
    state: Option<Ledger>,
    parent: Hash,
    block_no: u64,
    /// Leader output of this block under its parent's state, recorded at
    /// insertion so equal-length ties can be broken without re-verifying.
    leader: Option<Hash>,
}

/// Digest of every body field, losslessly framed, for exact-duplicate
/// identity only — never wire bytes (issue #385, mirroring #308's
/// `exact_header`). The body bytes the header commits to are not
/// injective over in-memory public-field blocks: registrations are
/// concatenated unframed, so a commitment's encoding folded into a
/// certificate's cold signature gives identical bytes for a different
/// registration list, and anchor path counts are one byte. Here every
/// count and variable-length field is `u64`-framed, so distinct bodies
/// frame distinctly.
fn exact_body(block: &Block) -> Hash {
    fn framed(out: &mut Vec<u8>, bytes: &[u8]) {
        out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        out.extend_from_slice(bytes);
    }
    fn nodes<T: AsRef<[u8]>>(out: &mut Vec<u8>, items: &[T]) {
        out.extend_from_slice(&(items.len() as u64).to_le_bytes());
        for item in items {
            framed(out, item.as_ref());
        }
    }
    let mut out = Vec::new();
    framed(&mut out, &block.payload);
    out.extend_from_slice(&(block.registrations.len() as u64).to_le_bytes());
    for r in &block.registrations {
        match r {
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
                out.push(opcert.scheme_id);
                match &opcert.classical_vk {
                    None => out.push(0),
                    Some(vk) => {
                        out.push(1);
                        out.extend_from_slice(vk);
                    }
                }
                out.extend_from_slice(&opcert.kes_pk);
                out.extend_from_slice(&opcert.counter.to_le_bytes());
                out.extend_from_slice(&opcert.start_period.to_le_bytes());
                framed(&mut out, &opcert.cold_sig);
            }
            Registration::Anchor { pool, anchor } => {
                out.push(2);
                out.extend_from_slice(pool);
                out.extend_from_slice(&anchor.period.to_le_bytes());
                out.extend_from_slice(&anchor.pub_seed);
                out.extend_from_slice(&anchor.bottom_root);
                nodes(&mut out, &anchor.top_wots);
                nodes(&mut out, &anchor.top_path);
            }
        }
    }
    h("tesseract/chain-exact-body", &[&out])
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
    /// Ledger states dropped by `prune_settled` so far.
    pub pruned_states: u64,
    /// Peras boosts this node has recorded, by block hash: a certified
    /// block counts `1 + boost` toward its chain's weight. Local view
    /// only — two nodes that saw different certificates disagree about
    /// weights until the certificates diffuse.
    boosts: HashMap<Hash, u64>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Added {
    /// Valid, and now the tip. `rolled_back` blocks were abandoned.
    NewTip { rolled_back: u64 },
    /// Valid, kept on a side branch.
    SideBranch,
    /// Valid and longer, but switching would roll back more than `k`.
    TooDeep,
    /// Already stored: the exact submission, or a different one
    /// sharing the stored hash that validated on its own merits
    /// (issue #385; the stored entry is never rewritten).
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
    /// Switching to the longest stored chain through the block would
    /// make a block whose ledger state was pruned as settled the tip.
    ///
    /// Defensive: unreachable under the store's current invariants
    /// (issue #204). Blocks are never removed, and a state is dropped
    /// only for an ancestor more than `k` behind the then-tip, which
    /// stays stored as a strictly deeper descendant of the pruned
    /// block — so the longest stored chain through any target ends at
    /// a block whose state is live. That argument is pinned and
    /// stress-checked (not proved) by the direct pin and the
    /// randomized sweep in `tests/chain_pruned_target.rs`;
    /// kept as a fail-closed guard in case the invariants ever change.
    PrunedTarget,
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
            pruned_states: 0,
            boosts: HashMap::new(),
        }
    }

    /// Record a Peras certificate for a stored block: from now on it
    /// counts `1 + boost` toward the weight of every chain through it
    /// in this node's view. A block keeps the largest boost recorded
    /// for it (the protocol fixes one boost value, so re-recording the
    /// same certificate is a no-op). Returns whether the node's view
    /// changed. Unknown blocks are ignored — a certificate for a block
    /// the node does not hold certifies nothing here.
    pub fn record_boost(&mut self, block: &Hash, boost: u64) -> bool {
        if !self.blocks.contains_key(block) {
            return false;
        }
        let e = self.boosts.entry(*block).or_default();
        if boost <= *e {
            return false;
        }
        *e = boost;
        true
    }

    /// The boost recorded for a block (0 if none, or the block is
    /// unknown or genesis).
    pub fn boost_of(&self, block: &Hash) -> u64 {
        self.boosts.get(block).copied().unwrap_or(0)
    }

    /// Weight of the chain ending at `h`: its length plus the boosts
    /// of all its blocks, in this node's view. `None` for an unknown
    /// hash. With no boosts recorded anywhere this equals
    /// `height_of`.
    ///
    /// Exact in `u128` (issue #294): a boost is an operator parameter
    /// up to `u64::MAX`, and the old `u64` sum panicked in debug and
    /// wrapped a certified chain back below its unboosted length in
    /// release. A stored chain has at most `usize::MAX` blocks worth
    /// at most `1 + u64::MAX` each, which fits `u128` on every target,
    /// so no boost has to be refused or saturated and selection keeps
    /// the true ordering.
    pub fn chain_weight(&self, h: &Hash) -> Option<u128> {
        if h == &GENESIS {
            return Some(0);
        }
        self.blocks.get(h)?;
        let mut w = 0u128;
        let mut cur = *h;
        while cur != GENESIS {
            let e = &self.blocks[&cur];
            w += 1 + u128::from(self.boost_of(&cur));
            cur = e.parent;
        }
        Some(w)
    }

    /// Record a switch's rollback in the public counters. Saturating
    /// (issue #294): the counters are public fields, so a caller-set
    /// `u64::MAX` must not panic in debug or wrap to a small count in
    /// release on the next switch.
    fn note_rollback(&mut self, rolled_back: u64) {
        if rolled_back > 0 {
            self.rollbacks = self.rollbacks.saturating_add(1);
            self.max_rollback = self.max_rollback.max(rolled_back);
        }
    }

    /// Re-run selection under current weights: if the heaviest stored
    /// chain (weight, then length) beats the current tip's chain and
    /// switching respects the finalized block and the `k` rollback
    /// limit, follow it. Called when a boost lands — new blocks are
    /// already weighed by `add` itself — so a certificate can pull the
    /// tip onto the certified chain without waiting for it to grow.
    /// Returns whether the tip moved.
    pub fn adopt_heaviest(&mut self) -> bool {
        let tip_w = self.chain_weight(&self.tip).unwrap_or(0);
        // Eligibility before the maximum (issue #335): picking the
        // global heaviest first and then refusing it for a pruned tip
        // state or a rollback beyond `k` let a too-deep boosted chain
        // mask a shallower chain the node may actually switch to.
        let best = self
            .blocks
            .keys()
            .filter(|b| {
                self.is_ancestor(&self.finalized, b)
                    && self.state(b).is_some()
                    && self.rollback_depth(b) <= self.k
            })
            .max_by(|a, b| {
                let wa = self.chain_weight(a).unwrap_or(0);
                let wb = self.chain_weight(b).unwrap_or(0);
                wa.cmp(&wb)
                    .then(self.height_of(a).cmp(&self.height_of(b)))
                    .then(b.cmp(a))
            })
            .copied();
        let Some(best) = best else { return false };
        if best == self.tip || self.chain_weight(&best).unwrap_or(0) <= tip_w {
            return false;
        }
        let rolled_back = self.rollback_depth(&best);
        self.note_rollback(rolled_back);
        self.tip = best;
        true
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

    /// True if `a` is `b` or one of its ancestors. False if either
    /// hash is unknown (issue #301: genesis used to count as the
    /// ancestor of an unknown hash too); genesis counts as stored
    /// and is every stored block's ancestor.
    pub fn is_ancestor(&self, a: &Hash, b: &Hash) -> bool {
        if !self.contains(b) {
            return false;
        }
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
        if self.is_ancestor(h, &self.tip) {
            self.finalized = *h;
            return Ok(0);
        }
        let best = self
            .blocks
            .iter()
            .filter(|(b, _)| self.is_ancestor(h, b))
            .max_by(|(ha, ea), (hb, eb)| ea.block_no.cmp(&eb.block_no).then(hb.cmp(ha)))
            .map(|(b, _)| *b)
            .unwrap_or(*h);
        // Checked before `finalized` moves: a refused switch must
        // leave the store exactly as it was.
        if self.state(&best).is_none() {
            return Err(FinalizeError::PrunedTarget);
        }
        self.finalized = *h;
        let rolled_back = self.rollback_depth(&best);
        self.note_rollback(rolled_back);
        self.tip = best;
        Ok(rolled_back)
    }

    /// Ledger state at the current tip. The tip's state is never
    /// pruned: `prune_settled` only drops states of blocks more than
    /// `k` behind the tip, online switches move the tip by a rollback
    /// of at most `k` to a just-validated block, and `finalize` /
    /// `adopt_genesis` / `adopt_heaviest` never switch to a stateless
    /// tip.
    pub fn tip_state(&self) -> &Ledger {
        self.state(&self.tip).expect("tip state is never pruned")
    }

    pub fn tip_hash(&self) -> Hash {
        self.tip
    }

    pub fn height(&self) -> u64 {
        self.blocks.get(&self.tip).map_or(0, |e| e.block_no + 1)
    }

    /// Ledger state after block `h` (genesis for the all-zero hash).
    /// `None` for an unknown hash *or* a stored block whose state has
    /// been pruned as settled — use `contains` to tell the two apart.
    pub fn state_at(&self, h: &Hash) -> Option<&Ledger> {
        self.state(h)
    }

    /// Chain length up to and including block `h`.
    pub fn height_of(&self, h: &Hash) -> Option<u64> {
        if h == &GENESIS {
            return Some(0);
        }
        self.blocks.get(h).map(|e| e.block_no + 1)
    }

    fn state(&self, h: &Hash) -> Option<&Ledger> {
        if h == &GENESIS {
            Some(&self.genesis)
        } else {
            self.blocks.get(h).and_then(|e| e.state.as_ref())
        }
    }

    /// Drop the ledger states of settled blocks: ancestors of the
    /// current tip that are more than `k` blocks behind it. No online
    /// switch can roll back past such a block, so its state can never
    /// be needed to validate a block on a chain the online rule might
    /// adopt. Side-branch states are all kept — a side branch can
    /// still become the tip through `finalize` or `adopt_genesis` —
    /// and headers and parent links are kept for settled blocks, so
    /// `chain`, `height_of`, `density_after` and rollback accounting
    /// still resolve. The genesis state is kept too (a single state,
    /// not per-block growth). Returns how many states this call
    /// dropped. Pruning is explicit: the node operator decides when to
    /// pay for it, and the simulator calls it only under its opt-in
    /// `prune=<slots>` control (SPEC §8a).
    pub fn prune_settled(&mut self) -> usize {
        let height = self.height();
        let settled: std::collections::HashSet<Hash> = self
            .chain()
            .into_iter()
            // Subtraction, not `hh + k < height` (issue #294): at
            // k = u64::MAX the addition panicked in debug and wrapped
            // in release to prune every state, the tip's included.
            .filter(|h| {
                self.height_of(h)
                    .is_some_and(|hh| height.saturating_sub(hh) > self.k)
            })
            .collect();
        let mut dropped = 0;
        for (hash, e) in self.blocks.iter_mut() {
            if e.state.is_some() && settled.contains(hash) {
                e.state = None;
                dropped += 1;
            }
        }
        self.pruned_states = self.pruned_states.saturating_add(dropped as u64);
        dropped
    }

    /// How many stored blocks still carry their ledger state.
    pub fn stored_states(&self) -> usize {
        self.blocks.values().filter(|e| e.state.is_some()).count()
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
        self.add_validated(header, None, |state| state.apply_in_place(header))
    }

    /// Validate a full block (header plus the registrations its body
    /// carries) against its parent and store it. The registrations land
    /// only in the stored state after this block, so they exist only on
    /// this block's branch.
    pub fn add_block(&mut self, block: &Block) -> Result<Added, Error> {
        // Before the duplicate shortcut in `add_validated` (issue #314):
        // a stored header must not let a swapped body return `Duplicate`
        // when a fresh store would refuse it. `apply_block_in_place`
        // checks again, so the ledger path stands alone.
        if block.header.body.body_hash != block.body_hash() {
            return Err(Error::WrongBodyHash);
        }
        self.add_validated(&block.header, Some(exact_body(block)), |state| {
            state.apply_block_in_place(block)
        })
    }

    fn add_validated(
        &mut self,
        header: &Header,
        body: Option<Hash>,
        apply: impl FnOnce(&mut Ledger) -> Result<(), Error>,
    ) -> Result<Added, Error> {
        let hash = header.hash();
        // Exact identity, not the hash alone (issue #385): the header
        // encoding the hash commits to is not injective over in-memory
        // public-field headers (#308), and identical body bytes can
        // carry a different registration list, so keying the shortcut
        // on the hash let a stored entry turn a submission a fresh
        // store refuses into `Duplicate`. Only the exact header — and,
        // for a block, the exact body it was stored from — shortcuts,
        // which needs no parent state and so survives pruning. A
        // different submission sharing the hash is validated below on
        // its own merits: its own error if it fails (`PrunedParent`
        // when the parent state is gone), and `Duplicate` without
        // rewriting the stored entry if it passes, since descendants
        // may already have been validated against that entry.
        let stored = match self.blocks.get(&hash) {
            Some(entry) => {
                let exact_body = match body {
                    None => true,
                    Some(b) => entry.body == Some(b),
                };
                if entry.header == *header && exact_body {
                    return Ok(Added::Duplicate);
                }
                true
            }
            None => false,
        };
        let parent = header.body.prev;
        if !self.contains(&parent) {
            return Err(Error::WrongPrev);
        }
        // A stored parent whose state was pruned as settled cannot be
        // validated against; any chain through it would roll back more
        // than `k`, so rejecting loses no adoptable chain.
        let Some(parent_state) = self.state(&parent) else {
            return Err(Error::PrunedParent);
        };
        // The leader output under the parent's state, for tie-breaking.
        // Read-only (issue #331), so the stored parent state cannot move
        // and no throwaway clone is needed.
        let leader = parent_state.leader_output(&header.body);
        // A scratch clone, dropped on error: that is what makes the
        // in-place apply paths safe here, and why the store pays one
        // clone per block, not the public paths' clone on top of it.
        let mut state = parent_state.clone();
        apply(&mut state)?;
        if stored {
            return Ok(Added::Duplicate);
        }
        let block_no = header.body.block_no;
        self.blocks.insert(
            hash,
            Entry {
                header: header.clone(),
                body,
                state: Some(state),
                parent,
                block_no,
                leader,
            },
        );

        // Selection is by weight (length plus recorded boosts). With
        // no boosts recorded, weight is exactly length and this reduces
        // to the longest-chain rule with the slot tie-break below.
        let cand_w = self.chain_weight(&hash).expect("just inserted");
        let tip_w = self.chain_weight(&self.tip).expect("the tip is stored");
        if cand_w < tip_w {
            return Ok(Added::SideBranch);
        }
        if cand_w == tip_w {
            // Slot tie only: same slot and same parent as the current
            // tip, at the same height (equal weight alone does not
            // imply equal height once boosts exist), and the
            // candidate's leader output strictly smaller. Anything else
            // at equal weight stays a side branch (see module docs).
            let wins = block_no + 1 == self.height()
                && match self.blocks.get(&self.tip) {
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
        self.note_rollback(rolled_back);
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
    /// — the chain's density in the Genesis comparison window. `None`
    /// for an unknown tip or fork, or a fork that is not an ancestor
    /// of the tip (issue #301: unknown hashes used to panic on the
    /// stored-block map, and a stored non-ancestor fork silently
    /// counted from the chain start — the fallback that was only
    /// correct for genesis, which `ancestry` excludes). `Some(0)` is
    /// a real density (fork at the tip, or an empty window), so
    /// refusal is `None`, like `chain_weight`.
    pub fn density_after(&self, tip: &Hash, fork: &Hash, window: u64) -> Option<u64> {
        if !self.contains(tip) || !self.contains(fork) {
            return None;
        }
        // Saturating is exact here (issue #294): a window that reaches
        // past the last u64 slot covers every descendant, where the
        // old addition panicked or wrapped the limit below the fork.
        let limit = self.slot_of(fork).saturating_add(window);
        let chain = self.ancestry(tip);
        let start = if fork == &GENESIS {
            0
        } else {
            chain.iter().position(|h| h == fork)? + 1
        };
        Some(
            chain[start..]
                .iter()
                .filter(|h| self.slot_of(h) <= limit)
                .count() as u64,
        )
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
        // The fork point is an ancestor of both stored chains, so
        // both are Some; fail closed rather than unwrap.
        let (Some(ours), Some(theirs)) = (
            self.density_after(&self.tip, &fork, s),
            self.density_after(candidate, &fork, s),
        ) else {
            return false;
        };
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
        // Never switch away from the finalized block (issue #197):
        // `add` refuses such a chain with `ConflictsWithFinal` and
        // `adopt_heaviest` filters candidates by the same ancestry
        // test. At bootstrap the finalized block is genesis, which
        // `is_ancestor` counts as every stored block's ancestor, so
        // this check is vacuous exactly where the decision is meant
        // to be used and binds only a store that has already
        // finalized a block.
        if !self.is_ancestor(&self.finalized, candidate) {
            return false;
        }
        // Never adopt a chain whose tip state was pruned as settled.
        if self.state(candidate).is_none() {
            return false;
        }
        let rolled_back = self.rollback_depth(candidate);
        if rolled_back > self.k {
            return false;
        }
        self.note_rollback(rolled_back);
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

/// Re-exported: rule 9 is checked in `ledger`, where every apply path
/// goes through it, not only here.
pub use crate::ledger::checkpoint_value;

/// Test-only store skeleton: headers stored without ledger states or
/// validation, so a boundary test can hold tens of thousands of them
/// without forging a real chain (issue #377). Production stores only
/// ever hold validated headers through `add`/`add_block`.
#[cfg(test)]
pub(crate) fn skeleton_store(headers: Vec<Header>) -> ChainStore {
    let mut store = ChainStore::new(Ledger::new(crate::params::Params::small(), [42; 32]), 10);
    for header in headers {
        store.blocks.insert(
            header.hash(),
            Entry {
                parent: header.body.prev,
                block_no: header.body.block_no,
                header,
                body: None,
                state: None,
                leader: None,
            },
        );
    }
    store
}
