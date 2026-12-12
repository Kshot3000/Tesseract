//! Issue #365: `genesis::simulate` never rotates block-KES keys, so a
//! run past one key's lifetime is not a longer simulation. Issue #351
//! bounded the `sim`/`netsim` CLIs and held this library path open;
//! here a post-expiry leader panicked mid-run on `expect("leader
//! forges")`, and the unchecked `epochs * slots_per_epoch` wrapped in
//! release — `u64::MAX / 20 + 1` epochs of 20 slots became a 4-slot
//! run that returned a plausible one-block chain.

use std::panic::{catch_unwind, AssertUnwindSafe};

use tesseract::genesis::{params_sane, simulate, Simulation};
use tesseract::kes::KesScheme;
use tesseract::params::Params;
use tesseract::scheme::{Era, EraSchedule};

/// Sane and dense, with the key lifetime exactly two epochs: 20-slot
/// epochs, f = 1/2, and 2 KES periods of 20 slots = 40 slots. Seed 3
/// leads at slot 39, the last slot a key covers, and at 40, the first
/// it does not (the classical control below shows both).
fn tiny(kes: KesScheme) -> Params {
    let mut p = Params::small().with_kes(kes);
    p.slots_per_epoch = 20;
    p.active_slot_coeff = (1, 2);
    p.slots_per_kes_period = 20;
    p.max_kes_periods = 2;
    p.nonce_cutoff = 10;
    p.security_param = 1;
    p.stability_window = 10;
    p.opcert_activation_delay = 10;
    assert!(params_sane(&p));
    assert_eq!(p.kes_key_lifetime_slots(), Some(40));
    p
}

fn slots(sim: &Simulation) -> Vec<u64> {
    sim.blocks.iter().map(|b| b.header.body.slot).collect()
}

fn refused(p: &Params, epochs: u64, needle: &str) {
    let r = catch_unwind(AssertUnwindSafe(|| simulate(p, 1, epochs, 3).blocks.len()));
    let payload = r.expect_err(&format!("{epochs} epochs were accepted"));
    let msg = payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_default();
    assert!(
        msg.contains(needle),
        "{epochs} epochs refused with the wrong panic: {msg}"
    );
}

#[test]
fn exactly_one_key_lifetime_still_simulates_every_scheme() {
    for kes in [
        KesScheme::HashWots,
        KesScheme::HashAnchored,
        KesScheme::MlDsa44,
    ] {
        let sim = simulate(&tiny(kes), 1, 2, 3);
        assert_eq!(
            slots(&sim),
            [1, 4, 5, 7, 9, 11, 12, 13, 14, 15, 16, 17, 18, 19, 21, 26, 31, 33, 34, 36, 38, 39],
            "{kes:?}"
        );
        let mut l = sim.genesis.ledger().unwrap();
        for b in &sim.blocks {
            l.apply_block(b).unwrap();
        }
        assert_eq!(l.tip(), sim.state.tip(), "{kes:?}");
    }
}

#[test]
fn one_epoch_past_the_lifetime_is_refused_up_front_every_scheme() {
    // Before the fix every scheme forged the whole lifetime first and
    // panicked at slot 40 on `expect("leader forges")`.
    for kes in [
        KesScheme::HashWots,
        KesScheme::HashAnchored,
        KesScheme::MlDsa44,
    ] {
        refused(&tiny(kes), 3, "does not rotate block-KES keys");
    }
    // A schedule that reaches KES mid-run is bound by the same key,
    // whose periods run from slot 0, not from the era's first slot.
    let mut p = tiny(KesScheme::HashWots);
    p.era_schedule = EraSchedule::from_eras(
        &[(0, Era::Classical), (20, Era::PqOnly)],
        KesScheme::HashWots,
    )
    .unwrap();
    refused(&p, 3, "does not rotate block-KES keys");
}

#[test]
fn unrepresentable_slot_count_is_refused_not_wrapped() {
    // (u64::MAX / 20 + 1) * 20 wraps to 4: before the fix a release
    // build returned a one-block chain for it, exit-clean.
    refused(
        &tiny(KesScheme::HashWots),
        u64::MAX / 20 + 1,
        "does not fit u64",
    );
}

#[test]
fn a_run_that_signs_nothing_with_kes_stays_ungated() {
    // Issue #323's rule, at simulator scale: a classical-only chain
    // has no KES period, and a run ending where its schedule's first
    // KES era begins never signs with the key either. Both forge past
    // the 40-slot lifetime, to the same slots.
    let mut classical = tiny(KesScheme::HashWots);
    classical.era_schedule = EraSchedule::always(Era::Classical, KesScheme::HashWots);
    let mut late = tiny(KesScheme::HashWots);
    late.era_schedule = EraSchedule::from_eras(
        &[(0, Era::Classical), (60, Era::PqOnly)],
        KesScheme::HashWots,
    )
    .unwrap();
    for p in [classical, late] {
        let sim = simulate(&p, 1, 3, 3);
        assert_eq!(slots(&sim).last(), Some(&59), "{:?}", slots(&sim));
        assert!(slots(&sim).contains(&40), "{:?}", slots(&sim));
    }
}
