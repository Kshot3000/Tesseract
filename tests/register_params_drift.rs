//! Issue #419: `Forger::register` under ledger KES parameter drift. Issue
//! #355 preflighted `forge` and issue #359 rotation, but genesis
//! registration applied the forger's own certificates to whatever
//! ledger it was handed: a drifted ledger accepted the pool and
//! its stake even though every later KES forge there is refused
//! by #355's own preflight (or no certificate covers the ledger's
//! construction). Honest-operator liveness only: no verifier
//! accepted anything new.

use tesseract::forge::Forger;
use tesseract::kes;
use tesseract::ledger::{Error, Ledger};
use tesseract::params::{Era, EraSchedule, KesScheme, Params};

fn params(scheme: KesScheme) -> Params {
    let mut p = Params::small().with_eras(EraSchedule::always(Era::PqOnly, scheme));
    p.slots_per_epoch = 256;
    p.slots_per_kes_period = 8;
    p.max_kes_periods = 8;
    p
}

/// A drifted registration is refused with the rotation error,
/// leaves the ledger empty, and holds nothing: the same forger
/// still registers on its own parameters.
fn refused_untouched(pool: &mut Forger, own: &Params, wrong: Params) {
    let mut ledger = Ledger::new(wrong, [3; 32]);
    assert_eq!(
        pool.register(&mut ledger, 100),
        Err(Error::KesParamsMismatch)
    );
    assert_eq!(ledger.stake_for(&pool.pool_id(), 0), (0, 0));
    let mut ledger = Ledger::new(own.clone(), [3; 32]);
    pool.register(&mut ledger, 100).unwrap();
    assert_eq!(ledger.stake_for(&pool.pool_id(), 0), (100, 100));
}

#[test]
fn scheme_drift_refuses_registration_untouched() {
    for (seed, own, other) in [
        (11, KesScheme::HashWots, KesScheme::MlDsa44),
        (12, KesScheme::MlDsa44, KesScheme::HashWots),
        // The hash constructions share a key type, but not a chain
        // (issue #355). The WOTS+ forger on an anchored ledger used
        // to meet `BadAnchor`; the drift itself is the refusal now.
        (13, KesScheme::HashWots, KesScheme::HashAnchored),
        (14, KesScheme::HashAnchored, KesScheme::HashWots),
    ] {
        let own = params(own);
        let mut pool = Forger::new(&[seed; 32], &own);
        refused_untouched(&mut pool, &own, params(other));
    }
}

#[test]
fn shape_drift_refuses_registration_untouched() {
    let own = params(KesScheme::HashWots);
    let mut wide = own.clone();
    wide.slots_per_kes_period = 16;
    let mut short = own.clone();
    short.max_kes_periods = 4;
    let own_ml = params(KesScheme::MlDsa44);
    let mut short_ml = own_ml.clone();
    short_ml.max_kes_periods = 4;

    for (seed, own, wrong) in [
        (21, own.clone(), wide),
        (22, own, short),
        (23, own_ml, short_ml),
    ] {
        let mut pool = Forger::new(&[seed; 32], &own);
        refused_untouched(&mut pool, &own, wrong);
    }
}

#[test]
fn zero_kes_period_refuses_registration_and_rotation() {
    // An ML-DSA key has no bottom tree, so the depth predicate
    // alone ignores the ledger's period length — but a zero
    // length maps no slot to a period at all
    // (`kes_period_of` is `None`), so no KES forge there can
    // stand. The shared preflight refuses it on both paths.
    let own = params(KesScheme::MlDsa44);
    let mut zero = own.clone();
    zero.slots_per_kes_period = 0;
    let mut pool = Forger::new(&[31; 32], &own);
    refused_untouched(&mut pool, &own, zero.clone());

    let mut ledger = Ledger::new(own.clone(), [3; 32]);
    let mut pool = Forger::new(&[32; 32], &own);
    pool.register(&mut ledger, 100).unwrap();
    let old = pool.kes_public_key();
    let mut wrong = ledger.clone();
    wrong.params = zero;
    assert_eq!(
        pool.rotate_kes(&mut wrong, &[99; 32], 0, None),
        Err(Error::KesParamsMismatch)
    );
    assert_eq!(pool.kes_public_key(), old, "the old key must survive");
    pool.rotate_kes(&mut ledger, &[99; 32], 0, None).unwrap();
    assert_ne!(pool.kes_public_key(), old);
}

#[test]
fn matching_verifier_valid_and_ungated_registrations_still_work() {
    let own = params(KesScheme::HashWots);

    // Matching parameters: the registered pool forges and verifies.
    let mut ledger = Ledger::new(own.clone(), [3; 32]);
    let mut pool = Forger::new(&[41; 32], &own);
    pool.register(&mut ledger, 100).unwrap();
    pool.prepare_commitment(0, own.slots_per_epoch);
    let header = pool.forge(&mut ledger, 11, b"txs").unwrap();
    assert!(kes::verify_any(
        &own,
        &pool.kes_public_key(),
        1,
        3,
        &header.body.signed_bytes(),
        header.kes_sig.as_ref().unwrap(),
    ));

    // Depth, not exact equality (issues #349, #355): 5 and 8 share
    // depth 3, so a same-depth ledger is what the verifier
    // intentionally accepts, in range.
    let mut same_depth = own.clone();
    same_depth.max_kes_periods = 5;
    same_depth.slots_per_kes_period = 5;
    let mut ledger = Ledger::new(same_depth.clone(), [3; 32]);
    let mut pool = Forger::new(&[42; 32], &own);
    pool.register(&mut ledger, 100).unwrap();
    pool.prepare_commitment(0, own.slots_per_epoch);
    let header = pool.forge(&mut ledger, 7, b"txs").unwrap();
    assert!(kes::verify_any(
        &same_depth,
        &pool.kes_public_key(),
        1,
        2,
        &header.body.signed_bytes(),
        header.kes_sig.as_ref().unwrap(),
    ));

    // An ML-DSA key has no slots per period, so a wider ledger
    // period is not drift for it (issue #355).
    let own_ml = params(KesScheme::MlDsa44);
    let mut wide_ml = own_ml.clone();
    wide_ml.slots_per_kes_period = 16;
    let mut ledger = Ledger::new(wide_ml.clone(), [3; 32]);
    let mut pool = Forger::new(&[43; 32], &own_ml);
    pool.register(&mut ledger, 100).unwrap();
    pool.prepare_commitment(0, own_ml.slots_per_epoch);
    let header = pool.forge(&mut ledger, 16, b"txs").unwrap();
    assert!(kes::verify_any(
        &wide_ml,
        &pool.kes_public_key(),
        1,
        0,
        &header.body.signed_bytes(),
        header.kes_sig.as_ref().unwrap(),
    ));

    // A schedule with no KES era stays ungated (issue #323): no
    // header there signs with the key, whatever its KES parameters
    // say.
    let mut classical = own
        .clone()
        .with_eras(EraSchedule::always(Era::Classical, KesScheme::MlDsa44));
    classical.max_kes_periods = 1;
    classical.slots_per_kes_period = 16;
    let mut ledger = Ledger::new(classical, [3; 32]);
    let mut pool = Forger::new(&[44; 32], &own);
    pool.register(&mut ledger, 100).unwrap();

    // Era coverage is not this check: a hybrid-only forger whose
    // KES matches still registers on a schedule that also names
    // classical and PQ-only eras it holds no certificate for.
    // Which eras a pool can serve stays the ledger's per-header
    // certificate rule, not a registration gate.
    let hybrid = own
        .clone()
        .with_eras(EraSchedule::always(Era::Hybrid, KesScheme::HashWots));
    let full = own.clone().with_eras(
        EraSchedule::from_eras(
            &[(0, Era::Classical), (64, Era::Hybrid), (128, Era::PqOnly)],
            KesScheme::HashWots,
        )
        .unwrap(),
    );
    let mut ledger = Ledger::new(full, [3; 32]);
    let mut pool = Forger::new(&[45; 32], &hybrid);
    pool.register(&mut ledger, 100).unwrap();
    assert_eq!(ledger.stake_for(&pool.pool_id(), 0), (100, 100));
}
