//! Chain state and header validation (the consensus rules).

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::sync::Arc;

use crate::block::{
    classical_vk_decodes_nonweak, pool_id, Block, Header, HeaderBody, OpCert, Registration,
    COLD_VK_LEN,
};
use crate::hash::{h, Hash};
use crate::hashkes::{self, PeriodAnchor};
use crate::ivrf;
use crate::kes::{self, KesScheme, KesSig};
use crate::leader::{is_leader_exact, neg_ln_one_minus};
use crate::params::Params;
use crate::scheme;
use ed25519_dalek::{Signature, VerifyingKey};

/// How many epochs past the epoch it lands in a commitment may target
/// (rule 7.1). Honest pools commit two epochs ahead. The bound keeps every
/// epoch a header can name within a few epochs of the chain, so resolving
/// its nonce costs a few hashes and never a loop whose length an attacker
/// chooses (`tests/consensus.rs`, found by `tests/fuzz.rs`).
pub const COMMITMENT_HORIZON_EPOCHS: u64 = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    UnknownPool,
    /// A stake distribution whose total does not fit in `u64` (issue #292):
    /// refused rather than panicking in debug or wrapping the leader
    /// check's denominator in release.
    StakeOverflow,
    /// A pool id that is already registered (issue #292).
    DuplicatePool,
    /// A cold verification key that is not `COLD_VK_LEN` bytes
    /// (issue #457): no operational certificate can ever verify
    /// under it and the genesis wire form cannot carry it, so
    /// registering it would land a dead pool whose nonzero stake
    /// still counted in later snapshots' denominators.
    BadColdKeyLength,
    /// A stake change dated before the last logged one, or a genesis
    /// (`None`) entry after a slotted one (issue #292): the stake log is
    /// in order, so every snapshot is a prefix whose total was checked.
    StakeChangeOutOfOrder,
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
    /// A commitment for an epoch more than `COMMITMENT_HORIZON_EPOCHS`
    /// past the one it lands in (rule 7.1).
    EarlyCommitment {
        target: u64,
        slot: u64,
    },
    /// A header for an epoch more than `COMMITMENT_HORIZON_EPOCHS` past
    /// the chain's: no commitment can exist for it, and resolving its
    /// nonce would cost one hash per epoch in between.
    TooFarAhead {
        epoch: u64,
        current: u64,
    },
    BadLeaderProof,
    NotLeader,
    NoOpCert,
    BadOpCert,
    /// The header's body hash does not match the block's registrations.
    WrongBodyHash,
    OpCertCounterNotIncreased,
    /// An opcert whose activation slot (`slot + opcert_activation_delay`)
    /// does not fit in `u64` (issue #296): refused rather than panicking
    /// in debug or wrapping to an already-passed slot in release.
    OpCertActivationOverflow,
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
    /// The external monotonic anchor refused or could not be honoured
    /// (SPEC §12, issue #219): signing state is in doubt, fail closed.
    MonotonicAnchor(String),
    /// A KES rotation seed regenerated a key this pool has already held
    /// (SPEC §12, issues #224, #233) — in this process, in its persisted
    /// checkpoint history, or in its external anchor's history: adopting
    /// it under a fresh checkpoint could re-open released one-time
    /// leaves, so the rotation is refused untouched.
    KesKeyReused,
    /// A registration or KES rotation handed a ledger whose KES
    /// scheme or tree shape drifted from the forger's own, or whose
    /// KES period has no slots (issues #359, #419): the key is
    /// built from the forger's parameters, so registering it there
    /// would land a pool, and adopting a successor there would
    /// drop a working key — anchored, burn it externally — for one
    /// whose every KES forge on that ledger issue #355's preflight
    /// refuses. Refused before anything is generated, registered,
    /// enrolled, or persisted.
    KesParamsMismatch,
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
    /// activated, and queues behind one whose activation slot has already
    /// been reached (issue #286).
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
    /// Copy-on-write: a clone shares every pool and copies only the ones
    /// it then changes (`pool_mut`). A pool holds an ~8 KB SLH-DSA
    /// operational certificate, so copying all of them for every block
    /// would dominate validation at mainnet pool counts.
    pools: BTreeMap<Hash, Arc<Pool>>,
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

/// Make `p`'s pending certificate for `scheme_id` current if `slot` has
/// reached its activation slot. The one promotion rule, run both by a
/// header from the pool and by a newer registration landing (issue #286),
/// so which certificate is current at a slot is a function of the
/// registration history and the slot, never of whether the pool forged.
fn promote_due(p: &mut Pool, scheme_id: u8, slot: u64) {
    if matches!(
        p.pending_opcerts.get(&scheme_id),
        Some((_, activation)) if slot >= *activation
    ) {
        let (oc, _) = p.pending_opcerts.remove(&scheme_id).unwrap();
        p.opcerts.insert(scheme_id, oc);
    }
}

/// Rule 7.1 settlement timing for a commitment to `target` landing at
/// `slot`: `target >= 2` and `slot + stability_window` no later than the
/// first slot of epoch `target - 1`. Computed in `u128` (issue #296):
/// a wire epoch is an unbounded `u64`, so the deadline product and the
/// slot sum can both pass `u64` -- in `u64` they panicked debug builds
/// and wrapped in release. The one copy, shared by the ledger and the
/// simulator's carrying filter, so the two cannot drift apart. The
/// commitment horizon is a separate check in `register_commitment`.
pub fn commitment_on_time(params: &Params, slot: u64, target: u64) -> bool {
    target >= 2
        && u128::from(slot) + u128::from(params.stability_window)
            <= u128::from(target - 1) * u128::from(params.slots_per_epoch)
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

    /// Refuse a stake-log entry that would break log order (issue #292):
    /// genesis (`None`) entries first, then non-decreasing slots.
    fn check_stake_order(&self, now: Option<u64>) -> Result<(), Error> {
        match (self.stake_log.last().map(|(t, _, _)| *t), now) {
            (Some(Some(_)), None) => Err(Error::StakeChangeOutOfOrder),
            (Some(Some(last)), Some(now)) if now < last => Err(Error::StakeChangeOutOfOrder),
            _ => Ok(()),
        }
    }

    /// Register a pool with `stake`. `now` is the registration slot, or
    /// `None` at genesis. Like any stake change (rule 7.0), a pool registered
    /// at slot `now` counts only in snapshots taken after it, so from epoch
    /// `epoch_of(now) + 2` on, never in an epoch whose randomness may
    /// already be forming.
    pub fn register_pool(
        &mut self,
        cold_vk: Vec<u8>,
        stake: u64,
        now: Option<u64>,
    ) -> Result<Hash, Error> {
        // Shape first (issue #457), then all checks before any
        // mutation (issue #292).
        if cold_vk.len() != COLD_VK_LEN {
            return Err(Error::BadColdKeyLength);
        }
        let id = pool_id(&cold_vk);
        if self.pools.contains_key(&id) {
            return Err(Error::DuplicatePool);
        }
        self.check_stake_order(now)?;
        let total = self
            .total_stake
            .checked_add(stake)
            .ok_or(Error::StakeOverflow)?;
        self.total_stake = total;
        self.stake_log.push((now, id, stake));
        self.pools.insert(
            id,
            Arc::new(Pool {
                cold_vk,
                stake,
                commitments: BTreeMap::new(),
                opcerts: BTreeMap::new(),
                pending_opcerts: BTreeMap::new(),
                anchors: BTreeMap::new(),
            }),
        );
        Ok(id)
    }

    /// Change a registered pool's live stake at slot `now` (for example after
    /// delegation changes). It affects leader election only from the epoch
    /// whose snapshot is taken after `now` (rule 7.0).
    pub fn set_stake(&mut self, pool: &Hash, stake: u64, now: u64) -> Result<(), Error> {
        let old = self.pools.get(pool).ok_or(Error::UnknownPool)?.stake;
        self.check_stake_order(Some(now))?;
        // `old <= total_stake` by the checked-total invariant (#292).
        let total = (self.total_stake - old)
            .checked_add(stake)
            .ok_or(Error::StakeOverflow)?;
        self.total_stake = total;
        Arc::make_mut(self.pools.get_mut(pool).unwrap()).stake = stake;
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
        // `u128`, not saturating `u64` (issue #463): saturation
        // collapsed a cutoff past `u64::MAX` into exactly `u64::MAX`,
        // so an entry dated at the last representable slot was
        // dropped from every snapshot. A product of two `u64`s
        // always fits in `u128`.
        let cutoff = u128::from(epoch.saturating_sub(1)) * u128::from(self.params.slots_per_epoch);
        let mut dist: BTreeMap<Hash, u64> = BTreeMap::new();
        for (slot, p, s) in &self.stake_log {
            if slot.is_none_or(|t| u128::from(t) < cutoff) {
                dist.insert(*p, *s);
            }
        }
        // The log is in order and every entry's total was checked (#292),
        // so any cutoff selects a prefix whose sum fits in u64.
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
    /// equal-length ties by leader output (SPEC §8a). Changes nothing
    /// (issue #331): the body is unauthenticated — only the pool and its
    /// commitment are checked before the proof — so resolving the epoch
    /// nonce through `nonce_for` let a crafted future-epoch header
    /// finalise epochs and clear the accumulator on a live ledger even
    /// when its proof then failed.
    pub fn leader_output(&self, b: &HeaderBody) -> Option<Hash> {
        let epoch = self.params.epoch_of(b.slot);
        let index = self.params.slot_in_epoch(b.slot);
        if self.past_commitment_horizon(epoch) {
            return None;
        }
        let commitment = *self.pools.get(&b.pool_id)?.commitments.get(&epoch)?;
        let nonce = self.nonce_at(epoch)?;
        ivrf::verify(
            &commitment,
            self.params.slots_per_epoch,
            index,
            &nonce,
            &b.leader_proof,
        )
        .map(|out| out.leader)
    }

    /// A pool's live stake share, for reports only — consensus uses
    /// `is_leader_exact`. An unknown pool, and any pool while the
    /// live total is zero (issue #479: zero stake is registrable and
    /// `set_stake` can drain the total), reports 0.0, never NaN
    /// from 0.0 / 0.0.
    pub fn relative_stake(&self, pool: &Hash) -> f64 {
        if self.total_stake == 0 {
            return 0.0;
        }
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
            Some(s) => commitment_on_time(&self.params, s, target),
        };
        if !on_time {
            return Err(Error::LateCommitment { target, slot: now });
        }
        if let Some(s) = now {
            if target
                > self
                    .params
                    .epoch_of(s)
                    .saturating_add(COMMITMENT_HORIZON_EPOCHS)
            {
                return Err(Error::EarlyCommitment { target, slot: s });
            }
        }
        let p = self.pool_mut(pool).ok_or(Error::UnknownPool)?;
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
    /// A pending certificate whose activation slot `now` has reached is
    /// made current first, and the new one queues behind it (issue #286):
    /// promotion is otherwise lazy — a header from the pool runs it — so
    /// without this a pool that forged nothing in between lost the due
    /// certificate outright and the old one stayed current for another
    /// full delay. Only a pending certificate that never took effect is
    /// replaced. Genesis (`None`) has no slot to be due at and is current
    /// at once, as above.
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
        let p = self.pool_mut(pool).ok_or(Error::UnknownPool)?;
        let def = scheme::lookup(oc.scheme_id).ok_or(Error::UnknownScheme(oc.scheme_id))?;
        if def.classical != oc.classical_vk.is_some() {
            return Err(Error::CredentialMismatch);
        }
        // Issue #427: presence is not a key. An undecodable or weak
        // Ed25519 point can never pass the strict header verifier, so
        // refuse it before the counter, a pending promotion, or an
        // activation slot is consumed.
        if oc
            .classical_vk
            .as_ref()
            .is_some_and(|vk| !classical_vk_decodes_nonweak(vk))
        {
            return Err(Error::BadOpCert);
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
                // Checked before promotion (issue #296), so a refused
                // registration promotes and queues nothing.
                let activation = slot
                    .checked_add(delay)
                    .ok_or(Error::OpCertActivationOverflow)?;
                promote_due(p, oc.scheme_id, slot);
                p.pending_opcerts.insert(oc.scheme_id, (oc, activation));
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
        let p = self.pool_mut(pool).ok_or(Error::UnknownPool)?;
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

    /// True if `pool`'s iVRF commitment for `epoch` is registered on
    /// this branch. A pool leads with its local key whether or not the
    /// commitment landed (issue #361); only this says a header for
    /// the epoch can be valid here.
    pub fn has_commitment(&self, pool: &Hash, epoch: u64) -> bool {
        self.pools
            .get(pool)
            .is_some_and(|p| p.commitments.contains_key(&epoch))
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
        // Look first: most headers promote nothing, and taking the pool
        // mutably would copy a shared one.
        let due = self.pools.get(pool).is_some_and(|p| {
            matches!(
                p.pending_opcerts.get(&scheme_id),
                Some((_, activation)) if slot >= *activation
            )
        });
        if due {
            promote_due(self.pool_mut(pool).unwrap(), scheme_id, slot);
        }
    }

    /// A pool to change, copied first if another ledger shares it.
    fn pool_mut(&mut self, pool: &Hash) -> Option<&mut Pool> {
        self.pools.get_mut(pool).map(Arc::make_mut)
    }

    pub fn tip(&self) -> Option<(Hash, u64, u64)> {
        self.tip
    }

    /// Whether `epoch` is more than `COMMITMENT_HORIZON_EPOCHS` past
    /// this ledger's current epoch — the one bound `apply`
    /// (`TooFarAhead`), `leader_output`, and the forger's preflight
    /// (issue #409) share, so no copy of it can drift. Saturating, as
    /// the copies it replaces were: a current epoch near `u64::MAX`
    /// has no epoch past its horizon, never a wrapped one. A
    /// commitment's own horizon is measured from the slot it lands
    /// in, and pre-verification's from the epoch its run has reached,
    /// so those two stay where they are.
    pub(crate) fn past_commitment_horizon(&self, epoch: u64) -> bool {
        epoch > self.epoch.saturating_add(COMMITMENT_HORIZON_EPOCHS)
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

    /// The nonce `nonce_for(epoch)` would return on this state, computed
    /// without moving it (issue #331): a finalised epoch reads the map,
    /// the next epoch folds the live accumulator, and every epoch after
    /// that folds the accumulator `nonce_for` would have cleared, with
    /// an already-finalised entry winning over the fold exactly as its
    /// `or_insert` does. `None` only for a missing finalised nonce,
    /// which the public API cannot build — the fields are private, and
    /// `Ledger::new` plus `nonce_for` keep every epoch up to the current
    /// one in the map — where `nonce_for`'s indexing would panic. The
    /// caller bounds `epoch` (the commitment horizon), so the fold is a
    /// few hashes, never a loop whose length an attacker chooses.
    fn nonce_at(&self, epoch: u64) -> Option<Hash> {
        if epoch <= self.epoch {
            return self.nonces.get(&epoch).copied();
        }
        let mut current = self.epoch;
        let mut nonce = *self.nonces.get(&current)?;
        let mut acc = self.acc;
        while current < epoch {
            let next = h("tesseract/nonce/epoch", &[&nonce, &acc]);
            current += 1;
            nonce = self.nonces.get(&current).copied().unwrap_or(next);
            acc = [0; 32];
        }
        Some(nonce)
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

    /// Run `f` on a clone and keep the clone only if it succeeds, so a
    /// failure leaves this ledger exactly as it was. The in-place apply
    /// paths below move state before every check has passed — a header
    /// resolves its epoch nonce (finalising epochs, clearing the
    /// accumulator) and promotes a due operational certificate before
    /// its leader proof is checked, and a block's header lands before
    /// its registrations are validated — so the public paths go through
    /// here rather than unwinding each mutation by hand. The clone
    /// shares every pool (`Arc`, copy-on-write) but copies the pool map,
    /// the nonces and the stake log, so each public apply pays that once
    /// per header or block.
    pub(crate) fn atomically<T>(
        &mut self,
        f: impl FnOnce(&mut Ledger) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut next = self.clone();
        let out = f(&mut next)?;
        *self = next;
        Ok(out)
    }

    /// Validate a full block and apply it: the header first, then the
    /// registrations its body carries, in order, timed from the block's
    /// slot. A registration that fails validation (a late commitment, a
    /// bad operational certificate) invalidates the whole block, so a
    /// registration is never half-applied: on any error this ledger is
    /// unchanged, header included. Registrations take effect only
    /// from the next block on this branch: the carrying block itself is
    /// validated against the state without them.
    pub fn apply_block(&mut self, block: &Block) -> Result<(), Error> {
        self.atomically(|s| s.apply_block_in_place(block))
    }

    /// `apply_block` without the atomicity: on error the ledger may be
    /// half-moved (header applied, registrations partly in). Scratch
    /// states only — `chain::ChainStore` applies to a clone of the
    /// parent state and drops it on error, so it needs no second clone.
    pub(crate) fn apply_block_in_place(&mut self, block: &Block) -> Result<(), Error> {
        self.apply_block_inner(block, None).map(|_| ())
    }

    fn apply_block_inner(
        &mut self,
        block: &Block,
        cache: Option<&VerifyCache>,
    ) -> Result<bool, Error> {
        if block.header.body.body_hash != block.body_hash() {
            return Err(Error::WrongBodyHash);
        }
        let hit = self.apply_inner(&block.header, cache)?;
        self.apply_registrations(block)?;
        Ok(hit)
    }

    fn apply_registrations(&mut self, block: &Block) -> Result<(), Error> {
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

    /// Validate `header` against the current tip and apply it. On any
    /// error this ledger is unchanged: a rejected header finalises no
    /// epoch nonce and promotes no operational certificate.
    pub fn apply(&mut self, header: &Header) -> Result<(), Error> {
        self.atomically(|s| s.apply_in_place(header))
    }

    /// `apply` without the atomicity: on error the ledger may be
    /// half-moved (epoch nonces finalised, a certificate promoted).
    /// Scratch states only, as `apply_block_in_place`.
    pub(crate) fn apply_in_place(&mut self, header: &Header) -> Result<(), Error> {
        self.apply_inner(header, None).map(|_| ())
    }

    /// `apply`, reusing the leader-proof and signature checks that
    /// `preverify` already ran on exactly the inputs this state gives the
    /// header. Accepts and rejects exactly the headers `apply` does, with
    /// the same errors, and leaves the ledger unchanged on error.
    /// Returns whether the cache was used.
    pub fn apply_with(&mut self, header: &Header, cache: &VerifyCache) -> Result<bool, Error> {
        self.atomically(|s| s.apply_inner(header, Some(cache)))
    }

    /// `apply_block`, with the header checked as by `apply_with`.
    /// Unchanged on error, as `apply_block`.
    pub fn apply_block_with(&mut self, block: &Block, cache: &VerifyCache) -> Result<bool, Error> {
        self.atomically(|s| s.apply_block_inner(block, Some(cache)))
    }

    /// Apply a run of blocks that extend this state in order, as a
    /// syncing node does: the expensive checks of every header run first
    /// on `threads` threads (`preverify`), then each block is applied in
    /// order. On success returns how many headers reused a parallel
    /// check; on failure, the index of the first failing block and its
    /// error, with exactly the blocks before it applied — nothing of
    /// the failing block survives.
    pub fn apply_blocks(
        &mut self,
        blocks: &[Block],
        threads: usize,
    ) -> Result<usize, (usize, Error)> {
        let cache = self.preverify_blocks(blocks, threads);
        let mut hits = 0;
        for (i, b) in blocks.iter().enumerate() {
            if self.apply_block_with(b, &cache).map_err(|e| (i, e))? {
                hits += 1;
            }
        }
        Ok(hits)
    }

    fn apply_inner(&mut self, header: &Header, cache: Option<&VerifyCache>) -> Result<bool, Error> {
        let b = &header.body;
        let header_hash = header.hash();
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
        // Rule 7.1 bounds how far ahead a commitment reaches, so a header
        // further ahead than that cannot be valid; refusing it here keeps
        // `nonce_for` below to a few hashes.
        if self.past_commitment_horizon(epoch) {
            return Err(Error::TooFarAhead {
                epoch,
                current: self.epoch,
            });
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
        let slots_per_epoch = self.params.slots_per_epoch;
        let kes_period = self.params.kes_period_of(b.slot);
        let max_kes = self.params.max_kes_periods;
        // An anchored signature is checked against the anchor registered on
        // this branch for the signing key and period (SPEC §7b).
        let anchor = match &header.kes_sig {
            Some(KesSig::Slot(_)) => {
                let rel = kes_period
                    .and_then(|p| p.checked_sub(oc.start_period))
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
                    .and_then(|p| p.checked_sub(oc.start_period))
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
        // A parallel pre-check of exactly these inputs, if one passed.
        let cached = cache.and_then(|c| {
            // Issue #323: a scheme with no KES signature has no KES
            // period to be in range of; demanding one silently kept
            // every classical header past the lifetime out of the cache.
            let rel = match def.kes {
                None => None,
                Some(_) => Some(
                    kes_period
                        .and_then(|p| p.checked_sub(oc.start_period))
                        .filter(|&r| r < max_kes)?,
                ),
            };
            let inputs = CryptoInputs {
                header,
                commitment,
                slots_per_epoch,
                index,
                nonce,
                kes: def.kes,
                oc: &oc,
                rel,
                offset: rel.map(|_| self.params.slot_in_kes_period(b.slot)),
                anchor: anchor.as_ref(),
            };
            c.entries.get(&inputs.key(&self.params))
        });
        let out = match cached {
            Some(v) => v.out,
            None => ivrf::verify(&commitment, slots_per_epoch, index, &nonce, &b.leader_proof)
                .ok_or(Error::BadLeaderProof)?,
        };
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
            if cached.is_none() && !verify_classical(&vk, &signed, sig) {
                return Err(Error::BadClassicalSignature);
            }
        }
        if let Some(sig) = &header.kes_sig {
            // Issue #261: a period past u32 is out of range, not period 0.
            let kes_period = kes_period.ok_or(Error::KesPeriodOutOfRange)?;
            let start = oc.start_period;
            if kes_period < start || kes_period - start >= max_kes {
                return Err(Error::KesPeriodOutOfRange);
            }
            let rel = kes_period - start;
            let offset = self.params.slot_in_kes_period(b.slot);
            self_anchor = match cached {
                Some(v) => v.self_anchor.clone(),
                None => verify_kes(
                    &self.params,
                    def.kes,
                    &oc.kes_pk,
                    anchor.as_ref(),
                    rel,
                    offset,
                    &signed,
                    sig,
                )
                .ok_or(Error::BadKesSignature)?,
            };
        }
        let hit = cached.is_some();

        // Rule 9: the cutover checkpoint. Checked here, in the one
        // header-validation path, so it binds every caller — the store,
        // a ledger applied to directly, the parallel sync path and the
        // WASM light client (the checkpoint rides in the encoded
        // genesis) alike. It used to live only in `ChainStore`, so every
        // other path accepted a chain through the wrong block at the
        // checkpoint height. Last, after the cryptography, so a header
        // that fails an earlier rule still reports that rule; block
        // numbers are sequential, so no chain reaches past the height
        // without this header being checked.
        if let Some((cp_no, cp)) = self.params.checkpoint {
            if b.block_no == cp_no
                && checkpoint_value(&header_hash, &self.params.era_schedule) != cp
            {
                return Err(Error::CheckpointMismatch);
            }
        }

        // All checks passed: update state. A self-anchoring header
        // registers the anchor it proved, so the pool's later headers in
        // the period on this branch use the short form.
        if let Some(a) = self_anchor {
            let kes_pk = oc.kes_pk;
            if let Some(p) = self.pool_mut(&b.pool_id) {
                p.anchors.insert((kes_pk, a.period), a);
            }
        }
        if index < cutoff {
            self.acc = h("tesseract/nonce/acc", &[&self.acc, &out.nonce]);
        }
        self.tip = Some((header_hash, b.block_no, b.slot));
        Ok(hit)
    }
}

/// Value of the cutover checkpoint for a block: binds the block hash to the
/// era schedule, so nodes that disagree about either can't agree on it.
pub fn checkpoint_value(block_hash: &Hash, schedule: &scheme::EraSchedule) -> Hash {
    h("tesseract/checkpoint", &[block_hash, &schedule.hash()])
}

/// The results of one header's leader-proof and signature checks, which
/// are most of the cost of validating it (§7c).
#[derive(Clone, Debug)]
struct Verified {
    out: ivrf::IvrfOutput,
    self_anchor: Option<PeriodAnchor>,
}

/// Leader-proof and signature checks that `Ledger::preverify` ran ahead of
/// time and that passed, each stored under a digest of every input the
/// checks read (`CryptoInputs::key`). Only `preverify` creates entries, so
/// a cache can make `apply_with` skip a check only where that exact check,
/// on those exact inputs, has already passed.
#[derive(Clone, Debug, Default)]
pub struct VerifyCache {
    entries: HashMap<Hash, Verified>,
}

impl VerifyCache {
    /// Number of headers whose checks passed ahead of time.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Everything the leader-proof and signature checks of one header read.
/// The header itself is covered by [`exact_header`], not its hash: the
/// wire encoding the hash commits to is not injective for in-memory
/// public-field headers (issue #308).
struct CryptoInputs<'a> {
    header: &'a Header,
    commitment: Hash,
    /// The declared epoch the leader proof is checked against
    /// (issue #465), bound into the cache key in place of the bare
    /// Merkle depth: strictly more identifying, since epochs that
    /// share a depth no longer share a key.
    slots_per_epoch: u64,
    index: u64,
    nonce: Hash,
    kes: Option<KesScheme>,
    oc: &'a OpCert,
    /// Relative KES period, `None` for a scheme that carries no KES
    /// signature (issue #323).
    rel: Option<u32>,
    /// Slot within that period, `None` exactly when `rel` is: a
    /// classical header has no KES offset, and computing one anyway
    /// panicked on modulo by zero at a hand-built zero period length
    /// where uncached `apply` accepted the header.
    offset: Option<u64>,
    anchor: Option<&'a PeriodAnchor>,
}

/// Lossless, length-framed form of every header field, for the preverify
/// cache key only — never wire bytes (issue #308). `Header::encode` is
/// the compact wire form the strict decoder canonicalises, but it is not
/// injective over in-memory public-field headers: a hash-KES offset is
/// written `as u32`, ML-DSA `vk`/`sig` carry no lengths, and path counts
/// are one byte. Keying the cache by the header hash therefore let an
/// encoding alias — a different header `apply` refuses — reuse a passed
/// check. Here every count and variable-length field is `u64`-framed and
/// the offset keeps all 64 bits, so distinct headers frame distinctly
/// in every signature variant.
fn exact_header(header: &Header) -> Vec<u8> {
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
    let b = &header.body;
    let mut out = Vec::new();
    out.push(b.scheme_id);
    out.extend_from_slice(&b.block_no.to_le_bytes());
    out.extend_from_slice(&b.slot.to_le_bytes());
    out.extend_from_slice(&b.prev);
    out.extend_from_slice(&b.body_hash);
    out.extend_from_slice(&b.pool_id);
    out.extend_from_slice(&b.leader_proof.value);
    nodes(&mut out, &b.leader_proof.path);
    out.extend_from_slice(&b.opcert_counter.to_le_bytes());
    match &header.kes_sig {
        None => out.push(0),
        Some(KesSig::MlDsa(s)) => {
            out.push(1);
            out.extend_from_slice(&s.period.to_le_bytes());
            framed(&mut out, &s.vk);
            framed(&mut out, &s.sig);
            nodes(&mut out, &s.path);
        }
        Some(KesSig::Hash(s)) => {
            out.push(2);
            out.extend_from_slice(&s.period.to_le_bytes());
            out.extend_from_slice(&s.offset.to_le_bytes());
            out.extend_from_slice(&s.pub_seed);
            nodes(&mut out, &s.wots);
            nodes(&mut out, &s.bottom_path);
            nodes(&mut out, &s.top_wots);
            nodes(&mut out, &s.top_path);
        }
        Some(KesSig::Slot(s)) => {
            out.push(3);
            nodes(&mut out, &s.wots);
            nodes(&mut out, &s.bottom_path);
        }
    }
    match &header.classical_sig {
        None => out.push(0),
        Some(s) => {
            out.push(1);
            out.extend_from_slice(s);
        }
    }
    out
}

impl CryptoInputs<'_> {
    fn key(&self, params: &Params) -> Hash {
        // A short-form header's check reads three fields of its anchor
        // (`hashkes::verify_slot`); the rest was checked at registration.
        let mut anchor = Vec::new();
        if let Some(a) = self.anchor {
            anchor.push(1);
            anchor.extend_from_slice(&a.period.to_le_bytes());
            anchor.extend_from_slice(&a.pub_seed);
            anchor.extend_from_slice(&a.bottom_root);
        }
        let kes = match self.kes {
            None => 0u8,
            Some(KesScheme::MlDsa44) => 1,
            Some(KesScheme::HashWots) => 2,
            Some(KesScheme::HashAnchored) => 3,
        };
        let rel = match self.rel {
            Some(r) => [&[1u8][..], &r.to_le_bytes()[..]].concat(),
            None => vec![0],
        };
        let offset = match self.offset {
            Some(o) => [&[1u8][..], &o.to_le_bytes()[..]].concat(),
            None => vec![0],
        };
        let vk = match &self.oc.classical_vk {
            Some(vk) => [&[1u8][..], &vk[..]].concat(),
            None => vec![0],
        };
        h(
            "tesseract/preverify",
            &[
                &exact_header(self.header),
                &self.commitment,
                &self.slots_per_epoch.to_le_bytes(),
                &self.index.to_le_bytes(),
                &self.nonce,
                &[kes],
                &vk,
                &self.oc.kes_pk,
                &rel,
                &offset,
                &params.max_kes_periods.to_le_bytes(),
                &params.slots_per_kes_period.to_le_bytes(),
                &anchor,
            ],
        )
    }

    /// Run the checks `apply` runs on these inputs, in the same order.
    fn check(&self, params: &Params) -> Option<Verified> {
        let b = &self.header.body;
        let out = ivrf::verify(
            &self.commitment,
            self.slots_per_epoch,
            self.index,
            &self.nonce,
            &b.leader_proof,
        )?;
        let signed = b.signed_bytes();
        if let Some(sig) = &self.header.classical_sig {
            if !verify_classical(&self.oc.classical_vk?, &signed, sig) {
                return None;
            }
        }
        let self_anchor = match &self.header.kes_sig {
            Some(sig) => verify_kes(
                params,
                self.kes,
                &self.oc.kes_pk,
                self.anchor,
                self.rel?,
                self.offset?,
                &signed,
                sig,
            )?,
            None => None,
        };
        Some(Verified { out, self_anchor })
    }
}

fn verify_classical(vk: &[u8; 32], signed: &[u8], sig: &[u8; 64]) -> bool {
    VerifyingKey::from_bytes(vk)
        .map(|vk| {
            vk.verify_strict(signed, &Signature::from_bytes(sig))
                .is_ok()
        })
        .unwrap_or(false)
}

/// Check a header's KES signature: `None` if it fails, else the anchor a
/// self-anchoring header proves (SPEC §7b), if it is one.
#[allow(clippy::too_many_arguments)]
fn verify_kes(
    params: &Params,
    scheme: Option<KesScheme>,
    kes_pk: &Hash,
    anchor: Option<&PeriodAnchor>,
    rel: u32,
    offset: u64,
    signed: &[u8],
    sig: &KesSig,
) -> Option<Option<PeriodAnchor>> {
    match (sig, anchor) {
        (KesSig::Slot(s), Some(a)) => {
            kes::verify_anchored(params, a, rel, offset, signed, s).then_some(None)
        }
        (KesSig::Hash(s), None) if scheme == Some(KesScheme::HashAnchored) => {
            kes::verify_self_anchored(params, kes_pk, rel, offset, signed, s).map(Some)
        }
        _ => kes::verify_any(params, kes_pk, rel, offset, signed, sig).then_some(None),
    }
}

/// What `preverify` assumes about the state each header of a run will be
/// applied to: the starting state, plus the commitments and anchors the
/// run's own blocks register and the nonces its own headers produce. Only
/// a guess: a wrong guess yields a key `apply_with` never computes.
struct Speculation<'a> {
    commitments: HashMap<(Hash, u64), Hash>,
    anchors: HashMap<(Hash, u32), &'a PeriodAnchor>,
    self_anchors: HashMap<(Hash, u32), PeriodAnchor>,
}

impl Ledger {
    /// Run the leader-proof and signature checks of `headers` ahead of
    /// time, on `threads` threads (§7c). Each header is checked against
    /// the inputs this state, followed in order by the headers before it,
    /// would give it: its pool's commitment and certificate, its epoch's
    /// nonce (from the headers' own leader outputs) and its period anchor
    /// (including anchors that earlier headers in the run prove). Headers
    /// whose checks fail, or whose inputs cannot be worked out ahead, get
    /// no entry and are checked again in order. Changes nothing.
    pub fn preverify(&self, headers: &[&Header], threads: usize) -> VerifyCache {
        self.preverify_run(headers, &[], threads)
    }

    /// `preverify` for whole blocks: also counts on the commitments and
    /// anchors the blocks' bodies register.
    pub fn preverify_blocks(&self, blocks: &[Block], threads: usize) -> VerifyCache {
        let headers: Vec<&Header> = blocks.iter().map(|b| &b.header).collect();
        let regs: Vec<&Registration> = blocks.iter().flat_map(|b| &b.registrations).collect();
        self.preverify_run(&headers, &regs, threads)
    }

    fn preverify_run(
        &self,
        headers: &[&Header],
        regs: &[&Registration],
        threads: usize,
    ) -> VerifyCache {
        let p = &self.params;
        let mut spec = Speculation {
            commitments: HashMap::new(),
            anchors: HashMap::new(),
            self_anchors: HashMap::new(),
        };
        for r in regs {
            match r {
                Registration::Commitment {
                    pool,
                    epoch,
                    commitment,
                } => {
                    spec.commitments
                        .entry((*pool, *epoch))
                        .or_insert(*commitment);
                }
                Registration::Anchor { pool, anchor } => {
                    spec.anchors.entry((*pool, anchor.period)).or_insert(anchor);
                }
                Registration::OpCert { .. } => {}
            }
        }
        let mut entries: HashMap<Hash, Verified> = HashMap::new();
        // Nonce bookkeeping, as `nonce_for` and `apply` would do it.
        let mut epoch = self.epoch;
        let mut acc = self.acc;
        let mut nonce = self.nonces[&self.epoch];
        let mut i = 0;
        while i < headers.len() {
            let e = p.epoch_of(headers[i].body.slot);
            let mut j = i;
            while j < headers.len() && p.epoch_of(headers[j].body.slot) == e {
                j += 1;
            }
            let group = &headers[i..j];
            i = j;
            let nonce_e = if e < self.epoch {
                self.nonces.get(&e).copied()
            } else {
                if epoch > e {
                    break; // headers out of order: stop guessing
                }
                if e > epoch.saturating_add(COMMITMENT_HORIZON_EPOCHS) {
                    break; // `apply` refuses it (TooFarAhead): stop guessing
                }
                while epoch < e {
                    nonce = h("tesseract/nonce/epoch", &[&nonce, &acc]);
                    acc = [0; 32];
                    epoch += 1;
                }
                Some(nonce)
            };
            let Some(nonce_e) = nonce_e else { continue };
            // Pass 1: every header of the epoch; pass 2: the short-form
            // headers whose anchor only a self-anchoring header of pass 1
            // proved.
            let mut results = self.precheck_all(group, nonce_e, &spec, threads);
            for (hd, r) in group.iter().zip(&results) {
                if let Some((
                    _,
                    Verified {
                        self_anchor: Some(a),
                        ..
                    },
                )) = r
                {
                    spec.self_anchors
                        .entry((hd.body.pool_id, a.period))
                        .or_insert_with(|| a.clone());
                }
            }
            let missed: Vec<usize> = (0..group.len())
                .filter(|&k| {
                    results[k].is_none() && matches!(group[k].kes_sig, Some(KesSig::Slot(_)))
                })
                .collect();
            if !missed.is_empty() {
                let again: Vec<&Header> = missed.iter().map(|&k| group[k]).collect();
                let redo = self.precheck_all(&again, nonce_e, &spec, threads);
                for (k, r) in missed.into_iter().zip(redo) {
                    results[k] = r;
                }
            }
            // Fold this epoch's leader outputs into the accumulator, in
            // order, as `apply` will; stop guessing later nonces at the
            // first contributing header without a passed check.
            let mut complete = true;
            for (hd, r) in group.iter().zip(&results) {
                if e >= self.epoch && p.slot_in_epoch(hd.body.slot) < p.nonce_cutoff {
                    match r {
                        Some((_, v)) => acc = h("tesseract/nonce/acc", &[&acc, &v.out.nonce]),
                        None => complete = false,
                    }
                }
            }
            entries.extend(results.into_iter().flatten());
            if !complete {
                break;
            }
        }
        VerifyCache { entries }
    }

    /// Check `group` on `threads` threads: per header, in order, its
    /// entry if its inputs can be worked out and its checks pass.
    fn precheck_all(
        &self,
        group: &[&Header],
        nonce: Hash,
        spec: &Speculation,
        threads: usize,
    ) -> Vec<Option<(Hash, Verified)>> {
        let one = |hd: &&Header| {
            let inp = self.inputs_for(hd, nonce, spec)?;
            let v = inp.check(&self.params)?;
            Some((inp.key(&self.params), v))
        };
        let mut parts = partition(group, threads).into_iter();
        // The calling thread checks the first part itself.
        let first = parts.next().unwrap_or(&[]);
        std::thread::scope(|scope| {
            let workers: Vec<_> = parts
                .map(|part| scope.spawn(move || part.iter().map(one).collect::<Vec<_>>()))
                .collect();
            let mut out: Vec<_> = first.iter().map(one).collect();
            for w in workers {
                out.extend(w.join().expect("preverify worker panicked"));
            }
            out
        })
    }

    /// The inputs `apply` would give `header` if the run so far went as
    /// `spec` guesses, or `None` if they cannot be worked out.
    fn inputs_for<'a>(
        &'a self,
        header: &'a Header,
        nonce: Hash,
        spec: &'a Speculation,
    ) -> Option<CryptoInputs<'a>> {
        let b = &header.body;
        let p = &self.params;
        let epoch = p.epoch_of(b.slot);
        if b.scheme_id != p.scheme_id_at(b.slot) {
            return None;
        }
        let def = scheme::lookup(b.scheme_id)?;
        let pool = self.pools.get(&b.pool_id)?;
        let commitment = match pool.commitments.get(&epoch) {
            Some(c) => *c,
            None => *spec.commitments.get(&(b.pool_id, epoch))?,
        };
        // The certificate `apply` would promote at this slot, if any.
        let oc = match pool.pending_opcerts.get(&b.scheme_id) {
            Some((oc, activation)) if b.slot >= *activation => oc,
            _ => pool.opcerts.get(&b.scheme_id)?,
        };
        let rel = match def.kes {
            None => None,
            Some(_) => Some(
                p.kes_period_of(b.slot)?
                    .checked_sub(oc.start_period)
                    .filter(|&r| r < p.max_kes_periods)?,
            ),
        };
        let anchor = match &header.kes_sig {
            Some(KesSig::Slot(_)) => Some(
                pool.anchors
                    .get(&(oc.kes_pk, rel?))
                    .or_else(|| spec.anchors.get(&(b.pool_id, rel?)).copied())
                    .or_else(|| spec.self_anchors.get(&(b.pool_id, rel?)))?,
            ),
            _ => None,
        };
        Some(CryptoInputs {
            header,
            commitment,
            slots_per_epoch: p.slots_per_epoch,
            index: p.slot_in_epoch(b.slot),
            nonce,
            kes: def.kes,
            oc,
            rel,
            offset: rel.map(|_| p.slot_in_kes_period(b.slot)),
            anchor,
        })
    }
}

/// Split `items` into exactly `min(max(threads, 1), items.len())` non-empty,
/// contiguous parts differing in size by at most one (no parts for an
/// empty input). Plain `chunks(ceil(len / threads))` quietly uses fewer
/// threads than asked for — 5 headers on 4 threads made 3 parts — so a
/// bench could publish a thread count that never ran (issue #257).
fn partition<T>(items: &[T], threads: usize) -> Vec<&[T]> {
    let parts = threads.max(1).min(items.len());
    if parts == 0 {
        return Vec::new();
    }
    let (base, extra) = (items.len() / parts, items.len() % parts);
    let mut out = Vec::with_capacity(parts);
    let mut rest = items;
    for i in 0..parts {
        let n = base + usize::from(i < extra);
        let (part, tail) = rest.split_at(n);
        out.push(part);
        rest = tail;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clones_share_pools_until_one_changes() {
        // Copy-on-write: a clone shares every pool, a change copies only
        // the pool it touches, and it never shows on the other ledger.
        let mut a = Ledger::new(crate::params::Params::small(), [0; 32]);
        let p = a.register_pool(vec![1; 32], 10, None).unwrap();
        let q = a.register_pool(vec![2; 32], 10, None).unwrap();
        let mut b = a.clone();
        assert!(Arc::ptr_eq(&a.pools[&p], &b.pools[&p]));
        b.register_commitment(&p, 1, [7; 32], None).unwrap();
        assert!(!Arc::ptr_eq(&a.pools[&p], &b.pools[&p]));
        assert!(Arc::ptr_eq(&a.pools[&q], &b.pools[&q]));
        assert_eq!(b.pools[&p].commitments.get(&1), Some(&[7; 32]));
        assert_eq!(a.pools[&p].commitments.get(&1), None);
        // The other way round, and with no copy when nothing changes.
        a.register_commitment(&p, 1, [8; 32], None).unwrap();
        assert_eq!(a.pools[&p].commitments.get(&1), Some(&[8; 32]));
        assert_eq!(b.pools[&p].commitments.get(&1), Some(&[7; 32]));
        let c = b.clone();
        b.promote_opcert(&q, 0, 1_000_000);
        assert!(Arc::ptr_eq(&b.pools[&q], &c.pools[&q]));
    }

    #[test]
    fn partition_uses_exactly_the_threads_that_can_run() {
        // Issue #257: the old chunks(ceil(len/threads)) made 3 parts for
        // 5/4 and 5 for 10/6, while benches printed the requested count.
        for len in 0..=64usize {
            let items: Vec<usize> = (0..len).collect();
            for threads in [0, 1, 2, 3, 4, 6, 8, 64, 65, 1_000_000] {
                let parts = partition(&items, threads);
                assert_eq!(parts.len(), threads.max(1).min(len), "{len}/{threads}");
                assert!(parts.iter().all(|p| !p.is_empty()), "{len}/{threads}");
                let joined: Vec<usize> = parts.concat();
                assert_eq!(joined, items, "{len}/{threads}");
                if let (Some(a), Some(b)) = (
                    parts.iter().map(|p| p.len()).max(),
                    parts.iter().map(|p| p.len()).min(),
                ) {
                    assert!(a - b <= 1, "{len}/{threads}");
                }
            }
        }
    }
}
