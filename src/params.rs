//! Protocol parameters and the Praos leader threshold.

pub use crate::kes::KesScheme;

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
    /// Block-signing construction (see `kes.rs` and `hashkes.rs`).
    pub kes_scheme: KesScheme,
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
            kes_scheme: KesScheme::HashWots,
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
            kes_scheme: KesScheme::HashWots,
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

    pub fn with_kes(mut self, scheme: KesScheme) -> Self {
        self.kes_scheme = scheme;
        self
    }
}

/// Float version of the Praos threshold `1 - (1 - f)^σ`, for reports only.
/// Consensus uses `leader::is_leader_exact`.
pub fn leader_threshold(f: f64, relative_stake: f64) -> f64 {
    1.0 - (1.0 - f).powf(relative_stake)
}
