//! Block production: what a stake pool runs.

use std::collections::BTreeMap;
use std::sync::Arc;
use zeroize::{Zeroize, ZeroizeOnDrop};

use ed25519_dalek::{Signer as _, SigningKey};

use crate::anchor::{HighWater, MonotonicAnchor};
use crate::block::{
    body_hash, encode_body, Block, ColdKey, Header, HeaderBody, OpCert, Registration,
};
use crate::checkpoint::CheckpointStore;
use crate::hash::{h, Hash};
use crate::hashkes::HashKesState;
use crate::ivrf::{IvrfKey, IvrfOutput};
use crate::kes::{KesKey, KesScheme};
use crate::ledger::{Error, Ledger};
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
    /// External monotonic anchor for the hash KES (SPEC §12, issue
    /// #219), outside the restorable image. `None` keeps only the
    /// local checkpoint's crash/restart guarantee; a forger built
    /// with [`Forger::restored_with_anchor`] reserves every signing
    /// position on the anchor before creating the signature, and
    /// releases nothing when the anchor refuses or is unavailable.
    anchor: Option<Arc<dyn MonotonicAnchor>>,
    /// Every KES public key this forger has held in this process: the
    /// initial key and each key a rotation adopted. A rotation seed
    /// that regenerates one of them is refused (issue #224) — a fresh
    /// checkpoint, and a fresh empty anchor enrolled for the same key,
    /// would otherwise re-open one-time leaves already released.
    /// In-memory only: the checkpoint carries no key identity and
    /// rotations are not persisted, so keys held before a restart are
    /// not known here (Gap, SPEC §12).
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
    /// Fails only if a checkpoint exists but cannot describe this pool's key
    /// (corrupt or out of range); no checkpoint file yet starts the key fresh,
    /// exactly like [`Forger::new`]. Under the ML-DSA KES scheme there is
    /// nothing to checkpoint (per-period keys are not one-time keys), the
    /// store is never written, and any stored file is ignored.
    pub fn restored(
        seed: &Hash,
        params: &Params,
        store: CheckpointStore,
    ) -> Result<Self, std::io::Error> {
        let mut f = Forger::new(seed, params);
        f.store = Some(store.clone());
        if params.kes_scheme().is_hash() {
            if let Some(state) = store.load()? {
                match KesKey::restore_hash(
                    &Self::kes_seed(seed),
                    params.max_kes_periods,
                    params.slots_per_kes_period,
                    &state,
                ) {
                    Some(kes) => f.kes = kes,
                    None => {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "stored checkpoint does not describe this pool's KES key",
                        ));
                    }
                }
            }
        }
        Ok(f)
    }

    /// This forger's KES public key: the identity an external monotonic
    /// anchor is enrolled for (SPEC §12, issue #219).
    pub fn kes_public_key(&self) -> Hash {
        self.kes.public_key()
    }

    /// [`Forger::restored`] plus the external monotonic anchor that is
    /// the primary rollback defense (SPEC §12, issue #219): the anchor
    /// lives outside the restorable image and binds this key's identity
    /// to the highest `(period, offset)` ever reserved for it.
    ///
    /// Startup reconciliation, fail-closed:
    ///
    /// - anchor unavailable, enrolled for another key, or holding a
    ///   position this key cannot have: error, no forger;
    /// - local checkpoint ahead of the anchor (or any signed history
    ///   under an anchor that has reserved nothing): error — signatures
    ///   may have been released unanchored, so neither state can be
    ///   trusted to bound the other; recovery is key rotation onto a
    ///   newly enrolled anchor, not guessing;
    /// - anchor ahead of the local checkpoint (the image-rollback
    ///   case): the key is fast-forwarded to the anchor's high-water
    ///   mark and that state persisted locally, so no position at or
    ///   below the mark can be signed again.
    ///
    /// From then on `forge` reserves each position on the anchor
    /// *before* creating the signature; a refused or unavailable
    /// anchor releases nothing. Hash KES only: the ML-DSA KES has no
    /// one-time keys to anchor, and asking is an error rather than a
    /// silently unanchored forger.
    pub fn restored_with_anchor(
        seed: &Hash,
        params: &Params,
        store: CheckpointStore,
        anchor: Arc<dyn MonotonicAnchor>,
    ) -> Result<Self, std::io::Error> {
        if !params.kes_scheme().is_hash() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "a monotonic anchor guards hash-KES one-time keys; this scheme has none",
            ));
        }
        let mut f = Forger::restored(seed, params, store)?;
        let local = f.kes.hash_checkpoint().expect("hash KES");
        let invalid = |m: String| std::io::Error::new(std::io::ErrorKind::InvalidData, m);
        let high = anchor
            .high_water(&f.kes.public_key())
            .map_err(|e| invalid(format!("monotonic anchor refused at startup: {e}")))?;
        match high {
            None => {
                if local.period != 0 || local.last_signed.is_some() {
                    return Err(invalid(
                        "local checkpoint has signing history the anchor never reserved".into(),
                    ));
                }
            }
            Some(h) => {
                if h.period >= params.max_kes_periods || h.offset >= params.slots_per_kes_period {
                    return Err(invalid(format!(
                        "anchor high-water {h:?} is outside this key"
                    )));
                }
                let local_signed = local.last_signed.map(|offset| HighWater {
                    period: local.period,
                    offset,
                });
                if local.period > h.period || local_signed.is_some_and(|l| l > h) {
                    return Err(invalid(format!(
                        "local checkpoint {local:?} is ahead of anchor high-water {h:?}"
                    )));
                }
                if local_signed != Some(h) {
                    // The anchor is ahead: an image rollback, or a crash
                    // between reservation and the local checkpoint.
                    // Fast-forward to the mark and persist it; positions
                    // at or below it stay burned either way.
                    let state = HashKesState {
                        period: h.period,
                        last_signed: Some(h.offset),
                    };
                    f.kes = KesKey::restore_hash(
                        &Self::kes_seed(seed),
                        params.max_kes_periods,
                        params.slots_per_kes_period,
                        &state,
                    )
                    .ok_or_else(|| invalid("anchor state does not describe this key".into()))?;
                    if let Some(store) = &f.store {
                        store.save(&state)?;
                    }
                }
            }
        }
        f.anchor = Some(anchor);
        Ok(f)
    }

    /// Register this pool at genesis with `stake` and publish its
    /// operational certificates (and, under an anchored KES scheme, its
    /// first period anchor).
    pub fn register(&mut self, ledger: &mut Ledger, stake: u64) -> Result<Hash, Error> {
        let id = ledger.register_pool(self.cold.vk.clone(), stake, None);
        for oc in self.opcerts.values() {
            // Genesis registration: current at once, no activation delay.
            ledger.register_opcert(&id, oc.clone(), None)?;
        }
        // Under an anchored scheme the first period's anchor is part of the
        // genesis registration too; later ones ride in blocks.
        if ledger.params.kes_scheme() == KesScheme::HashAnchored {
            self.register_anchor(ledger, self.start_period)?;
        }
        Ok(id)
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
            // The anchor is enrolled for the old key; rotating under it
            // would either fail every reservation or, worse, tempt a
            // caller to drop the anchor. Recovery rotates onto a newly
            // enrolled anchor (SPEC §12, issue #219).
            return Err(Error::MonotonicAnchor(
                "anchored forger: rotate with rotate_kes_with_anchor".into(),
            ));
        }
        self.rotate_kes_inner(ledger, seed, start_period, now, None)
    }

    /// [`Forger::rotate_kes`] onto a newly enrolled external monotonic
    /// anchor: the recovery path when an anchor is lost or its state
    /// cannot be reconciled with the local checkpoint (SPEC §12, issue
    /// #219). The anchor must be enrolled for the *new* key and have
    /// reserved nothing for it; anything else fails closed before the
    /// old key is touched. The key must also be genuinely new to this
    /// forger: a seed that regenerates a key it has already held in
    /// this process is refused (issue #224).
    pub fn rotate_kes_with_anchor(
        &mut self,
        ledger: &mut Ledger,
        seed: &Hash,
        start_period: u32,
        now: Option<u64>,
        anchor: Arc<dyn MonotonicAnchor>,
    ) -> Result<(), Error> {
        self.rotate_kes_inner(ledger, seed, start_period, now, Some(anchor))
    }

    fn rotate_kes_inner(
        &mut self,
        ledger: &mut Ledger,
        seed: &Hash,
        start_period: u32,
        now: Option<u64>,
        anchor: Option<Arc<dyn MonotonicAnchor>>,
    ) -> Result<(), Error> {
        let kes = KesKey::generate(
            self.scheme,
            seed,
            self.max_kes_periods,
            self.slots_per_kes_period,
        );
        if self.held_kes_keys.contains(&kes.public_key()) {
            // Seed reuse (issue #224): this forger already held that
            // key, so its one-time leaves may be released. A fresh
            // checkpoint — and, on the recovery path, a fresh empty
            // anchor enrolled for the same public key — would pass
            // every other check and re-open them. Refuse before the
            // ledger, anchor, or checkpoint is touched.
            return Err(Error::KesKeyReused);
        }
        if let Some(a) = &anchor {
            match a.high_water(&kes.public_key()) {
                Ok(None) => {}
                Ok(Some(h)) => {
                    return Err(Error::MonotonicAnchor(format!(
                        "recovery anchor already holds {h:?} for the new key"
                    )))
                }
                Err(e) => return Err(Error::MonotonicAnchor(e.to_string())),
            }
        }
        let params = ledger.params.clone();
        let opcerts = issue_all(
            &self.cold,
            &params,
            &self.classical,
            &kes,
            self.counter + 1,
            start_period,
        );
        for oc in opcerts.values() {
            ledger.register_opcert(&self.pool_id(), oc.clone(), now)?;
        }
        self.held_kes_keys.push(kes.public_key());
        self.kes = kes;
        self.anchor = anchor;
        self.opcerts = opcerts;
        self.counter += 1;
        self.start_period = start_period;
        // The rotated key is independent of any checkpointed one: reset the
        // store to the new key's fresh state, or a restart would restore a
        // too-early state for it (SPEC §12).
        if let (Some(store), Some(state)) = (&self.store, self.kes.hash_checkpoint()) {
            store
                .save(&state)
                .map_err(|e| Error::CheckpointIo(e.to_string()))?;
        }
        Ok(())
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
        self.ivrf_keys.retain(|&e, _| e + 3 >= epoch);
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
        // Old epochs' keys are no longer needed.
        self.ivrf_keys.retain(|&e, _| e + 3 >= epoch);
        Ok(())
    }

    /// Private leader check: only this pool can run it before it reveals.
    /// Returns the leader output so a simulator can break slot ties.
    pub fn check_leader(&self, ledger: &mut Ledger, slot: u64) -> Option<Hash> {
        let p = ledger.params.clone();
        let key = self.ivrf_keys.get(&p.epoch_of(slot))?;
        let nonce = ledger.nonce_for(p.epoch_of(slot));
        let (out, _) = key.eval(p.slot_in_epoch(slot), &nonce);
        ledger
            .is_leader(&self.pool_id(), p.epoch_of(slot), &out.leader)
            .then_some(out.leader)
    }

    /// Full iVRF output for `slot` (leader value and nonce contribution),
    /// if this pool has a key for the slot's epoch.
    pub fn ivrf_output(&self, ledger: &mut Ledger, slot: u64) -> Option<IvrfOutput> {
        let p = ledger.params.clone();
        let key = self.ivrf_keys.get(&p.epoch_of(slot))?;
        let nonce = ledger.nonce_for(p.epoch_of(slot));
        let (out, _) = key.eval(p.slot_in_epoch(slot), &nonce);
        Some(out)
    }

    /// How many slots of `epoch` this pool would lead if that epoch ran
    /// under `nonce`. The pool's key for the epoch must already exist (it
    /// is committed long before the epoch's nonce is final, SPEC rule 7.1),
    /// so the nonce is the only input an adversary can still influence.
    pub fn count_leader_slots(&self, ledger: &Ledger, epoch: u64, nonce: &Hash) -> Option<u64> {
        let key = self.ivrf_keys.get(&epoch)?;
        let mut n = 0;
        for i in 0..ledger.params.slots_per_epoch {
            let (out, _) = key.eval(i, nonce);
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

    /// Forge a header for `slot` on top of the ledger's tip.
    pub fn forge(&mut self, ledger: &mut Ledger, slot: u64, body: &[u8]) -> Option<Header> {
        let p = ledger.params.clone();
        let epoch = p.epoch_of(slot);
        let nonce = ledger.nonce_for(epoch);
        let key = self.ivrf_keys.get(&epoch)?;
        let (_, proof) = key.eval(p.slot_in_epoch(slot), &nonce);
        let period = p.kes_period_of(slot).checked_sub(self.start_period)?;
        if !self.kes.evolve_to(period) {
            return None;
        }
        let (prev, block_no) = match ledger.tip() {
            Some((hash, no, _)) => (hash, no + 1),
            None => ([0; 32], 0),
        };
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
                let offset = p.slot_in_kes_period(slot);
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
                        .reserve(&self.kes.public_key(), HighWater { period, offset })
                        .ok()?;
                }
                let sig = self.kes.sign(form, offset, &signed)?;
                // Write-ahead (SPEC §12): persist the signing progress
                // BEFORE releasing the signature. If the checkpoint cannot
                // be stored, the header is not returned: releasing a
                // signature whose checkpoint was lost would let a restart
                // re-sign the slot, reusing a WOTS+ one-time key.
                if let Some(store) = &self.store {
                    if let Some(state) = self.kes.hash_checkpoint() {
                        if store.save(&state).is_err() {
                            return None;
                        }
                    }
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
