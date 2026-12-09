//! Block production: what a stake pool runs.

use std::collections::BTreeMap;

use ed25519_dalek::{Signer as _, SigningKey};

use crate::block::{
    body_hash, encode_body, Block, ColdKey, Header, HeaderBody, OpCert, Registration,
};
use crate::checkpoint::CheckpointStore;
use crate::hash::{h, Hash};
use crate::ivrf::{IvrfKey, IvrfOutput};
use crate::kes::{KesKey, KesScheme};
use crate::ledger::{Error, Ledger};
use crate::params::Params;
use crate::scheme;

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
}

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
        if params.kes_scheme() == KesScheme::HashWots {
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

    /// Register this pool at genesis with `stake` and publish its
    /// operational certificate — and, under the hash KES, the top material
    /// of the key's first period (SPEC §4b/§12), so the pool's earliest
    /// headers are verifiable from slot 0.
    pub fn register(&mut self, ledger: &mut Ledger, stake: u64) -> Result<Hash, Error> {
        let id = ledger.register_pool(self.cold.vk.clone(), stake, None);
        for oc in self.opcerts.values() {
            // Genesis registration: current at once, no activation delay.
            ledger.register_opcert(&id, oc.clone(), None)?;
        }
        if self.scheme == KesScheme::HashWots {
            if let Some(material) = self.kes.top_material(0) {
                ledger.register_top_material(&id, &self.kes.public_key(), &material)?;
            }
        }
        Ok(id)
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
        let mut kes = KesKey::generate(
            self.scheme,
            seed,
            self.max_kes_periods,
            self.slots_per_kes_period,
        );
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
        // The new key's first period needs its top material too (SPEC
        // §4b/§12); it is valid as soon as the certificate activates.
        if self.scheme == KesScheme::HashWots {
            if let Some(material) = kes.top_material(0) {
                ledger.register_top_material(&self.pool_id(), &kes.public_key(), &material)?;
            }
        }
        self.kes = kes;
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

    /// This forger's KES public key (what its opcerts and top material
    /// bind).
    pub fn kes_pk(&self) -> Hash {
        self.kes.public_key()
    }

    /// The KES period, relative to this key's start, that a header at
    /// `slot` falls in (SPEC §4b). None if this key has no such period.
    pub fn period_at(&self, slot: u64) -> Option<u32> {
        let absolute = (slot / self.slots_per_kes_period) as u32;
        absolute.checked_sub(self.start_period)
    }

    /// The registration that publishes this key's top material for the
    /// period `slot` falls in (SPEC §4b/§12): the top WOTS+ signature over
    /// the period's bottom root and the top Merkle path, constant across
    /// the whole period, so every header of it can omit them. Building it
    /// also builds the period's bottom tree — the period's first expensive
    /// step — so a pool calls it as soon as it knows it will need the
    /// period. None under the ML-DSA KES (which needs no registration),
    /// for a period the key does not have, or once the key has evolved
    /// past it.
    pub fn top_material_registration(&mut self, slot: u64) -> Option<Registration> {
        let period = self.period_at(slot)?;
        let material = self.kes.top_material(period)?;
        Some(Registration::TopMaterial {
            pool: self.pool_id(),
            kes_pk: self.kes_pk(),
            material,
        })
    }

    /// Like [`Forger::top_material_registration`], but builds the material
    /// without evolving the key (SPEC §4b/§12). A pool uses this to
    /// pre-register the *next* period's top material while it is still
    /// signing the current one: evolving to build the material would make
    /// every current-period header unsigned, and the key cannot go
    /// backwards. `slot` must fall in a period this key has.
    pub fn top_material_registration_ahead(&self, slot: u64) -> Option<Registration> {
        let period = self.period_at(slot)?;
        let material = self.kes.top_material_ahead(period)?;
        Some(Registration::TopMaterial {
            pool: self.pool_id(),
            kes_pk: self.kes_pk(),
            material,
        })
    }

    /// Register this key's top material for the period `slot` falls in
    /// straight into `ledger` (SPEC §4b/§12): the single-node shortcut the
    /// simulator uses, standing in for a block carrying the registration.
    pub fn register_top_material_at(
        &mut self,
        ledger: &mut Ledger,
        slot: u64,
    ) -> Result<(), Error> {
        let Some(Registration::TopMaterial {
            pool,
            kes_pk,
            material,
        }) = self.top_material_registration(slot)
        else {
            return Err(Error::KesPeriodOutOfRange);
        };
        ledger.register_top_material(&pool, &kes_pk, &material)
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
            Some(_) => {
                let sig = self.kes.sign(p.slot_in_kes_period(slot), &signed)?;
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
