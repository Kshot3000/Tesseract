//! Issue #359: rotation under ledger KES parameter drift. Issue #355 preflighted
//! `forge`, but `rotate_kes` / `rotate_kes_anchored` generated the
//! successor from the forger's own scheme and tree parameters and
//! adopted it under whatever ledger it was handed. Adoption is the
//! irreversible step — the old key is dropped, the certificate
//! counter advances, and an anchored enrollment burns the old key
//! externally — yet every later KES forge on that ledger is refused
//! by #355's own preflight. Honest-operator liveness only: no
//! verifier accepted anything new.

use std::fs;
use std::sync::Arc;

use tesseract::anchor::{InMemorySignerAnchor, SignerMonotonicAnchor};
use tesseract::checkpoint::CheckpointStore;
use tesseract::forge::Forger;
use tesseract::kes;
use tesseract::ledger::Ledger;
use tesseract::params::{Era, EraSchedule, KesScheme, Params};

fn params(scheme: KesScheme) -> Params {
    let mut p = Params::small().with_eras(EraSchedule::always(Era::PqOnly, scheme));
    p.slots_per_epoch = 256;
    p.slots_per_kes_period = 8;
    p.max_kes_periods = 8;
    p
}

/// A pool registered on a ledger of its own parameters. A drifted
/// view is that ledger with its parameters replaced: the pool and
/// its certificates are known there, as they would be on a node
/// whose configuration drifted from the pool's.
fn setup(seed: u8, p: &Params) -> (Ledger, Forger) {
    let mut ledger = Ledger::new(p.clone(), [3; 32]);
    let mut pool = Forger::new(&[seed; 32], p);
    pool.register(&mut ledger, 100).unwrap();
    pool.prepare_commitment(0, p.slots_per_epoch);
    (ledger, pool)
}

fn drifted(ledger: &Ledger, p: Params) -> Ledger {
    let mut l = ledger.clone();
    l.params = p;
    l
}

#[test]
fn scheme_drift_refuses_rotation_untouched() {
    for (seed, own, other) in [
        (11, KesScheme::HashWots, KesScheme::MlDsa44),
        (12, KesScheme::MlDsa44, KesScheme::HashWots),
        // The hash constructions share a key type, but not a chain
        // (issue #355): neither cross case is a flow to keep.
        (13, KesScheme::HashWots, KesScheme::HashAnchored),
        (14, KesScheme::HashAnchored, KesScheme::HashWots),
    ] {
        let own = params(own);
        let (mut ledger, mut pool) = setup(seed, &own);
        let old = pool.kes_public_key();
        let mut wrong = drifted(&ledger, params(other));
        assert!(pool.rotate_kes(&mut wrong, &[99; 32], 0, None).is_err());
        assert_eq!(pool.kes_public_key(), old, "the old key must survive");
        // The refusal held nothing: the same seed rotates on the
        // pool's own parameters.
        pool.rotate_kes(&mut ledger, &[99; 32], 0, None).unwrap();
        assert_ne!(pool.kes_public_key(), old);
    }
}

#[test]
fn shape_drift_refuses_rotation_untouched() {
    let own = params(KesScheme::HashWots);
    let mut wide = own.clone();
    wide.slots_per_kes_period = 16;
    let mut short = own.clone();
    short.max_kes_periods = 4;
    let own_ml = params(KesScheme::MlDsa44);
    let mut short_ml = own_ml.clone();
    short_ml.max_kes_periods = 4;

    for (seed, own, wrong_p) in [
        (21, own.clone(), wide),
        (22, own, short),
        (23, own_ml, short_ml),
    ] {
        let (mut ledger, mut pool) = setup(seed, &own);
        let old = pool.kes_public_key();
        let mut wrong = drifted(&ledger, wrong_p);
        assert!(pool.rotate_kes(&mut wrong, &[98; 32], 0, None).is_err());
        assert_eq!(pool.kes_public_key(), old);
        pool.rotate_kes(&mut ledger, &[98; 32], 0, None).unwrap();
        assert_ne!(pool.kes_public_key(), old);
    }
}

#[test]
fn anchored_drift_enrolls_nothing() {
    // The anchored enrollment is the commit point that burns the
    // old key externally, so the drift refusal must land before it.
    let p = params(KesScheme::HashWots);
    let seed = [31; 32];
    let first = Forger::new(&seed, &p);
    let anchor = Arc::new(InMemorySignerAnchor::new(
        first.pool_id(),
        first.kes_public_key(),
    ));
    let dir = std::env::temp_dir().join(format!("tesseract-rotation-drift-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let store = CheckpointStore::new(
        dir.join("kes.ckpt"),
        p.max_kes_periods,
        p.slots_per_kes_period,
    );
    let mut ledger = Ledger::new(p.clone(), [3; 32]);
    let mut pool = Forger::restored_with_anchor(&seed, &p, store, anchor.clone()).unwrap();
    pool.register(&mut ledger, 100).unwrap();
    let old = pool.kes_public_key();

    let mut wide = p.clone();
    wide.slots_per_kes_period = 16;
    let mut wrong = drifted(&ledger, wide);
    assert!(pool
        .rotate_kes_anchored(&mut wrong, &[97; 32], 0, None)
        .is_err());
    assert_eq!(pool.kes_public_key(), old);
    assert_eq!(anchor.key_history(&pool.pool_id()).unwrap().len(), 1);

    pool.rotate_kes_anchored(&mut ledger, &[97; 32], 0, None)
        .unwrap();
    assert_eq!(anchor.key_history(&pool.pool_id()).unwrap().len(), 2);
}

#[test]
fn matching_verifier_valid_and_classical_rotations_still_work() {
    let own = params(KesScheme::HashWots);

    // Matching parameters: the successor forges and verifies.
    let (mut ledger, mut pool) = setup(41, &own);
    pool.rotate_kes(&mut ledger, &[96; 32], 0, None).unwrap();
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
    let (ledger, mut pool) = setup(42, &own);
    let mut ledger = drifted(&ledger, same_depth.clone());
    pool.rotate_kes(&mut ledger, &[95; 32], 0, None).unwrap();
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
    let (ledger, mut pool) = setup(43, &own_ml);
    let mut ledger = drifted(&ledger, wide_ml.clone());
    pool.rotate_kes(&mut ledger, &[94; 32], 0, None).unwrap();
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
    let (ledger, mut pool) = setup(44, &own);
    let mut ledger = drifted(&ledger, classical);
    let old = pool.kes_public_key();
    pool.rotate_kes(&mut ledger, &[93; 32], 0, None).unwrap();
    assert_ne!(pool.kes_public_key(), old);
}
