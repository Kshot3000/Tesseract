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
//!   epoch is a no-op — an operational certificate by (pool, scheme,
//!   counter), so a rotation to a higher counter is a distinct
//!   registration that can queue alongside the old one, and top material
//!   by (pool, KES key, period) — one material per period per key.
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

use std::collections::HashMap;

use crate::block::{Block, Registration};
use crate::hash::Hash;

/// The identity the ledger keys a registration on. Two registrations with
/// the same identity are interchangeable as far as landing is concerned:
/// the first one on a branch wins.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Identity {
    Commitment {
        pool: Hash,
        epoch: u64,
    },
    OpCert {
        pool: Hash,
        scheme_id: u8,
        counter: u64,
    },
    TopMaterial {
        pool: Hash,
        kes_pk: Hash,
        period: u32,
    },
}

fn identity(reg: &Registration) -> Identity {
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
        Registration::TopMaterial {
            pool,
            kes_pk,
            material,
        } => Identity::TopMaterial {
            pool: *pool,
            kes_pk: *kes_pk,
            period: material.period,
        },
    }
}

#[derive(Default)]
pub struct Mempool {
    /// Queued registrations, in submission order.
    pending: Vec<Registration>,
    /// Registrations carried by blocks that have not settled yet, keyed
    /// by the carrying block's hash.
    in_flight: HashMap<Hash, Vec<Registration>>,
}

impl Mempool {
    pub fn new() -> Self {
        Self::default()
    }

    /// Queue a registration. Returns false — and changes nothing — if a
    /// registration with the same identity is already pending (the first
    /// submission wins, mirroring the ledger's first-commitment rule).
    pub fn submit(&mut self, reg: Registration) -> bool {
        let id = identity(&reg);
        if self.pending.iter().any(|r| identity(r) == id) {
            return false;
        }
        self.pending.push(reg);
        true
    }

    /// The queued registrations, in submission order.
    pub fn pending(&self) -> &[Registration] {
        &self.pending
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// Record that `block` carries its registrations. Commitments and
    /// op certs are first-on-branch-wins, so they leave the pending set
    /// and are remembered under the block's hash until the block either
    /// settles or is rolled back. Top material is the exception: every
    /// branch needs it, and a private-chain fork that diverged before the
    /// registration landed still has to carry it, so it stays pending
    /// (it is still recorded in flight for the rollback path). Safe to
    /// call for two equivocating blocks carrying the same registrations —
    /// each gets its own record.
    pub fn include_block(&mut self, block: &Block) {
        if block.registrations.is_empty() {
            return;
        }
        let carried: Vec<Identity> = block
            .registrations
            .iter()
            .map(identity)
            .filter(|id| !matches!(id, Identity::TopMaterial { .. }))
            .collect();
        self.pending.retain(|r| !carried.contains(&identity(r)));
        self.in_flight
            .insert(block.header.hash(), block.registrations.clone());
    }

    /// A block left a chain: re-queue its registrations, except any whose
    /// identity is among `surviving` (registrations that landed on the
    /// chain that replaced it). Returns how many were re-queued. Unknown
    /// or already-consumed blocks re-queue nothing.
    pub fn rolled_back(&mut self, block: &Hash, surviving: &[Registration]) -> usize {
        let Some(regs) = self.in_flight.remove(block) else {
            return 0;
        };
        let landed: Vec<Identity> = surviving.iter().map(identity).collect();
        let mut n = 0;
        for reg in regs {
            if landed.contains(&identity(&reg)) {
                continue;
            }
            if self.submit(reg) {
                n += 1;
            }
        }
        n
    }

    /// Forget a block's in-flight record without re-queueing: the block
    /// has settled (rolled back deeper than this is rejected by chain
    /// selection), so its registrations have landed for good.
    pub fn settled(&mut self, block: &Hash) {
        self.in_flight.remove(block);
    }
}
