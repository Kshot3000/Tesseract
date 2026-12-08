//! Block production: what a stake pool runs.

use std::collections::BTreeMap;

use crate::block::{body_hash, ColdKey, Header, HeaderBody, OpCert};
use crate::hash::{h, Hash};
use crate::ivrf::IvrfKey;
use crate::kes::{KesKey, KesScheme};
use crate::ledger::{Error, Ledger};
use crate::params::Params;

pub struct Forger {
    pub cold: ColdKey,
    ivrf_master: Hash,
    ivrf_keys: BTreeMap<u64, IvrfKey>,
    kes: KesKey,
    opcert: OpCert,
    max_kes_periods: u32,
    slots_per_kes_period: u64,
    scheme: KesScheme,
}

impl Forger {
    /// Build a pool's keys from one secret seed (a real pool would draw each
    /// from the OS RNG and keep the cold key offline).
    pub fn new(seed: &Hash, params: &Params) -> Self {
        let cold = ColdKey::from_seed(&h("tesseract/forger/cold", &[seed]));
        let (scheme, max_kes_periods, slots_per_kes_period) = (
            params.kes_scheme,
            params.max_kes_periods,
            params.slots_per_kes_period,
        );
        let kes = KesKey::generate(
            scheme,
            &h("tesseract/forger/kes", &[seed]),
            max_kes_periods,
            slots_per_kes_period,
        );
        let opcert = cold.issue_opcert(kes.public_key(), 0, 0);
        Forger {
            cold,
            ivrf_master: h("tesseract/forger/ivrf", &[seed]),
            ivrf_keys: BTreeMap::new(),
            kes,
            opcert,
            max_kes_periods,
            slots_per_kes_period,
            scheme,
        }
    }

    /// Register this pool with `stake` and publish its operational certificate.
    pub fn register(&self, ledger: &mut Ledger, stake: u64) -> Result<Hash, Error> {
        let id = ledger.register_pool(self.cold.vk.clone(), stake);
        ledger.register_opcert(&id, self.opcert.clone())?;
        Ok(id)
    }

    /// Replace the KES key (for example after a hot-key compromise, or when it
    /// runs out of periods) and publish a new certificate with a higher
    /// counter. The old KES key stops being accepted at once.
    pub fn rotate_kes(
        &mut self,
        ledger: &mut Ledger,
        seed: &Hash,
        start_period: u32,
    ) -> Result<(), Error> {
        let kes = KesKey::generate(
            self.scheme,
            seed,
            self.max_kes_periods,
            self.slots_per_kes_period,
        );
        let oc = self
            .cold
            .issue_opcert(kes.public_key(), self.opcert.counter + 1, start_period);
        ledger.register_opcert(&self.pool_id(), oc.clone())?;
        self.kes = kes;
        self.opcert = oc;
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

    /// Forge a header for `slot` on top of the ledger's tip.
    pub fn forge(&mut self, ledger: &mut Ledger, slot: u64, body: &[u8]) -> Option<Header> {
        let p = ledger.params.clone();
        let epoch = p.epoch_of(slot);
        let nonce = ledger.nonce_for(epoch);
        let key = self.ivrf_keys.get(&epoch)?;
        let (_, proof) = key.eval(p.slot_in_epoch(slot), &nonce);
        let period = p
            .kes_period_of(slot)
            .checked_sub(self.opcert.start_period)?;
        if !self.kes.evolve_to(period) {
            return None;
        }
        let (prev, block_no) = match ledger.tip() {
            Some((hash, no, _)) => (hash, no + 1),
            None => ([0; 32], 0),
        };
        let body = HeaderBody {
            block_no,
            slot,
            prev,
            body_hash: body_hash(body),
            pool_id: self.pool_id(),
            leader_proof: proof,
            opcert_counter: self.opcert.counter,
        };
        let kes_sig = self.kes.sign(p.slot_in_kes_period(slot), &body.encode())?;
        Some(Header { body, kes_sig })
    }
}
