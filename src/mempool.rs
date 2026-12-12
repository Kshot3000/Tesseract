//! A minimal mempool for registrations: the re-submission path a
//! registration takes when the block that carried it is rolled back.
//!
//! Registrations (§12) exist only on the branch of the block that carries
//! them, so a rollback abandons a registration together with its block.
//! Without a mempool it is simply lost: the simulator's pools used to
//! re-register every epoch, which masked the loss. A real pool (or its
//! wallet) instead keeps the registration in a mempool until it has
//! landed for good, and re-broadcasts it when the carrying block falls
//! off the chain. This module models exactly that bookkeeping:
//!
//! * `submit` queues a registration. Identity is what the ledger keys on:
//!   a commitment is identified by (pool, epoch) — the first commitment
//!   on a branch wins (§7), so a second submission for the same pool and
//!   epoch is a no-op — and an operational certificate by (pool, scheme,
//!   counter), so a rotation to a higher counter is a distinct
//!   registration that can queue alongside the old one. A KES period
//!   anchor is identified by (pool, period, bottom root), which names the
//!   key it belongs to.
//! * `include_block` is called when a block is forged: the registrations
//!   it carries leave the pending set and are remembered under the
//!   block's hash.
//! * `rolled_back` is called when a block leaves a chain: its
//!   registrations return to the pending set, except any whose identity
//!   already landed on the surviving chain (passed in as `surviving`) —
//!   re-submitting those would be a no-op on the ledger anyway. The
//!   block's record is consumed, so the same block cannot re-submit
//!   twice; a registration that is included again gets a fresh record
//!   under the new block.
//!
//! The mempool does not decide deadlines: a re-submitted commitment that
//! misses rule 7.1's settlement window is still lost, and the pool does
//! not lead in that epoch. Callers filter the pending set by what can
//! still land (the network simulator does).
//!
//! The pending set is bounded: at most [`MAX_PENDING`] registrations
//! queue at once. The eviction policy is deliberately simple — this is
//! an implementation choice, not a security proof, and there is no fee
//! market (fees are out of scope for the prototype):
//!
//! * On overflow, the oldest pending registration that is NOT a
//!   rollback re-broadcast is evicted first. A re-broadcast is a pool's
//!   only recovery path for a registration whose carrying block rolled
//!   back; evicting re-broadcasts ahead of fresh submissions would
//!   silently reintroduce the lost-commitment failure the mempool
//!   exists to fix.
//! * A fresh submission that arrives when every pending entry is a
//!   re-broadcast is refused (`submit` returns false) rather than
//!   displacing one.
//! * A re-broadcast that arrives when every pending entry is a
//!   re-broadcast evicts the oldest re-broadcast (FIFO among equals):
//!   refusing it would lose that registration with no record anywhere.
//!
//! Evictions are counted ([`Mempool::evicted`]) so callers and tests can
//! observe the bound biting instead of guessing. Two further counters
//! separate the two pressure outcomes:
//!
//! * [`Mempool::evicted_rebroadcast`] — evictions where the victim was a
//!   protected rollback re-broadcast: the FIFO-among-equals fallback
//!   path. A re-broadcast evicted here is a registration whose only
//!   recovery route the bound discarded.
//! * [`Mempool::refused_fresh`] — fresh submissions refused because no
//!   entry could be evicted for them: the pending set was full of
//!   protected re-broadcasts, or the capacity is zero. A refused
//!   registration never entered the queue at all.
//! * [`Mempool::refused_rebroadcast`] — rollback re-broadcasts refused
//!   the same way. At any capacity of 1 or more the FIFO fallback always
//!   makes room, so this fires only at capacity 0 (issue #347): a true
//!   zero, never clamped to 1. Nothing queues there, the in-flight
//!   record is still consumed (capacity never changes, so a retry could
//!   never succeed), and the lost registration is counted here and in
//!   [`RollbackOutcome::refused`] — not as a fresh refusal and not as
//!   already pending.

use std::collections::{HashMap, HashSet};

use crate::block::{Block, Registration};
use crate::hash::Hash;

/// The most registrations the pending set holds at once. Generous
/// against the prototype's working set (one commitment per pool per
/// epoch, plus operational-certificate rotations), small enough that a
/// flooded queue cannot grow memory without bound.
pub const MAX_PENDING: usize = 1024;

/// The identity the ledger keys a registration on. Two registrations with
/// the same identity are interchangeable as far as landing is concerned:
/// the first one on a branch wins.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Identity {
    Commitment {
        pool: Hash,
        epoch: u64,
    },
    OpCert {
        pool: Hash,
        scheme_id: u8,
        counter: u64,
    },
    Anchor {
        pool: Hash,
        period: u32,
        bottom_root: [u8; crate::hashkes::N],
    },
}

/// The registration identity the mempool dedupes on. Exposed so the
/// network simulator's gossip relay (issue #95) can key its
/// forward-once bookkeeping on exactly the same identity.
pub fn identity(reg: &Registration) -> Identity {
    match reg {
        Registration::Commitment { pool, epoch, .. } => Identity::Commitment {
            pool: *pool,
            epoch: *epoch,
        },
        Registration::OpCert { pool, opcert } => Identity::OpCert {
            pool: *pool,
            scheme_id: opcert.scheme_id,
            counter: opcert.counter,
        },
        Registration::Anchor { pool, anchor } => Identity::Anchor {
            pool: *pool,
            period: anchor.period,
            bottom_root: anchor.bottom_root,
        },
    }
}

/// What one [`Mempool::rolled_back_detail`] call did (issue #102):
/// the re-submissions that happened and, per registration, the
/// reasons the others did not.
pub struct RollbackOutcome {
    /// Registrations re-queued into the pending set.
    pub requeued: usize,
    /// Registrations whose identity landed on the chain that replaced
    /// the block — a re-queue would be a ledger no-op.
    pub landed: usize,
    /// Registrations whose identity is already pending on this node
    /// (the first copy wins; a registration delivered to the node
    /// before the rollback — e.g. by the gossip relay — lands here).
    pub already_pending: usize,
    /// Registrations the bound refused outright: only possible at
    /// capacity 0, where nothing queues and no entry can be evicted
    /// (issue #347). The record is consumed, so these are lost.
    pub refused: usize,
    /// True when the block had no in-flight record (unknown or
    /// already consumed): nothing was re-queued.
    pub no_record: bool,
}

/// What one submission attempt did; `submit` flattens this to a bool,
/// but a rollback must not count a refusal as already pending.
enum SubmitOutcome {
    Queued,
    AlreadyPending,
    Refused,
}

pub struct Mempool {
    /// Queued registrations, in submission order.
    pending: Vec<Registration>,
    /// Identities of pending entries that arrived as rollback
    /// re-broadcasts; the eviction policy protects these (see the
    /// module docs).
    rebroadcast: HashSet<Identity>,
    /// Registrations carried by blocks that have not settled yet, keyed
    /// by the carrying block's hash.
    in_flight: HashMap<Hash, Vec<Registration>>,
    /// How many pending registrations the capacity bound has evicted.
    evicted: u64,
    /// Evictions whose victim was a protected rollback re-broadcast
    /// (the FIFO-among-equals fallback path).
    evicted_rebroadcast: u64,
    /// Fresh submissions refused because no entry could be evicted.
    refused_fresh: u64,
    /// Rollback re-broadcasts refused because no entry could be
    /// evicted (capacity 0 only; issue #347).
    refused_rebroadcast: u64,
    /// The pending-set bound this mempool enforces.
    capacity: usize,
}

impl Default for Mempool {
    fn default() -> Self {
        Self::with_capacity(MAX_PENDING)
    }
}

impl Mempool {
    pub fn new() -> Self {
        Self::default()
    }

    /// A mempool with a non-default pending-set bound, so tests can
    /// exercise the eviction policy at small scale. Capacity 0 is a
    /// true zero: nothing queues and every refusal is counted
    /// (issue #347).
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            pending: Vec::new(),
            rebroadcast: HashSet::new(),
            in_flight: HashMap::new(),
            evicted: 0,
            evicted_rebroadcast: 0,
            refused_fresh: 0,
            refused_rebroadcast: 0,
            capacity,
        }
    }

    /// How many pending registrations the capacity bound has evicted.
    pub fn evicted(&self) -> u64 {
        self.evicted
    }

    /// Evictions whose victim was a protected rollback re-broadcast:
    /// the FIFO-among-equals fallback path, reached only when every
    /// pending entry is a re-broadcast.
    pub fn evicted_rebroadcast(&self) -> u64 {
        self.evicted_rebroadcast
    }

    /// Fresh submissions refused because no entry could be evicted for
    /// them — the pending set full of protected re-broadcasts, or
    /// capacity 0 (a refused registration never queued).
    pub fn refused_fresh(&self) -> u64 {
        self.refused_fresh
    }

    /// Rollback re-broadcasts refused because no entry could be
    /// evicted for them. Only capacity 0 reaches this: at 1 or more the
    /// FIFO-among-equals fallback always makes room (issue #347).
    pub fn refused_rebroadcast(&self) -> u64 {
        self.refused_rebroadcast
    }

    /// Queue a registration. Returns false if a registration with the
    /// same identity is already pending (the first submission wins,
    /// mirroring the ledger's first-commitment rule), or if the pending
    /// set is full and every entry is a protected rollback re-broadcast
    /// (the submission is refused rather than displacing one), or the
    /// capacity is zero. Returns
    /// true when the registration was queued — possibly after evicting
    /// the oldest unprotected entry to make room.
    pub fn submit(&mut self, reg: Registration) -> bool {
        matches!(self.submit_inner(reg, false), SubmitOutcome::Queued)
    }

    fn submit_inner(&mut self, reg: Registration, rebroadcast: bool) -> SubmitOutcome {
        let id = identity(&reg);
        if let Some(existing) = self.pending.iter().find(|r| identity(r) == id) {
            // Already queued. A re-broadcast of the same identity still
            // upgrades the queued entry's eviction protection: it has
            // demonstrably been carried and rolled back once.
            if rebroadcast {
                self.rebroadcast.insert(identity(existing));
            }
            return SubmitOutcome::AlreadyPending;
        }
        if self.pending.len() >= self.capacity {
            // Make room: the oldest entry the policy does not protect.
            // A fresh submission finds no victim when every entry is a
            // re-broadcast; a re-broadcast then falls back to the
            // oldest entry overall (FIFO among re-broadcasts).
            let victim = self
                .pending
                .iter()
                .position(|r| !self.rebroadcast.contains(&identity(r)))
                .or(if rebroadcast && !self.pending.is_empty() {
                    Some(0)
                } else {
                    None
                });
            let Some(victim) = victim else {
                // A fresh submission facing only re-broadcasts, or any
                // submission at capacity 0, where the set is empty and
                // even a re-broadcast has no FIFO victim (issue #347).
                if rebroadcast {
                    self.refused_rebroadcast += 1;
                } else {
                    self.refused_fresh += 1;
                }
                return SubmitOutcome::Refused;
            };
            let gone = self.pending.remove(victim);
            if self.rebroadcast.contains(&identity(&gone)) {
                self.evicted_rebroadcast += 1;
            }
            self.rebroadcast.remove(&identity(&gone));
            self.evicted += 1;
        }
        if rebroadcast {
            self.rebroadcast.insert(id);
        }
        self.pending.push(reg);
        SubmitOutcome::Queued
    }

    /// The queued registrations, in submission order.
    pub fn pending(&self) -> &[Registration] {
        &self.pending
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// Record that `block` carries its registrations: they leave the
    /// pending set and are remembered under the block's hash until the
    /// block either settles or is rolled back. Safe to call for two
    /// equivocating blocks carrying the same registrations — each gets
    /// its own record.
    pub fn include_block(&mut self, block: &Block) {
        // Issue #314: a body the header does not commit to records
        // nothing and drains nothing, and an existing record is never
        // overwritten by different registrations. A genuine duplicate
        // still drains a late re-submission of what it carries.
        if block.header.body.body_hash != block.body_hash() {
            return;
        }
        if block.registrations.is_empty() {
            return;
        }
        let hash = block.header.hash();
        if let Some(existing) = self.in_flight.get(&hash) {
            if existing != &block.registrations {
                return;
            }
        }
        let carried: Vec<Identity> = block.registrations.iter().map(identity).collect();
        self.pending.retain(|r| !carried.contains(&identity(r)));
        for id in &carried {
            self.rebroadcast.remove(id);
        }
        self.in_flight.insert(hash, block.registrations.clone());
    }

    /// A block left a chain: re-queue its registrations, except any whose
    /// identity is among `surviving` (registrations that landed on the
    /// chain that replaced it). Returns how many were re-queued. Unknown
    /// or already-consumed blocks re-queue nothing.
    pub fn rolled_back(&mut self, block: &Hash, surviving: &[Registration]) -> usize {
        self.rolled_back_detail(block, surviving).requeued
    }

    /// `rolled_back` with the non-re-queued registrations split by
    /// reason (issue #102): identities that landed on the surviving
    /// chain, and identities already pending on this node (the first
    /// copy wins — a registration delivered before the rollback, e.g.
    /// by the gossip relay, lands here). Identical behaviour to
    /// `rolled_back`; the split is what the network simulator's
    /// re-submission instrumentation counts.
    pub fn rolled_back_detail(
        &mut self,
        block: &Hash,
        surviving: &[Registration],
    ) -> RollbackOutcome {
        let Some(regs) = self.in_flight.remove(block) else {
            return RollbackOutcome {
                requeued: 0,
                landed: 0,
                already_pending: 0,
                refused: 0,
                no_record: true,
            };
        };
        let landed: Vec<Identity> = surviving.iter().map(identity).collect();
        let mut out = RollbackOutcome {
            requeued: 0,
            landed: 0,
            already_pending: 0,
            refused: 0,
            no_record: false,
        };
        for reg in regs {
            if landed.contains(&identity(&reg)) {
                out.landed += 1;
            } else {
                match self.submit_inner(reg, true) {
                    SubmitOutcome::Queued => out.requeued += 1,
                    SubmitOutcome::AlreadyPending => out.already_pending += 1,
                    SubmitOutcome::Refused => out.refused += 1,
                }
            }
        }
        out
    }

    /// True when this mempool holds the identity: pending, or carried
    /// by an in-flight block (received, not yet settled or rolled
    /// back). Used by the network simulator's re-gossip instrumentation
    /// (issue #102).
    pub fn holds(&self, id: &Identity) -> bool {
        self.pending.iter().any(|r| identity(r) == *id)
            || self
                .in_flight
                .values()
                .any(|regs| regs.iter().any(|r| identity(r) == *id))
    }

    /// Forget a block's in-flight record without re-queueing: the block
    /// has settled (rolled back deeper than this is rejected by chain
    /// selection), so its registrations have landed for good.
    pub fn settled(&mut self, block: &Hash) {
        self.in_flight.remove(block);
    }
}
