//! Protocol parameters and the Praos leader threshold.

use crate::hash::Hash;
pub use crate::kes::KesScheme;
pub use crate::scheme::{Era, EraSchedule};

#[derive(Clone, Debug)]
pub struct Params {
    /// Slots per epoch. Cardano mainnet: 432_000 (5 days of 1 s slots).
    pub slots_per_epoch: u64,
    /// Active slot coefficient `f = num / den`: expected fraction of slots
    /// with a leader. Cardano: 1/20. A rational, so the leader check needs no floats.
    pub active_slot_coeff: (u64, u64),
    /// Slots per KES period. Cardano: 129_600 (36 hours).
    pub slots_per_kes_period: u64,
    /// KES periods one operational certificate covers. Cardano: 62 (we round the tree to 64).
    pub max_kes_periods: u32,
    /// Blocks in the first `nonce_cutoff` slots of an epoch feed the next epoch's
    /// randomness. Praos uses the first 2/3 of the epoch (the stability window).
    pub nonce_cutoff: u64,
    /// Slots after which a registration is settled (deeper than any rollback
    /// the protocol allows). Praos: 3k/f = 129,600 slots on mainnet.
    pub stability_window: u64,
    /// Slots between an operational certificate landing on chain and it
    /// taking effect (SPEC §7a). Until the delay elapses the previous
    /// certificate stays current, so every node agrees which certificate
    /// was current at every slot, even across rollbacks. Set equal to the
    /// stability window here: by activation time the carrying block is
    /// settled, so no allowed rollback can un-activate it.
    pub opcert_activation_delay: u64,
    /// Header scheme id for every slot: era (classical, hybrid, PQ-only) and
    /// block-signing construction. The chain's single source for both.
    pub era_schedule: EraSchedule,
    /// Cutover checkpoint: `(block_no, H(block hash, schedule hash))`. Every
    /// chain must contain exactly this block at this height. See SPEC §11.
    pub checkpoint: Option<(u64, Hash)>,
}

impl Params {
    pub fn cardano_mainnet_like() -> Self {
        Params {
            slots_per_epoch: 432_000,
            active_slot_coeff: (1, 20),
            slots_per_kes_period: 129_600,
            max_kes_periods: 64,
            nonce_cutoff: 288_000,
            stability_window: 129_600,
            opcert_activation_delay: 129_600,
            era_schedule: EraSchedule::always(Era::PqOnly, KesScheme::HashWots),
            checkpoint: None,
        }
    }

    /// Small epochs so the simulator and tests run in seconds.
    pub fn small() -> Self {
        Params {
            slots_per_epoch: 600,
            active_slot_coeff: (1, 20),
            slots_per_kes_period: 300,
            max_kes_periods: 64,
            nonce_cutoff: 400,
            stability_window: 100,
            opcert_activation_delay: 100,
            era_schedule: EraSchedule::always(Era::PqOnly, KesScheme::HashWots),
            checkpoint: None,
        }
    }

    pub fn epoch_of(&self, slot: u64) -> u64 {
        slot / self.slots_per_epoch
    }

    pub fn slot_in_epoch(&self, slot: u64) -> u64 {
        slot % self.slots_per_epoch
    }

    pub fn kes_period_of(&self, slot: u64) -> u32 {
        (slot / self.slots_per_kes_period) as u32
    }

    pub fn slot_in_kes_period(&self, slot: u64) -> u64 {
        slot % self.slots_per_kes_period
    }

    /// Block-signing (KES) construction, as fixed by the era schedule.
    pub fn kes_scheme(&self) -> KesScheme {
        self.era_schedule.kes()
    }

    /// Header scheme id the schedule requires at `slot`.
    pub fn scheme_id_at(&self, slot: u64) -> u8 {
        self.era_schedule.id_at(slot)
    }

    pub fn with_eras(mut self, schedule: EraSchedule) -> Self {
        self.era_schedule = schedule;
        self
    }

    pub fn with_kes(mut self, scheme: KesScheme) -> Self {
        self.era_schedule = self.era_schedule.with_kes(scheme);
        self
    }
}

/// Float version of the Praos threshold `1 - (1 - f)^σ`, for reports only.
/// Consensus uses `leader::is_leader_exact`.
pub fn leader_threshold(f: f64, relative_stake: f64) -> f64 {
    1.0 - (1.0 - f).powf(relative_stake)
}
