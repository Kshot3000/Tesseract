//! Protocol parameters and the Praos leader threshold.

pub use crate::kes::KesScheme;

#[derive(Clone, Debug)]
pub struct Params {
    /// Slots per epoch. Cardano mainnet: 432_000 (5 days of 1 s slots).
    pub slots_per_epoch: u64,
    /// Active slot coefficient `f`: expected fraction of slots with a leader. Cardano: 0.05.
    pub active_slot_coeff: f64,
    /// Slots per KES period. Cardano: 129_600 (36 hours).
    pub slots_per_kes_period: u64,
    /// KES periods one operational certificate covers. Cardano: 62 (we round the tree to 64).
    pub max_kes_periods: u32,
    /// Blocks in the first `nonce_cutoff` slots of an epoch feed the next epoch's
    /// randomness. Praos uses the first 2/3 of the epoch (the stability window).
    pub nonce_cutoff: u64,
    /// Block-signing construction (see `kes.rs` and `hashkes.rs`).
    pub kes_scheme: KesScheme,
}

impl Params {
    pub fn cardano_mainnet_like() -> Self {
        Params {
            slots_per_epoch: 432_000,
            active_slot_coeff: 0.05,
            slots_per_kes_period: 129_600,
            max_kes_periods: 64,
            nonce_cutoff: 288_000,
            kes_scheme: KesScheme::HashWots,
        }
    }

    /// Small epochs so the simulator and tests run in seconds.
    pub fn small() -> Self {
        Params {
            slots_per_epoch: 600,
            active_slot_coeff: 0.05,
            slots_per_kes_period: 300,
            max_kes_periods: 64,
            nonce_cutoff: 400,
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

/// Praos threshold `phi_f(sigma) = 1 - (1 - f)^sigma` for relative stake `sigma`.
///
/// Prototype note: this uses f64. Cardano evaluates it with exact rational
/// arithmetic and a Taylor expansion so every node agrees bit for bit; a
/// production version must do the same.
pub fn leader_threshold(f: f64, relative_stake: f64) -> f64 {
    1.0 - (1.0 - f).powf(relative_stake)
}

/// Map a leader output to [0, 1) and compare it with the threshold.
pub fn is_leader(output: &[u8; 32], f: f64, relative_stake: f64) -> bool {
    let x = u64::from_be_bytes(output[..8].try_into().unwrap()) as f64 / 2f64.powi(64);
    x < leader_threshold(f, relative_stake)
}
