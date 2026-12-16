//! Block production: what a stake pool runs.

use std::collections::BTreeMap;
use std::sync::Arc;
use zeroize::{Zeroize, ZeroizeOnDrop};

use ed25519_dalek::{Signer as _, SigningKey};

use crate::anchor::{EnrolledKey, HighWater, SignerMonotonicAnchor};
use crate::block::{
    body_hash, encode_body, Block, ColdKey, Header, HeaderBody, OpCert, Registration,
};
use crate::checkpoint::{CheckpointRecord, CheckpointStore};
use crate::genesis::GenesisPool;
use crate::hash::{h, Hash};
use crate::hashkes::HashKesState;
use crate::ivrf::{IvrfKey, IvrfOutput};
use crate::kes::{KesKey, KesScheme};
use crate::ledger::{Error, Ledger, COMMITMENT_HORIZON_EPOCHS};
use crate::merkle::depth;
use crate::params::Params;
use crate::scheme;

/// Everything a pool keeps in memory to forge. Its secrets erase themselves
/// on drop: the cold key (fips205 zeroizes its private key), the KES key,
/// the Ed25519 key (ed25519-dalek zeroizes), each epoch's iVRF key, and the
/// iVRF master, zeroed here. Replacing the KES key in [`Forger::rotate_kes`]
/// drops, and so zeroes, the old one.
pub struct Forger {
    pub cold: ColdKey,
    ivrf_master: Hash,
    ivrf_keys: BTreeMap<u64, IvrfKey>,
    kes: KesKey,
    /// Classical Ed25519 hot key, used in the classical and hybrid eras.
    /// (Cardano's classical hot key is a Sum6 KES over Ed25519; plain Ed25519
    /// stands in for it here.)
    classical: SigningKey,
    /// One operational certificate per header scheme id in the era schedule.
    opcerts: BTreeMap<u8, OpCert>,
    counter: u64,
    start_period: u32,
    max_kes_periods: u32,
    slots_per_kes_period: u64,
    scheme: KesScheme,
    /// Durable checkpoint store for the hash KES signing progress (SPEC §12).
    /// `None` (the default from [`Forger::new`]) keeps the no-reuse guard in
    /// memory only; a forger built with [`Forger::restored`] persists the
    /// checkpoint before releasing every signature.
    store: Option<CheckpointStore>,
    /// Signer-scoped external monotonic anchor for the hash KES
    /// (SPEC §12, issues #219, #233), outside the restorable image. `None` keeps only the
    /// local checkpoint's crash/restart guarantee; a forger built
    /// with [`Forger::restored_with_anchor`] reserves every signing
    /// position on the anchor before creating the signature, and
    /// releases nothing when the anchor refuses or is unavailable.
    anchor: Option<Arc<dyn SignerMonotonicAnchor>>,
    /// Every KES public key this forger has held, in adoption order: the
    /// initial key and each key a rotation adopted. A rotation seed that
    /// regenerates one of them is refused (issue #224) — a fresh
    /// checkpoint around an old key would otherwise re-open one-time
    /// leaves already released. With a checkpoint store the history is
    /// persisted with every state (issue #233), so it survives restart;
    /// with an anchor the external signer's history is authoritative and
    /// this is its local copy. Only a storeless forger keeps it in memory
    /// alone.
    held_kes_keys: Vec<Hash>,
}

impl Drop for Forger {
    fn drop(&mut self) {
        self.ivrf_master.zeroize();
    }
}

impl ZeroizeOnDrop for Forger {}

impl Forger {
    /// Build a pool's keys from one secret seed (a real pool would draw each
    /// from the OS RNG and keep the cold key offline).
    pub fn new(seed: &Hash, params: &Params) -> Self {
        let cold = ColdKey::from_seed(&h("tesseract/forger/cold", &[seed]));
        let (scheme, max_kes_periods, slots_per_kes_period) = (
            params.kes_scheme(),
            params.max_kes_periods,
            params.slots_per_kes_period,
        );
        let kes = KesKey::generate(
            scheme,
            &Self::kes_seed(seed),
            max_kes_periods,
            slots_per_kes_period,
        );
        let classical = SigningKey::from_bytes(&h("tesseract/forger/ed25519", &[seed]));
        let opcerts = issue_all(&cold, params, &classical, &kes, 0, 0);
        let held_kes_keys = vec![kes.public_key()];
        Forger {
            cold,
            ivrf_master: h("tesseract/forger/ivrf", &[seed]),
            ivrf_keys: BTreeMap::new(),
            kes,
            classical,
            opcerts,
            counter: 0,
            start_period: 0,
            max_kes_periods,
            slots_per_kes_period,
            scheme,
            store: None,
            anchor: None,
            held_kes_keys,
        }
    }

    /// The KES signing seed, derived once so [`Forger::new`] and
    /// [`Forger::restored`] always agree on which key a checkpoint describes.
    fn kes_seed(seed: &Hash) -> Hash {
        h("tesseract/forger/kes", &[seed])
    }

    /// Build a pool's keys from one secret seed and restore the hash KES
    /// signing progress from `store` (SPEC §12), so a restarted pool cannot
    /// re-sign a slot it already signed. From then on every signature this
    /// forger releases is persisted to `store` *before* the block carrying it
    /// is returned (`forge`), write-ahead: no signature is ever released
    /// without a durable checkpoint behind it.
    ///
    /// The persisted record binds the state to every KES public key the
    /// pool has held (issue #233). This entry point derives the pool's
    /// first KES key, so it is refused once a rotation is on record:
    /// restart a rotated pool with [`Forger::restored_with_kes_seed`],
    /// supplying the current key's seed (no secret is ever persisted).
    /// A checkpoint that cannot describe this pool's current key —
    /// corrupt, identity-less, out of range, or naming another key
    /// current — fails loudly; no checkpoint file yet starts fresh,
    /// exactly like [`Forger::new`]. Under the ML-DSA KES scheme there is
    /// nothing to checkpoint (per-period keys are not one-time keys), the
    /// store is never written, and any stored file is ignored.
    ///
    /// Local history closes ordinary restart only: the record rolls back
    /// with the image that holds it, so an image restore to before a
    /// rotation also restores ignorance of it. That is what the external
    /// anchor is for ([`Forger::restored_with_anchor`]).
    pub fn restored(
        seed: &Hash,
        params: &Params,
        store: CheckpointStore,
    ) -> Result<Self, std::io::Error> {
        Self::restored_unanchored(seed, None, params, store)
    }

    /// [`Forger::restored`] for a pool whose current KES key came from a
    /// rotation: `kes_seed` is that key's seed, supplied by the operator
    /// because the checkpoint record stores public keys only. Refused
    /// unless it derives the record's current key — an earlier key's seed
    /// cannot restart the pool, however fresh its local state would look.
    pub fn restored_with_kes_seed(
        seed: &Hash,
        kes_seed: &Hash,
        params: &Params,
        store: CheckpointStore,
    ) -> Result<Self, std::io::Error> {
        Self::restored_unanchored(seed, Some(kes_seed), params, store)
    }

    fn restored_unanchored(
        seed: &Hash,
        kes_seed: Option<&Hash>,
        params: &Params,
        store: CheckpointStore,
    ) -> Result<Self, std::io::Error> {
        let (mut f, record, actual) = Self::restored_local(seed, kes_seed, params, store)?;
        if let Some(r) = record {
            if r.held_keys.last() != Some(&f.kes.public_key()) {
                return Err(invalid(
                    "supplied KES seed does not derive the checkpoint's current key".into(),
                ));
            }
            f.restore_from(
                params,
                &actual,
                r.state,
                r.held_keys,
                r.counter,
                r.start_period,
            )?;
        }
        Ok(f)
    }

    /// The pool's keys, its local record if one exists, and the seed of
    /// the KES key the caller supplied (or the pool's first). No state is
    /// applied yet: the unanchored and anchored paths reconcile the
    /// record under different authorities.
    fn restored_local(
        seed: &Hash,
        kes_seed: Option<&Hash>,
        params: &Params,
        store: CheckpointStore,
    ) -> Result<(Self, Option<CheckpointRecord>, Hash), std::io::Error> {
        let mut f = Forger::new(seed, params);
        let actual = kes_seed.copied().unwrap_or_else(|| Self::kes_seed(seed));
        if actual != Self::kes_seed(seed) {
            f.kes = KesKey::generate(
                f.scheme,
                &actual,
                params.max_kes_periods,
                params.slots_per_kes_period,
            );
            f.held_kes_keys = vec![f.kes.public_key()];
            f.opcerts = issue_all(&f.cold, params, &f.classical, &f.kes, 0, 0);
        }
        f.store = Some(store.clone());
        let record = if params.kes_scheme().is_hash() {
            store.load_record()?
        } else {
            None
        };
        Ok((f, record, actual))
    }

    fn restore_from(
        &mut self,
        params: &Params,
        kes_seed: &Hash,
        state: HashKesState,
        held_keys: Vec<Hash>,
        counter: u64,
        start_period: u32,
    ) -> Result<(), std::io::Error> {
        self.kes = KesKey::restore_hash(
            kes_seed,
            params.max_kes_periods,
            params.slots_per_kes_period,
            &state,
        )
        .ok_or_else(|| invalid("checkpoint state does not describe this KES key".into()))?;
        self.held_kes_keys = held_keys;
        self.counter = counter;
        self.start_period = start_period;
        self.opcerts = issue_all(
            &self.cold,
            params,
            &self.classical,
            &self.kes,
            counter,
            start_period,
        );
        Ok(())
    }

    /// Persist state and key history together, if this forger has a store
    /// and a hash KES. The one write path, so no caller can move the state
    /// without the history that says whose it is.
    fn persist(&self) -> std::io::Result<()> {
        if let (Some(store), Some(state)) = (&self.store, self.kes.hash_checkpoint()) {
            store.save_record(&CheckpointRecord {
                state,
                held_keys: self.held_kes_keys.clone(),
                counter: self.counter,
                start_period: self.start_period,
            })?;
        }
        Ok(())
    }

    /// This forger's KES public key: the identity an external monotonic
    /// anchor is enrolled for (SPEC §12, issue #219).
    pub fn kes_public_key(&self) -> Hash {
        self.kes.public_key()
    }

    /// [`Forger::restored`] plus the signer-scoped external monotonic
    /// anchor that is the primary rollback defense (SPEC §12, issues
    /// #219, #233): the anchor lives outside the restorable image and
    /// holds every KES key ever enrolled for this pool, in order, plus
    /// the current key's highest `(period, offset)` ever reserved.
    ///
    /// Startup reconciliation, fail-closed, with the anchor authoritative:
    ///
    /// - anchor unavailable, enrolled for another pool, holding a history
    ///   that repeats a key or skips a counter, or a position this key
    ///   cannot have: error, no forger;
    /// - the supplied key is not the anchor's current key — an earlier key
    ///   an image rollback brought back, or an unknown one: error. A
    ///   rotated pool restarts with
    ///   [`Forger::restored_with_anchor_and_kes_seed`];
    /// - a local record whose history is not a prefix of the anchor's, or
    ///   whose counter or start period disagrees with it, or a local state
    ///   for the current key ahead of the anchor (signatures may have been
    ///   released unanchored): error, neither state bounds the other;
    /// - a local record rolled back past a rotation, or no local record:
    ///   the current key starts from the anchor alone, fast-forwarded to
    ///   its high-water mark, so the rollback re-opens neither the old key
    ///   nor a position the current key already reserved. The reconciled
    ///   record is persisted locally before the forger is returned.
    ///
    /// From then on `forge` reserves each position on the anchor *before*
    /// creating the signature; a refused or unavailable anchor releases
    /// nothing. Hash KES only: the ML-DSA KES has no one-time keys to
    /// anchor, and asking is an error rather than a silently unanchored
    /// forger.
    pub fn restored_with_anchor(
        seed: &Hash,
        params: &Params,
        store: CheckpointStore,
        anchor: Arc<dyn SignerMonotonicAnchor>,
    ) -> Result<Self, std::io::Error> {
        Self::restored_anchored(seed, None, params, store, anchor)
    }

    /// [`Forger::restored_with_anchor`] for a pool whose current KES key
    /// came from a rotation, supplying that key's seed (see
    /// [`Forger::restored_with_kes_seed`]). The anchor, not the local
    /// image, says whether it is current.
    pub fn restored_with_anchor_and_kes_seed(
        seed: &Hash,
        kes_seed: &Hash,
        params: &Params,
        store: CheckpointStore,
        anchor: Arc<dyn SignerMonotonicAnchor>,
    ) -> Result<Self, std::io::Error> {
        Self::restored_anchored(seed, Some(kes_seed), params, store, anchor)
    }

    fn restored_anchored(
        seed: &Hash,
        kes_seed: Option<&Hash>,
        params: &Params,
        store: CheckpointStore,
        anchor: Arc<dyn SignerMonotonicAnchor>,
    ) -> Result<Self, std::io::Error> {
        if !params.kes_scheme().is_hash() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "a monotonic anchor guards hash-KES one-time keys; this scheme has none",
            ));
        }
        let (mut f, record, actual) = Self::restored_local(seed, kes_seed, params, store)?;
        let pool = f.pool_id();
        let history = anchor
            .key_history(&pool)
            .map_err(|e| invalid(format!("monotonic anchor refused at startup: {e}")))?;
        let Some(current) = history.last().copied() else {
            return Err(invalid("monotonic anchor holds no key history".into()));
        };
        if history
            .iter()
            .enumerate()
            .any(|(i, e)| history[..i].iter().any(|o| o.key == e.key))
            || history
                .windows(2)
                .any(|w| w[0].counter.checked_add(1) != Some(w[1].counter))
        {
            return Err(invalid(
                "monotonic anchor history repeats a key or skips a counter".into(),
            ));
        }
        if f.kes.public_key() != current.key {
            return Err(invalid(
                "supplied KES key is not the anchor's current key".into(),
            ));
        }
        // The local state is usable only if the record is the anchor's
        // history as far as it goes and reaches the current key. A record
        // rolled back past a rotation describes an earlier key's state,
        // which says nothing about this one: the anchor's mark alone does.
        let local = match &record {
            None => HashKesState {
                period: 0,
                last_signed: None,
            },
            Some(r) => {
                let keys: Vec<Hash> = history.iter().map(|e| e.key).collect();
                let Some(enrolled) = history.get(r.held_keys.len() - 1) else {
                    return Err(invalid(
                        "local key history is longer than the anchor's".into(),
                    ));
                };
                if r.held_keys != keys[..r.held_keys.len()]
                    || r.counter != enrolled.counter
                    || r.start_period != enrolled.start_period
                {
                    return Err(invalid(
                        "local key history does not match the anchor's".into(),
                    ));
                }
                if r.held_keys.len() == history.len() {
                    r.state
                } else {
                    HashKesState {
                        period: 0,
                        last_signed: None,
                    }
                }
            }
        };
        let high = anchor
            .high_water(&pool, &current.key)
            .map_err(|e| invalid(format!("monotonic anchor refused at startup: {e}")))?;
        let resume = crate::anchor::resume_state(
            local,
            high,
            params.max_kes_periods,
            params.slots_per_kes_period,
        )
        .map_err(|e| invalid(e.to_string()))?;
        f.restore_from(
            params,
            &actual,
            resume,
            history.iter().map(|e| e.key).collect(),
            current.counter,
            current.start_period,
        )?;
        f.anchor = Some(anchor);
        f.persist()?;
        Ok(f)
    }

    /// Register this pool at genesis with `stake` and publish its
    /// operational certificates (and, under an anchored KES scheme, its
    /// first period anchor).
    pub fn register(&mut self, ledger: &mut Ledger, stake: u64) -> Result<Hash, Error> {
        // Issue #419: before the entry is built, or a drifted
        // ledger accepts the pool and its stake for a key whose
        // every KES forge there issue #355's preflight refuses.
        self.check_ledger_kes(ledger)?;
        let mut entry = self.genesis_pool(stake);
        let anchored = ledger.params.kes_scheme() == KesScheme::HashAnchored;
        if !anchored {
            entry
                .registrations
                .retain(|r| !matches!(r, Registration::Anchor { .. }));
        } else if !entry
            .registrations
            .iter()
            .any(|r| matches!(r, Registration::Anchor { .. }))
        {
            return Err(Error::BadAnchor);
        }
        entry.apply(ledger)
    }

    /// This pool's genesis entry, as public data: its cold key, `stake`,
    /// its operational certificates and, under an anchored KES scheme, the
    /// anchor for its first period (later ones ride in blocks). Genesis
    /// commitments are added by whoever assembles the genesis, from
    /// [`Forger::prepare_commitment`]; [`Forger::commit`] registers them
    /// directly.
    pub fn genesis_pool(&mut self, stake: u64) -> GenesisPool {
        let pool = self.pool_id();
        let mut registrations: Vec<Registration> = self
            .opcerts
            .values()
            .map(|oc| Registration::OpCert {
                pool,
                opcert: oc.clone(),
            })
            .collect();
        registrations.extend(self.anchor(self.start_period));
        GenesisPool {
            cold_vk: self.cold.vk.clone(),
            stake,
            registrations,
        }
    }

    /// The period anchor this pool registers for absolute KES `period`
    /// (SPEC §7b): needed before its first header in that period under an
    /// anchored scheme. Computable ahead of time, for the current period or
    /// any later one the key covers. None unless the chain's KES scheme is
    /// anchored, or for a period before the key's current one.
    pub fn anchor(&mut self, period: u32) -> Option<Registration> {
        if self.scheme != KesScheme::HashAnchored {
            return None;
        }
        let rel = period.checked_sub(self.start_period)?;
        Some(Registration::Anchor {
            pool: self.pool_id(),
            anchor: self.kes.anchor_at(rel)?,
        })
    }

    /// Register the anchor for absolute KES `period` directly in `ledger`
    /// (genesis set-up and tests; on a running chain it rides in a block).
    pub fn register_anchor(&mut self, ledger: &mut Ledger, period: u32) -> Result<(), Error> {
        match self.anchor(period) {
            Some(Registration::Anchor { pool, anchor }) => ledger.register_anchor(&pool, anchor),
            _ => Err(Error::BadAnchor),
        }
    }

    /// Replace the KES key (for example after a hot-key compromise, or when it
    /// runs out of periods) and publish a new certificate with a higher
    /// counter, registered at slot `now`. The new key only takes over after
    /// the activation delay (SPEC §7a): until then this forger's new headers
    /// are stale and the old key remains the one that validates — callers
    /// rotating for real must keep signing with the old key until the delay
    /// elapses. (This prototype switches its key at once, so tests rotate
    /// with `now` far enough in the past, or at genesis with `None`.)
    pub fn rotate_kes(
        &mut self,
        ledger: &mut Ledger,
        seed: &Hash,
        start_period: u32,
        now: Option<u64>,
    ) -> Result<(), Error> {
        if self.anchor.is_some() {
            // The external history is what makes the new key provably new;
            // rotating around it would leave the anchor naming the old key
            // current (SPEC §12, issue #233).
            return Err(Error::MonotonicAnchor(
                "anchored forger: rotate with rotate_kes_anchored".into(),
            ));
        }
        self.rotate_kes_inner(ledger, seed, start_period, now)
    }

    /// [`Forger::rotate_kes`] under the external anchor: the successor is
    /// enrolled on the pool's signer-scoped anchor in one atomic
    /// write-ahead operation (SPEC §12, issue #233), which refuses a key
    /// the pool has ever held and a caller whose view of the current key
    /// is stale — of two clones rotating at once, at most one enrolls.
    ///
    /// Ordering is the failure semantics. The local history check and the
    /// operational-certificate registration (against a copy of the ledger)
    /// run first, so a rotation refused before enrollment mutates nothing
    /// and does not poison a correct retry with the same seed. A successful
    /// enrollment is the commit point and a safe burn: the old key can
    /// never sign again, even if this process then dies before persisting
    /// locally — a restart supplying the new key's seed reconciles from
    /// the anchor. There is deliberately no rotation onto a *new* anchor:
    /// an anchor with no history cannot say a key is new, so recovery from
    /// a lost anchor stays a named Gap, not a silent reset. Like
    /// [`Forger::rotate_kes`] this switches at once, and enrollment burns
    /// the old key immediately: a deployment honouring the activation
    /// delay must enroll at activation, not at registration, which this
    /// prototype does not model.
    pub fn rotate_kes_anchored(
        &mut self,
        ledger: &mut Ledger,
        seed: &Hash,
        start_period: u32,
        now: Option<u64>,
    ) -> Result<(), Error> {
        if self.anchor.is_none() {
            return Err(Error::MonotonicAnchor(
                "unanchored forger: rotate with rotate_kes".into(),
            ));
        }
        self.rotate_kes_inner(ledger, seed, start_period, now)
    }

    /// The ledger-level KES preflight registration and rotation
    /// share (issues #359, #419): `kes_matches` at the key's first
    /// position — scheme exact, shape by depth, declared lifetime
    /// non-empty; per-slot period and offset bounds stay `forge`'s
    /// check — plus a non-zero period length, which the depth
    /// predicate alone misses for an ML-DSA key (no bottom tree)
    /// even though `kes_period_of` then maps no slot to a period.
    /// A schedule with no KES era signs nothing with the key and
    /// stays ungated (issue #323). The schedule is validated to
    /// carry at most one KES construction. Era coverage is not
    /// this check: which eras a pool can serve stays the ledger's
    /// per-header certificate rule.
    fn check_ledger_kes(&self, ledger: &Ledger) -> Result<(), Error> {
        if let Some(scheme) = ledger
            .params
            .era_schedule
            .ids()
            .find_map(|id| scheme::lookup(id).and_then(|d| d.kes))
        {
            if ledger.params.slots_per_kes_period == 0
                || !self.kes_matches(scheme, &ledger.params, 0, 0)
            {
                return Err(Error::KesParamsMismatch);
            }
        }
        Ok(())
    }

    fn rotate_kes_inner(
        &mut self,
        ledger: &mut Ledger,
        seed: &Hash,
        start_period: u32,
        now: Option<u64>,
    ) -> Result<(), Error> {
        // Issue #359: the successor below is generated from this
        // forger's own scheme and tree parameters, and adoption is
        // irreversible — the old key is dropped, the counter
        // advances, an anchored enrollment burns the old key — so a
        // ledger whose KES parameters drifted must be refused
        // before anything is generated, registered, enrolled, or
        // persisted, or the pool trades a working key for one whose
        // every KES forge there issue #355's preflight refuses.
        self.check_ledger_kes(ledger)?;
        let kes = KesKey::generate(
            self.scheme,
            seed,
            self.max_kes_periods,
            self.slots_per_kes_period,
        );
        if self.held_kes_keys.contains(&kes.public_key()) {
            // Seed reuse (issues #224, #233): this pool already held that
            // key, in this process or on record, so its one-time leaves may
            // be released. A fresh checkpoint around it would re-open them.
            // Refuse before the ledger, anchor, or checkpoint is touched.
            return Err(Error::KesKeyReused);
        }
        let counter = self
            .counter
            .checked_add(1)
            .ok_or(Error::OpCertCounterNotIncreased)?;
        let params = ledger.params.clone();
        let opcerts = issue_all(
            &self.cold,
            &params,
            &self.classical,
            &kes,
            counter,
            start_period,
        );
        // Preflight the whole registration on a copy: a refusal here must
        // leave the ledger, the anchor, and the seed exactly as they were,
        // or a correct retry could meet its own half-registered counter.
        let mut registered = ledger.clone();
        for oc in opcerts.values() {
            registered.register_opcert(&self.pool_id(), oc.clone(), now)?;
        }
        match &self.anchor {
            Some(anchor) => {
                // The commit point. The anchor checks its own history, not
                // this process's copy, so a clone that never saw a rotation
                // is refused here even though its local check passed.
                anchor
                    .enroll_successor(
                        &self.pool_id(),
                        &self.kes.public_key(),
                        EnrolledKey {
                            key: kes.public_key(),
                            counter,
                            start_period,
                        },
                    )
                    .map_err(|e| match e {
                        crate::anchor::AnchorError::KeyReused => Error::KesKeyReused,
                        e => Error::MonotonicAnchor(e.to_string()),
                    })?;
            }
            None => {
                // Unanchored, the local record is the only history: persist
                // the successor and its fresh state before adopting it, so
                // a failed write rotates nothing.
                if let (Some(store), Some(state)) = (&self.store, kes.hash_checkpoint()) {
                    let mut held_keys = self.held_kes_keys.clone();
                    held_keys.push(kes.public_key());
                    store
                        .save_record(&CheckpointRecord {
                            state,
                            held_keys,
                            counter,
                            start_period,
                        })
                        .map_err(|e| Error::CheckpointIo(e.to_string()))?;
                }
            }
        }
        *ledger = registered;
        self.held_kes_keys.push(kes.public_key());
        self.kes = kes;
        self.opcerts = opcerts;
        self.counter = counter;
        self.start_period = start_period;
        // Anchored, the enrollment above already committed; a local write
        // failure is reported, but the key is adopted either way and a
        // restart reconciles from the anchor.
        self.persist()
            .map_err(|e| Error::CheckpointIo(e.to_string()))
    }

    pub fn pool_id(&self) -> Hash {
        self.cold.pool_id()
    }

    /// Generate (and keep) this pool's iVRF key for `epoch`, returning the
    /// commitment to publish. Use this when the commitment is registered in
    /// several ledger states at once, as in the network simulator.
    pub fn prepare_commitment(&mut self, epoch: u64, slots_per_epoch: u64) -> Hash {
        let key = IvrfKey::generate(&self.ivrf_master, epoch, slots_per_epoch);
        let c = key.commitment();
        self.ivrf_keys.insert(epoch, key);
        self.prune_ivrf_keys(epoch);
        c
    }

    /// Generate this pool's iVRF key for `epoch` and register its commitment.
    pub fn commit(
        &mut self,
        ledger: &mut Ledger,
        epoch: u64,
        now: Option<u64>,
    ) -> Result<(), Error> {
        let key = IvrfKey::generate(&self.ivrf_master, epoch, ledger.params.slots_per_epoch);
        ledger.register_commitment(&self.pool_id(), epoch, key.commitment(), now)?;
        self.ivrf_keys.insert(epoch, key);
        self.prune_ivrf_keys(epoch);
        Ok(())
    }

    /// Drop iVRF keys no registerable commitment can still need (issue
    /// #339). A commitment may target `COMMITMENT_HORIZON_EPOCHS` past the
    /// current epoch, so the window is that horizon plus the one previous
    /// epoch a rollback may return to — the old magic `+ 3` was narrower
    /// than the horizon and a max-horizon commitment deleted the current
    /// epoch's own key. `prepare_commitment` has no current-epoch input,
    /// so a target beyond the registerable horizon can still prune earlier
    /// keys; every target the ledger would accept is safe.
    fn prune_ivrf_keys(&mut self, epoch: u64) {
        self.ivrf_keys
            .retain(|&e, _| e.saturating_add(COMMITMENT_HORIZON_EPOCHS + 1) >= epoch);
    }

    /// Private leader check: only this pool can run it before it reveals.
    /// Returns the leader output so a simulator can break slot ties.
    pub fn check_leader(&self, ledger: &mut Ledger, slot: u64) -> Option<Hash> {
        let p = ledger.params.clone();
        let epoch = p.epoch_of(slot);
        // Issue #409: the commitment horizon `apply` refuses past
        // (`TooFarAhead`) and `leader_output` already carries,
        // before `nonce_for` finalises an epoch at a time toward a
        // slot the caller chose. First, as in `apply`, which checks
        // it before the pool or its commitment; the #399 shape
        // check below is pre-mutation either way.
        if ledger.past_commitment_horizon(epoch) {
            return None;
        }
        let key = self.ivrf_keys.get(&epoch)?;
        // Issue #399: the key's shape against this ledger's epoch,
        // before `nonce_for` finalises epochs on a drifted call.
        if !key.can_eval(p.slots_per_epoch, p.slot_in_epoch(slot)) {
            return None;
        }
        let nonce = ledger.nonce_for(epoch);
        let (out, _) = key.eval_checked(p.slots_per_epoch, p.slot_in_epoch(slot), &nonce)?;
        ledger
            .is_leader(&self.pool_id(), epoch, &out.leader)
            .then_some(out.leader)
    }

    /// Full iVRF output for `slot` (leader value and nonce contribution),
    /// if this pool has a key for the slot's epoch.
    pub fn ivrf_output(&self, ledger: &mut Ledger, slot: u64) -> Option<IvrfOutput> {
        let p = ledger.params.clone();
        let epoch = p.epoch_of(slot);
        // Issue #409, as in `check_leader`: horizon before nonce.
        if ledger.past_commitment_horizon(epoch) {
            return None;
        }
        let key = self.ivrf_keys.get(&epoch)?;
        // Issue #399, as in `check_leader`: shape before nonce.
        if !key.can_eval(p.slots_per_epoch, p.slot_in_epoch(slot)) {
            return None;
        }
        let nonce = ledger.nonce_for(epoch);
        let (out, _) = key.eval_checked(p.slots_per_epoch, p.slot_in_epoch(slot), &nonce)?;
        Some(out)
    }

    /// How many slots of `epoch` this pool would lead if that epoch ran
    /// under `nonce`. The pool's key for the epoch must already exist (it
    /// is committed long before the epoch's nonce is final, SPEC rule 7.1),
    /// so the nonce is the only input an adversary can still influence.
    pub fn count_leader_slots(&self, ledger: &Ledger, epoch: u64, nonce: &Hash) -> Option<u64> {
        let key = self.ivrf_keys.get(&epoch)?;
        // Issue #399: a depth mismatch or fewer leaves than the
        // ledger's epoch refuses the whole count, never a partial
        // one (and never a panic part-way through).
        if !key.covers_epoch(ledger.params.slots_per_epoch) {
            return None;
        }
        let mut n = 0;
        for i in 0..ledger.params.slots_per_epoch {
            let (out, _) = key.eval_checked(ledger.params.slots_per_epoch, i, nonce)?;
            if ledger.is_leader(&self.pool_id(), epoch, &out.leader) {
                n += 1;
            }
        }
        Some(n)
    }

    /// Forge a full block for `slot` carrying `registrations` in its body.
    /// The header's body hash commits to exactly these registrations.
    pub fn forge_block(
        &mut self,
        ledger: &mut Ledger,
        slot: u64,
        registrations: Vec<Registration>,
    ) -> Option<Block> {
        self.forge_block_with_payload(ledger, slot, registrations, &[])
    }

    /// Forge a full block for `slot` carrying `registrations` and an
    /// opaque `payload` in its body. The header's body hash commits to
    /// both, so two blocks for the same slot on the same parent can
    /// differ by payload alone — the equivocation case.
    pub fn forge_block_with_payload(
        &mut self,
        ledger: &mut Ledger,
        slot: u64,
        registrations: Vec<Registration>,
        payload: &[u8],
    ) -> Option<Block> {
        let body = encode_body(&registrations, payload);
        let header = self.forge(ledger, slot, &body)?;
        Some(Block {
            header,
            registrations,
            payload: payload.to_vec(),
        })
    }

    /// Whether this pool's KES key can sign relative `period` at
    /// `offset` under a ledger's parameters, checked without
    /// touching the key (issue #355, the block-production copy of
    /// the preflight issues #341/#349/#353 gave the voting
    /// wrappers). The key was built under this forger's own scheme
    /// and tree parameters, but `forge` signs under the ledger's:
    /// evolving first meant a construction mismatch or an offset
    /// past the key's own slots was refused only by `sign`, after
    /// earlier periods were erased (and, anchored, after the
    /// external anchor had reserved the position), and a
    /// tree-shape or declared-lifetime mismatch returned a header
    /// every KES verifier refuses, spending the key the same way.
    ///
    /// Scheme is exact: HashWots and HashAnchored share a key type
    /// but not a chain — the certificates are for different scheme
    /// ids, and a WOTS+ forger cannot even register on an anchored
    /// ledger — so neither cross case is a flow to keep. Shape is
    /// by depth, not exact equality, as in `matches_declared`
    /// (issue #349): a same-depth truncated lifetime or period
    /// length in range is what the verifier intentionally accepts
    /// (issue #317). An ML-DSA key has no slots per period
    /// (`KesKey::generate` ignores them; the ledger's period length
    /// only maps the slot to a period), so only the hash key has a
    /// bottom tree and an offset to check.
    fn kes_matches(&self, scheme: KesScheme, p: &Params, period: u32, offset: u64) -> bool {
        self.scheme == scheme
            && period < p.max_kes_periods
            && depth(u64::from(self.max_kes_periods)) == depth(u64::from(p.max_kes_periods))
            && (!scheme.is_hash()
                || (depth(self.slots_per_kes_period) == depth(p.slots_per_kes_period)
                    && offset < self.slots_per_kes_period))
    }

    /// Forge a header for `slot` on top of the ledger's tip. `None`
    /// for a slot at or before that tip (issue #371), before any
    /// nonce, key, anchor, or checkpoint work: SPEC rule 2 refuses
    /// such a header first (`NotAfterTip`), and since `prev` is the
    /// tip itself it is never a competing block — that is forged
    /// against a view whose tip is the parent. An empty ledger has
    /// no tip to be after.
    pub fn forge(&mut self, ledger: &mut Ledger, slot: u64, body: &[u8]) -> Option<Header> {
        let (prev, block_no) = match ledger.tip() {
            Some((hash, no, tip_slot)) => {
                if slot <= tip_slot {
                    return None;
                }
                (hash, no + 1)
            }
            None => ([0; 32], 0),
        };
        let p = ledger.params.clone();
        let epoch = p.epoch_of(slot);
        // Issue #409: the commitment horizon, in `apply`'s own
        // order — linkage above, then the horizon, before the pool
        // or its commitment — so a drifted far slot finalises no
        // nonce epoch and spends no forward-only KES position (or
        // anchor reservation, or checkpoint) on a header the ledger
        // refuses `TooFarAhead` first. Scheme-blind, as in `apply`:
        // a classical header is bound too, so this is not in the KES
        // branch below.
        if ledger.past_commitment_horizon(epoch) {
            return None;
        }
        let key = self.ivrf_keys.get(&epoch)?;
        // Issue #399: the iVRF key's shape against this ledger's
        // epoch, before the nonce state or the forward-only KES
        // key (or its anchor) is touched — past the key this used
        // to panic, and in range at the wrong depth it spent the
        // one-time leaf on a header refused on path length. Every
        // scheme carries the leader proof, so unlike the KES
        // preflight (#355) this one is not branch-local.
        if !key.can_eval(p.slots_per_epoch, p.slot_in_epoch(slot)) {
            return None;
        }
        let nonce = ledger.nonce_for(epoch);
        let (_, proof) = key.eval_checked(p.slots_per_epoch, p.slot_in_epoch(slot), &nonce)?;
        let scheme_id = p.scheme_id_at(slot);
        let def = scheme::lookup(scheme_id)?;
        let body = HeaderBody {
            scheme_id,
            block_no,
            slot,
            prev,
            body_hash: body_hash(body),
            pool_id: self.pool_id(),
            leader_proof: proof,
            opcert_counter: self.counter,
        };
        let signed = body.signed_bytes();
        let kes_sig = match def.kes {
            Some(scheme) => {
                // Issue #323: KES period and evolution belong to the
                // schemes that sign with the key. Rule 8 restricts
                // hybrid and PQ-only headers only, so a classical
                // header is neither refused by an expired, unstarted
                // or already-evolved KES key nor spends its
                // forward-only evolution; the key catches up here, at
                // the first header that uses it (evolution was always
                // signing-driven — an idle pool does not evolve).
                let period = p.kes_period_of(slot)?.checked_sub(self.start_period)?;
                let offset = p.slot_in_kes_period(slot);
                // Issue #355: the ledger's KES parameters against the
                // key's own, before the forward-only key (or the
                // external anchor below) is touched. In this branch
                // only: a classical header stays ungated (#323).
                if !self.kes_matches(scheme, &p, period, offset) {
                    return None;
                }
                if !self.kes.evolve_to(period) {
                    return None;
                }
                // Anchored era, but this period's anchor is not on the
                // branch (never gossiped, or rolled back): sign the full
                // form, which carries the anchor itself (SPEC §7b).
                let form = if scheme == KesScheme::HashAnchored
                    && !ledger.has_period_anchor(&self.pool_id(), &self.kes.public_key(), period)
                {
                    KesScheme::HashWots
                } else {
                    p.kes_scheme()
                };
                if let Some(anchor) = &self.anchor {
                    // External monotonic anchor (SPEC §12, issue #219):
                    // reserve the position outside the restorable image
                    // BEFORE creating the signature. The local guard is
                    // checked first only so a position this process
                    // already knows is spent is not re-asked; the anchor
                    // is the authority, and any refusal or unavailability
                    // releases nothing.
                    let local = self.kes.hash_checkpoint()?;
                    if local.period != period || local.last_signed.is_some_and(|l| offset <= l) {
                        return None;
                    }
                    anchor
                        .reserve(
                            &self.pool_id(),
                            &self.kes.public_key(),
                            HighWater { period, offset },
                        )
                        .ok()?;
                }
                let sig = self.kes.sign(form, offset, &signed)?;
                // Write-ahead (SPEC §12): persist the signing progress
                // BEFORE releasing the signature. If the checkpoint cannot
                // be stored, the header is not returned: releasing a
                // signature whose checkpoint was lost would let a restart
                // re-sign the slot, reusing a WOTS+ one-time key.
                if self.persist().is_err() {
                    return None;
                }
                Some(sig)
            }
            None => None,
        };
        let classical_sig = def
            .classical
            .then(|| self.classical.sign(&signed).to_bytes());
        Some(Header {
            body,
            kes_sig,
            classical_sig,
        })
    }
}

fn invalid(message: String) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, message)
}

/// Issue one operational certificate for every header scheme id the era
/// schedule uses.
fn issue_all(
    cold: &ColdKey,
    params: &Params,
    classical: &SigningKey,
    kes: &KesKey,
    counter: u64,
    start_period: u32,
) -> BTreeMap<u8, OpCert> {
    let mut out = BTreeMap::new();
    for id in params.era_schedule.ids() {
        let def = scheme::lookup(id).expect("registered");
        let cvk = def.classical.then(|| classical.verifying_key().to_bytes());
        out.entry(id)
            .or_insert_with(|| cold.issue_opcert(id, cvk, kes.public_key(), counter, start_period));
    }
    out
}
