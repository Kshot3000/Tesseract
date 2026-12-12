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
    /// Security parameter `k`: the deepest rollback a node accepts, in
    /// blocks. Cardano mainnet: 2,160.
    pub security_param: u64,
    /// Slots after which a registration is settled (deeper than any rollback
    /// the protocol allows). Praos: 3k/f, which holds at least `k` blocks
    /// with overwhelming probability; 129,600 slots on mainnet. Both presets
    /// set it to exactly 3k/f (see `praos_stability_window`).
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
            security_param: 2_160,
            stability_window: 129_600,
            opcert_activation_delay: 129_600,
            era_schedule: EraSchedule::always(Era::PqOnly, KesScheme::HashWots),
            checkpoint: None,
        }
    }

    /// Small epochs so the simulator and tests run in seconds, with the
    /// same internal consistency as mainnet: `k = 20` blocks (the
    /// simulator's rollback limit), stability window `3k/f = 1,200` slots
    /// (about 60 blocks, so a settled registration is far deeper than any
    /// allowed rollback), randomness from the first 2/3 of the epoch.
    pub fn small() -> Self {
        Params {
            slots_per_epoch: 2_400,
            active_slot_coeff: (1, 20),
            slots_per_kes_period: 300,
            max_kes_periods: 64,
            nonce_cutoff: 1_600,
            security_param: 20,
            stability_window: 1_200,
            opcert_activation_delay: 1_200,
            era_schedule: EraSchedule::always(Era::PqOnly, KesScheme::HashWots),
            checkpoint: None,
        }
    }

    /// Praos's stability window `3k/f` in slots, or `None` when it
    /// does not fit `u64` (or `f` has a zero term). Checked in `u128`
    /// (issue #294): the old `u64` product panicked in debug at an
    /// extreme `security_param` and wrapped to a plausible-looking
    /// window in release. A numerator past `u128` needs no wider type:
    /// divided by any `u64` it is still past `u64::MAX`, so `None` is
    /// the exact answer there too.
    pub fn praos_stability_window(&self) -> Option<u64> {
        let (num, den) = self.active_slot_coeff;
        if num == 0 || den == 0 {
            return None;
        }
        let numerator = 3u128
            .checked_mul(u128::from(self.security_param))?
            .checked_mul(u128::from(den))?;
        u64::try_from(numerator.div_ceil(u128::from(num))).ok()
    }

    /// Epoch `slot` falls in. Precondition: `slots_per_epoch > 0`,
    /// as `genesis::params_sane` requires of a decoded genesis
    /// (issue #312) — a plain `u64` has no refusal to return, and
    /// inventing epoch 0 would fail open, so a zero length panics
    /// here like an invalid coefficient in `neg_ln_one_minus`.
    /// `slot_in_epoch` and `slot_in_kes_period` carry the same
    /// precondition on their lengths; `kes_period_of`, which
    /// already returns `Option`, refuses zero instead.
    pub fn epoch_of(&self, slot: u64) -> u64 {
        slot / self.slots_per_epoch
    }

    pub fn slot_in_epoch(&self, slot: u64) -> u64 {
        slot % self.slots_per_epoch
    }

    /// The KES period `slot` falls in, or `None` when it does not fit
    /// the `u32` period a key carries (issue #261). The old cast
    /// wrapped: at 300 slots a period, slot `300 * 2^32` named period
    /// 0 again, so a wire header could alias an early in-range period
    /// instead of being refused out of range. `None` for a zero
    /// period length too (issue #312).
    pub fn kes_period_of(&self, slot: u64) -> Option<u32> {
        u32::try_from(slot.checked_div(self.slots_per_kes_period)?).ok()
    }

    pub fn slot_in_kes_period(&self, slot: u64) -> u64 {
        slot % self.slots_per_kes_period
    }

    /// Slots one unrotated block-KES key covers, from period 0:
    /// `max_kes_periods * slots_per_kes_period`, or `None` when that
    /// product does not fit `u64` — then every representable slot
    /// range fits inside the lifetime, so a caller bounding a run by
    /// it must not refuse on this ground (issue #351). A key adopted
    /// at a later start period covers the same count from its own
    /// start; this is the count, not an absolute slot.
    pub fn kes_key_lifetime_slots(&self) -> Option<u64> {
        u64::from(self.max_kes_periods).checked_mul(self.slots_per_kes_period)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_settle_deeper_than_any_rollback() {
        for p in [Params::cardano_mainnet_like(), Params::small()] {
            assert_eq!(Some(p.stability_window), p.praos_stability_window());
            assert!(p.opcert_activation_delay >= p.stability_window);
            // Registrations for epoch e + 2 made at the start of epoch e
            // must still be able to settle before epoch e + 1 starts.
            assert!(p.stability_window < p.slots_per_epoch);
            assert!(p.nonce_cutoff < p.slots_per_epoch);
        }
    }
    #[test]
    fn kes_period_past_u32_is_none_not_wrapped() {
        // Issue #261: 300 slots a period; the old cast named period 0
        // again at 300 * 2^32 and period 5 five periods later.
        let p = Params::small();
        assert_eq!(p.kes_period_of(0), Some(0));
        assert_eq!(p.kes_period_of(300 * u64::from(u32::MAX)), Some(u32::MAX));
        assert_eq!(p.kes_period_of(300 * (1u64 << 32)), None);
        assert_eq!(p.kes_period_of(300 * ((1u64 << 32) + 5)), None);
        assert_eq!(p.kes_period_of(u64::MAX), None);
    }
}
