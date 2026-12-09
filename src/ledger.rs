//! Chain state and header validation (the consensus rules).

use std::collections::BTreeMap;
use std::fmt;

use crate::block::{pool_id, Block, Header, HeaderBody, OpCert, Registration};
use crate::hash::{h, Hash};
use crate::hashkes::{self, PeriodAnchor};
use crate::ivrf;
use crate::kes::{self, KesScheme, KesSig};
use crate::leader::{is_leader_exact, neg_ln_one_minus};
use crate::params::Params;
use crate::scheme;
use ed25519_dalek::{Signature, VerifyingKey};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    UnknownPool,
    NotAfterTip,
    WrongPrev,
    WrongBlockNo,
    NoCommitment {
        epoch: u64,
    },
    LateCommitment {
        target: u64,
        slot: Option<u64>,
    },
    BadLeaderProof,
    NotLeader,
    NoOpCert,
    BadOpCert,
    /// The header's body hash does not match the block's registrations.
    WrongBodyHash,
    OpCertCounterNotIncreased,
    StaleOpCert,
    /// Header tag differs from what the era schedule requires for its slot.
    WrongScheme {
        expected: u8,
        got: u8,
    },
    /// Tag not in the registry.
    UnknownScheme(u8),
    /// A signature the scheme requires is missing, or one it forbids is present.
    CredentialMismatch,
    BadClassicalSignature,
    /// The chain does not contain the cutover checkpoint block.
    CheckpointMismatch,
    KesPeriodOutOfRange,
    BadKesSignature,
    /// The hash KES checkpoint could not be persisted (SPEC §12).
    CheckpointIo(String),
    /// The parent block is stored, but its ledger state has been pruned
    /// as settled (SPEC §8a), so a child cannot be validated against it.
    PrunedParent,
    /// An anchored header's KES period has no registered anchor on this
    /// branch (SPEC §7b).
    NoAnchor {
        period: u32,
    },
    /// A period anchor that no KES key of the pool certifies.
    BadAnchor,
    /// A different anchor is already registered for this key and period.
    AnchorConflict,
    /// A self-anchoring header (full hash-KES signature in an anchored
    /// era) whose period already has an anchor on this branch: it must use
    /// the short form, so each header has exactly one valid encoding.
    AnchorAlreadyOnChain {
        period: u32,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

impl std::error::Error for Error {}

#[derive(Clone)]
pub struct Pool {
    pub cold_vk: Vec<u8>,
    pub stake: u64,
    /// iVRF commitment per epoch.
    pub commitments: BTreeMap<u64, Hash>,
    /// The pool's current operational certificate for each header scheme id,
    /// registered on chain.
    pub opcerts: BTreeMap<u8, OpCert>,
    /// A registered operational certificate that has not taken effect yet,
    /// per scheme id: the certificate and the first slot at which it is
    /// current (SPEC §7a activation delay). At most one can be pending per
    /// scheme; registering a newer one replaces a pending one that never
    /// activated.
    pub pending_opcerts: BTreeMap<u8, (OpCert, u64)>,
    /// Registered KES period anchors (SPEC §7b), by (KES public key,
    /// period relative to that key's certificate). Keyed by the KES key
    /// so a rotated key needs anchors of its own.
    pub anchors: BTreeMap<(Hash, u32), PeriodAnchor>,
}

/// Chain state as of one block. Cloned per block by `chain::ChainStore`, so
/// that competing branches can each be validated against their own parent.
#[derive(Clone)]
pub struct Ledger {
    pub params: Params,
    /// `-ln(1 - f)` in fixed point, fixed at genesis.
    neg_ln_1mf: num_bigint::BigInt,
    pools: BTreeMap<Hash, Pool>,
    total_stake: u64,
    /// Finalised nonce per epoch.
    nonces: BTreeMap<u64, Hash>,
    /// Epoch whose blocks we are currently accumulating into `acc`.
    epoch: u64,
    acc: Hash,
    tip: Option<(Hash, u64, u64)>, // (hash, block_no, slot)
    /// Every stake change, in order: (slot, or None at genesis; pool; new stake).
    stake_log: Vec<(Option<u64>, Hash, u64)>,
}

impl Ledger {
    pub fn new(params: Params, genesis_nonce: Hash) -> Self {
        let mut nonces = BTreeMap::new();
        nonces.insert(0, genesis_nonce);
        // Epoch 1's nonce is fixed at genesis too, so commitments for 0 and 1
        // can be made at genesis.
        nonces.insert(1, h("tesseract/nonce/genesis-1", &[&genesis_nonce]));
        let (num, den) = params.active_slot_coeff;
        Ledger {
            neg_ln_1mf: neg_ln_one_minus(num, den),
            params,
            pools: BTreeMap::new(),
            total_stake: 0,
            nonces,
            epoch: 1,
            acc: [0; 32],
            tip: None,
            stake_log: Vec::new(),
        }
    }

    /// Register a pool with `stake`. `now` is the registration slot, or
    /// `None` at genesis. Like any stake change (rule 7.0), a pool registered
    /// at slot `now` counts only in snapshots taken after it, so from epoch
    /// `epoch_of(now) + 2` on, never in an epoch whose randomness may
    /// already be forming.
    pub fn register_pool(&mut self, cold_vk: Vec<u8>, stake: u64, now: Option<u64>) -> Hash {
        let id = pool_id(&cold_vk);
        self.total_stake += stake;
        self.stake_log.push((now, id, stake));
        self.pools.insert(
            id,
            Pool {
                cold_vk,
                stake,
                commitments: BTreeMap::new(),
                opcerts: BTreeMap::new(),
                pending_opcerts: BTreeMap::new(),
                anchors: BTreeMap::new(),
            },
        );
        id
    }

    /// Change a registered pool's live stake at slot `now` (for example after
    /// delegation changes). It affects leader election only from the epoch
    /// whose snapshot is taken after `now` (rule 7.0).
    pub fn set_stake(&mut self, pool: &Hash, stake: u64, now: u64) -> Result<(), Error> {
        let p = self.pools.get_mut(pool).ok_or(Error::UnknownPool)?;
        self.total_stake = self.total_stake - p.stake + stake;
        p.stake = stake;
        self.stake_log.push((Some(now), *pool, stake));
        Ok(())
    }

    /// `(pool stake, total stake)` used for leader election in `epoch`.
    ///
    /// Rule 7.0: the stake distribution for epoch `e` is the one in force at
    /// the first slot of epoch `e - 1`, before any block that feeds `η_e`
    /// exists. A pool that changes its stake after seeing part of the
    /// randomness changes nothing until a later epoch, so stake can't be used
    /// to grind. Epochs 0 and 1 use the genesis distribution.
    pub fn stake_for(&self, pool: &Hash, epoch: u64) -> (u64, u64) {
        let cutoff = epoch.saturating_sub(1) * self.params.slots_per_epoch;
        let mut dist: BTreeMap<Hash, u64> = BTreeMap::new();
        for (slot, p, s) in &self.stake_log {
            if slot.is_none_or(|t| t < cutoff) {
                dist.insert(*p, *s);
            }
        }
        (dist.get(pool).copied().unwrap_or(0), dist.values().sum())
    }

    /// Deterministic fixed-point leader check for `pool` in `epoch` with
    /// leader output `output`.
    pub fn is_leader(&self, pool: &Hash, epoch: u64, output: &Hash) -> bool {
        let (stake, total) = self.stake_for(pool, epoch);
        is_leader_exact(output, &self.neg_ln_1mf, stake, total)
    }

    /// The leader output a header's iVRF proof yields under this (parent)
    /// state, or `None` if the proof does not verify against the pool's
    /// commitment for the header's epoch. This is the same output `apply`
    /// checks with `is_leader`; it is exposed so chain selection can break
    /// equal-length ties by leader output (SPEC §8a). Takes `&mut self`
    /// only because resolving the epoch nonce may finalise earlier epochs,
    /// exactly as in `apply`.
    pub fn leader_output(&mut self, b: &HeaderBody) -> Option<Hash> {
        let epoch = self.params.epoch_of(b.slot);
        let index = self.params.slot_in_epoch(b.slot);
        let commitment = *self.pools.get(&b.pool_id)?.commitments.get(&epoch)?;
        let depth = ivrf::depth_for(self.params.slots_per_epoch);
        let nonce = self.nonce_for(epoch);
        ivrf::verify(&commitment, depth, index, &nonce, &b.leader_proof).map(|out| out.leader)
    }

    pub fn relative_stake(&self, pool: &Hash) -> f64 {
        self.pools
            .get(pool)
            .map_or(0.0, |p| p.stake as f64 / self.total_stake as f64)
    }

    /// Record a pool's iVRF commitment for `target` epoch. `now` is the current
    /// slot, or `None` at genesis.
    ///
    /// Rule 7.1. The nonce for epoch E is built from blocks in epoch E-1, so
    /// the commitment for E must be on chain before E-1 starts; later, a pool
    /// could choose its secret values with partial knowledge of the nonce.
    /// It must also be *settled* by then: registered at least a stability
    /// window before epoch E-1 starts, so no allowed rollback can remove or
    /// replace it once the nonce starts forming.
    pub fn register_commitment(
        &mut self,
        pool: &Hash,
        target: u64,
        commitment: Hash,
        now: Option<u64>,
    ) -> Result<(), Error> {
        let on_time = match now {
            None => target <= 1,
            Some(s) => {
                let deadline = target.saturating_sub(1) * self.params.slots_per_epoch;
                target >= 2 && s + self.params.stability_window <= deadline
            }
        };
        if !on_time {
            return Err(Error::LateCommitment { target, slot: now });
        }
        let p = self.pools.get_mut(pool).ok_or(Error::UnknownPool)?;
        // First commitment wins: a pool cannot swap it once made.
        p.commitments.entry(target).or_insert(commitment);
        Ok(())
    }

    /// Register a new operational certificate for `pool`. Its counter must
    /// be higher than both the current certificate's and any pending one's,
    /// so counters never go backwards along a branch.
    ///
    /// `now` is the slot the registration lands in, or `None` at genesis.
    /// A genesis certificate is current at once (the pool must be able to
    /// forge from slot 0). Any later certificate only becomes current at
    /// slot `now + opcert_activation_delay` (SPEC §7a): until then the
    /// previous certificate stays current and the new KES key's headers are
    /// stale. The fixed delay is what lets every node agree on which
    /// certificate was current at every slot, even across rollbacks — and
    /// it is also the honest cost: revoking a compromised hot key takes
    /// the delay, it is not instant.
    ///
    /// Keeping the certificate on chain, rather than in every header, saves
    /// ~2.4 KB per header (the ML-DSA cold signature is checked once, here).
    pub fn register_opcert(
        &mut self,
        pool: &Hash,
        oc: OpCert,
        now: Option<u64>,
    ) -> Result<(), Error> {
        let delay = self.params.opcert_activation_delay;
        let p = self.pools.get_mut(pool).ok_or(Error::UnknownPool)?;
        let def = scheme::lookup(oc.scheme_id).ok_or(Error::UnknownScheme(oc.scheme_id))?;
        if def.classical != oc.classical_vk.is_some() {
            return Err(Error::CredentialMismatch);
        }
        if !oc.verify(&p.cold_vk) {
            return Err(Error::BadOpCert);
        }
        let highest = [
            p.opcerts.get(&oc.scheme_id).map(|c| c.counter),
            p.pending_opcerts.get(&oc.scheme_id).map(|(c, _)| c.counter),
        ]
        .into_iter()
        .flatten()
        .max();
        if let Some(cur) = highest {
            if oc.counter <= cur {
                return Err(Error::OpCertCounterNotIncreased);
            }
        }
        match now {
            None => {
                p.pending_opcerts.remove(&oc.scheme_id);
                p.opcerts.insert(oc.scheme_id, oc);
            }
            Some(slot) => {
                p.pending_opcerts.insert(oc.scheme_id, (oc, slot + delay));
            }
        }
        Ok(())
    }

    /// Register a KES period anchor for `pool` (SPEC §7b). It must verify
    /// under the KES key of one of the pool's certificates for an anchored
    /// scheme, current or pending, and is stored under that key. The first anchor for a key
    /// and period wins: re-registering the same one is a no-op, a different
    /// one is refused. Only the key holder can make a second anchor, by
    /// signing a second bottom root with the period's top one-time key,
    /// and the first stays authoritative.
    ///
    /// No timing rule: an anchor affects neither leader election nor the
    /// nonce, so registering it late only costs the pool its own blocks.
    /// Like every registration it is branch-local.
    pub fn register_anchor(&mut self, pool: &Hash, anchor: PeriodAnchor) -> Result<(), Error> {
        let max = self.params.max_kes_periods;
        let p = self.pools.get_mut(pool).ok_or(Error::UnknownPool)?;
        let key = p
            .opcerts
            .values()
            .chain(p.pending_opcerts.values().map(|(oc, _)| oc))
            .filter(|oc| {
                scheme::lookup(oc.scheme_id).and_then(|d| d.kes) == Some(KesScheme::HashAnchored)
            })
            .map(|oc| oc.kes_pk)
            .find(|pk| hashkes::verify_anchor(pk, max, &anchor))
            .ok_or(Error::BadAnchor)?;
        match p.anchors.get(&(key, anchor.period)) {
            Some(old) if *old == anchor => Ok(()),
            Some(_) => Err(Error::AnchorConflict),
            None => {
                p.anchors.insert((key, anchor.period), anchor);
                Ok(())
            }
        }
    }

    /// True if `pool` has an anchor on this branch for KES key `kes_pk` and
    /// relative period `period`.
    pub fn has_period_anchor(&self, pool: &Hash, kes_pk: &Hash, period: u32) -> bool {
        self.pools
            .get(pool)
            .is_some_and(|p| p.anchors.contains_key(&(*kes_pk, period)))
    }

    /// True if exactly this anchor is registered for `pool` on this branch.
    pub fn has_anchor(&self, pool: &Hash, anchor: &PeriodAnchor) -> bool {
        self.pools
            .get(pool)
            .is_some_and(|p| p.anchors.values().any(|a| a == anchor))
    }

    /// Make `pool`'s pending certificate for `scheme_id` current if its
    /// activation slot has been reached by `slot`. Branch-local, like
    /// everything in this state: a branch that never carried the
    /// registration never activates it, and a rollback past the carrying
    /// block abandons it.
    fn promote_opcert(&mut self, pool: &Hash, scheme_id: u8, slot: u64) {
        let Some(p) = self.pools.get_mut(pool) else {
            return;
        };
        let due = matches!(
            p.pending_opcerts.get(&scheme_id),
            Some((_, activation)) if slot >= *activation
        );
        if due {
            let (oc, _) = p.pending_opcerts.remove(&scheme_id).unwrap();
            p.opcerts.insert(scheme_id, oc);
        }
    }

    pub fn tip(&self) -> Option<(Hash, u64, u64)> {
        self.tip
    }

    /// Advance the nonce state to `epoch`, finalising every epoch in between.
    /// Returns that epoch's nonce.
    pub fn nonce_for(&mut self, epoch: u64) -> Hash {
        while self.epoch < epoch {
            // Nonce for epoch+1 = H(nonce of epoch, outputs accumulated in epoch).
            let prev = self.nonces[&self.epoch];
            let next = h("tesseract/nonce/epoch", &[&prev, &self.acc]);
            self.epoch += 1;
            self.nonces.entry(self.epoch).or_insert(next);
            self.acc = [0; 32];
        }
        self.nonces[&epoch]
    }

    /// Preview of the next epoch's nonce: what `nonce_for` will finalise for
    /// epoch `self.epoch + 1` if the current epoch's accumulation stopped
    /// now, optionally folding one more block's nonce output into the
    /// accumulator first. Returns that epoch and the nonce. Changes nothing.
    /// A grinding adversary prices a block with this: publish it and the
    /// nonce moves one way, withhold it and the nonce moves the other.
    pub fn preview_next_nonce(&self, extra: Option<&Hash>) -> (u64, Hash) {
        let acc = match extra {
            Some(n) => h("tesseract/nonce/acc", &[&self.acc, n]),
            None => self.acc,
        };
        let next = h("tesseract/nonce/epoch", &[&self.nonces[&self.epoch], &acc]);
        (self.epoch + 1, next)
    }

    /// Validate a full block and apply it: the header first, then the
    /// registrations its body carries, in order, timed from the block's
    /// slot. A registration that fails validation (a late commitment, a
    /// bad operational certificate) invalidates the whole block, so a
    /// registration is never half-applied. Registrations take effect only
    /// from the next block on this branch: the carrying block itself is
    /// validated against the state without them.
    pub fn apply_block(&mut self, block: &Block) -> Result<(), Error> {
        if block.header.body.body_hash != block.body_hash() {
            return Err(Error::WrongBodyHash);
        }
        self.apply(&block.header)?;
        let slot = block.header.body.slot;
        for r in &block.registrations {
            match r {
                Registration::Commitment {
                    pool,
                    epoch,
                    commitment,
                } => self.register_commitment(pool, *epoch, *commitment, Some(slot))?,
                Registration::OpCert { pool, opcert } => {
                    self.register_opcert(pool, opcert.clone(), Some(slot))?
                }
                Registration::Anchor { pool, anchor } => {
                    self.register_anchor(pool, anchor.clone())?
                }
            }
        }
        Ok(())
    }

    /// Validate `header` against the current tip and apply it.
    pub fn apply(&mut self, header: &Header) -> Result<(), Error> {
        let b = &header.body;
        let p = &self.params;
        let epoch = p.epoch_of(b.slot);
        let index = p.slot_in_epoch(b.slot);

        // Chain linkage.
        let (prev, next_no) = match self.tip {
            Some((hash, no, slot)) => {
                if b.slot <= slot {
                    return Err(Error::NotAfterTip);
                }
                (hash, no + 1)
            }
            None => ([0u8; 32], 0),
        };
        if b.prev != prev {
            return Err(Error::WrongPrev);
        }
        if b.block_no != next_no {
            return Err(Error::WrongBlockNo);
        }

        // A pending operational certificate whose activation slot this
        // header has reached is the current one for this header (§7a).
        self.promote_opcert(&b.pool_id, b.scheme_id, b.slot);
        let pool = self.pools.get(&b.pool_id).ok_or(Error::UnknownPool)?;
        let commitment = *pool
            .commitments
            .get(&epoch)
            .ok_or(Error::NoCommitment { epoch })?;
        // Scheme tag: exactly what the era schedule says, never negotiated.
        let expected = self.params.scheme_id_at(b.slot);
        if b.scheme_id != expected {
            return Err(Error::WrongScheme {
                expected,
                got: b.scheme_id,
            });
        }
        let def = scheme::lookup(b.scheme_id).ok_or(Error::UnknownScheme(b.scheme_id))?;
        // The credentials present must be exactly those the scheme requires,
        // checked before any cryptography.
        let kes_ok = matches!(
            (def.kes, &header.kes_sig),
            (None, None)
                | (Some(KesScheme::MlDsa44), Some(KesSig::MlDsa(_)))
                | (Some(KesScheme::HashWots), Some(KesSig::Hash(_)))
                | (Some(KesScheme::HashAnchored), Some(KesSig::Slot(_)))
                // Self-anchoring: the full signature, only while the
                // period has no anchor on this branch (checked below).
                | (Some(KesScheme::HashAnchored), Some(KesSig::Hash(_)))
        );
        if !kes_ok || def.classical != header.classical_sig.is_some() {
            return Err(Error::CredentialMismatch);
        }
        let oc = pool
            .opcerts
            .get(&b.scheme_id)
            .cloned()
            .ok_or(Error::NoOpCert)?;
        let depth = ivrf::depth_for(self.params.slots_per_epoch);
        let kes_period = self.params.kes_period_of(b.slot);
        let max_kes = self.params.max_kes_periods;
        // An anchored signature is checked against the anchor registered on
        // this branch for the signing key and period (SPEC §7b).
        let anchor = match &header.kes_sig {
            Some(KesSig::Slot(_)) => {
                let rel = kes_period
                    .checked_sub(oc.start_period)
                    .filter(|&r| r < max_kes)
                    .ok_or(Error::KesPeriodOutOfRange)?;
                Some(
                    pool.anchors
                        .get(&(oc.kes_pk, rel))
                        .cloned()
                        .ok_or(Error::NoAnchor { period: rel })?,
                )
            }
            Some(KesSig::Hash(_)) if def.kes == Some(KesScheme::HashAnchored) => {
                let rel = kes_period
                    .checked_sub(oc.start_period)
                    .filter(|&r| r < max_kes)
                    .ok_or(Error::KesPeriodOutOfRange)?;
                if pool.anchors.contains_key(&(oc.kes_pk, rel)) {
                    return Err(Error::AnchorAlreadyOnChain { period: rel });
                }
                None
            }
            _ => None,
        };
        // The anchor a self-anchoring header proves, registered below once
        // every check has passed.
        let mut self_anchor = None;
        let cutoff = self.params.nonce_cutoff;

        // Leader election.
        let nonce = self.nonce_for(epoch);
        let out = ivrf::verify(&commitment, depth, index, &nonce, &b.leader_proof)
            .ok_or(Error::BadLeaderProof)?;
        if !self.is_leader(&b.pool_id, epoch, &out.leader) {
            return Err(Error::NotLeader);
        }

        // Delegation from cold key to KES key: only the pool's current
        // on-chain certificate counts.
        if b.opcert_counter != oc.counter {
            return Err(Error::StaleOpCert);
        }

        // Block signatures: every one the scheme requires, over the same
        // bytes (which start with the domain string and the scheme id).
        let signed = b.signed_bytes();
        if let Some(sig) = &header.classical_sig {
            let vk = oc.classical_vk.ok_or(Error::CredentialMismatch)?;
            let ok = VerifyingKey::from_bytes(&vk)
                .map(|vk| {
                    vk.verify_strict(&signed, &Signature::from_bytes(sig))
                        .is_ok()
                })
                .unwrap_or(false);
            if !ok {
                return Err(Error::BadClassicalSignature);
            }
        }
        if let Some(sig) = &header.kes_sig {
            let start = oc.start_period;
            if kes_period < start || kes_period - start >= max_kes {
                return Err(Error::KesPeriodOutOfRange);
            }
            let rel = kes_period - start;
            let offset = self.params.slot_in_kes_period(b.slot);
            let ok = match (sig, &anchor) {
                (KesSig::Slot(s), Some(a)) => {
                    kes::verify_anchored(&self.params, a, rel, offset, &signed, s)
                }
                (KesSig::Hash(s), None) if def.kes == Some(KesScheme::HashAnchored) => {
                    self_anchor = kes::verify_self_anchored(
                        &self.params,
                        &oc.kes_pk,
                        rel,
                        offset,
                        &signed,
                        s,
                    );
                    self_anchor.is_some()
                }
                _ => kes::verify_any(&self.params, &oc.kes_pk, rel, offset, &signed, sig),
            };
            if !ok {
                return Err(Error::BadKesSignature);
            }
        }

        // All checks passed: update state. A self-anchoring header
        // registers the anchor it proved, so the pool's later headers in
        // the period on this branch use the short form.
        if let Some(a) = self_anchor {
            let kes_pk = oc.kes_pk;
            if let Some(p) = self.pools.get_mut(&b.pool_id) {
                p.anchors.insert((kes_pk, a.period), a);
            }
        }
        if index < cutoff {
            self.acc = h("tesseract/nonce/acc", &[&self.acc, &out.nonce]);
        }
        self.tip = Some((header.hash(), b.block_no, b.slot));
        Ok(())
    }
}
