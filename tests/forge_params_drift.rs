//! Issue #355: a forger must refuse ledger KES parameters its key was not built
//! to sign under before touching the forward-only key. `forge` used
//! to evolve first: a construction mismatch or an offset past the
//! key's own slots was refused only by `sign`, after earlier periods
//! were erased, and a tree-shape or declared-lifetime mismatch
//! returned a header the KES verifier refuses, spending the key the
//! same way. Honest-operator liveness only: no verifier accepted
//! anything new.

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

fn pool(seed: u8, p: &Params) -> Forger {
    let mut pool = Forger::new(&[seed; 32], p);
    pool.prepare_commitment(0, p.slots_per_epoch);
    pool
}

/// A period-0 forge on the pool's own parameters: succeeding after a
/// refused later slot proves the refusal left the key in period 0.
fn early_still_forges(pool: &mut Forger, own: &Params) {
    let mut ledger = Ledger::new(own.clone(), [3; 32]);
    let header = pool
        .forge(&mut ledger, 3, b"txs")
        .expect("the refused slot must not have spent the key");
    assert!(header.kes_sig.is_some());
}

#[test]
fn scheme_mismatch_keeps_the_key() {
    // Hash key, ML-DSA ledger (and the reverse): slot 16 is period 2,
    // and pre-fix `sign` refused the construction only after the key
    // had evolved there.
    for (seed, own, other) in [
        (11, KesScheme::HashWots, KesScheme::MlDsa44),
        (12, KesScheme::MlDsa44, KesScheme::HashWots),
        // The hash constructions share a key type, but not a chain:
        // a WOTS+ forger's certificates are for scheme 0x03 and it
        // cannot even register on an anchored ledger (`register`
        // finds no anchor), and an anchored forger's are for 0x07.
        // Pre-fix both signed headers no certificate of theirs
        // covers. The scheme the key was built for is the scheme.
        (13, KesScheme::HashWots, KesScheme::HashAnchored),
        (14, KesScheme::HashAnchored, KesScheme::HashWots),
    ] {
        let own = params(own);
        let mut pool = pool(seed, &own);
        let mut ledger = Ledger::new(params(other), [3; 32]);
        assert!(pool.forge(&mut ledger, 16, b"txs").is_none());
        early_still_forges(&mut pool, &own);
    }
}

#[test]
fn shape_drift_keeps_the_key() {
    let own = params(KesScheme::HashWots);

    // Ledger period wider than the key's: slot 24 is period 1,
    // offset 8, which an 8-slot key cannot sign. Pre-fix the key
    // evolved to period 1 before the offset was refused.
    let mut wide = own.clone();
    wide.slots_per_kes_period = 16;
    let mut pool1 = pool(21, &own);
    assert!(pool1
        .forge(&mut Ledger::new(wide.clone(), [3; 32]), 24, b"txs")
        .is_none());
    early_still_forges(&mut pool1, &own);

    // Same wide ledger, offset in range: pre-fix this returned a
    // header whose bottom path is a level short of what the verifier
    // demands.
    let mut pool2 = pool(22, &own);
    assert!(pool2
        .forge(&mut Ledger::new(wide, [3; 32]), 16, b"txs")
        .is_none());
    early_still_forges(&mut pool2, &own);

    // Top-tree depth mismatch: an 8-period key under a 4-period
    // ledger signs paths the verifier refuses on length.
    let mut short = own.clone();
    short.max_kes_periods = 4;
    let mut pool3 = pool(23, &own);
    assert!(pool3
        .forge(&mut Ledger::new(short, [3; 32]), 16, b"txs")
        .is_none());
    early_still_forges(&mut pool3, &own);

    // Same depth, past the declared lifetime (issue #317's bound):
    // slot 40 is period 5 of a 5-period ledger, which the 8-period
    // key could sign and every verifier refuses.
    let mut truncated = own.clone();
    truncated.max_kes_periods = 5;
    let mut pool4 = pool(24, &own);
    assert!(pool4
        .forge(&mut Ledger::new(truncated, [3; 32]), 40, b"txs")
        .is_none());
    early_still_forges(&mut pool4, &own);

    // The ML-DSA key has a top tree too.
    let own_ml = params(KesScheme::MlDsa44);
    let mut short_ml = own_ml.clone();
    short_ml.max_kes_periods = 4;
    let mut pool5 = pool(25, &own_ml);
    assert!(pool5
        .forge(&mut Ledger::new(short_ml, [3; 32]), 16, b"txs")
        .is_none());
    early_still_forges(&mut pool5, &own_ml);
}

#[test]
fn matching_and_verifier_valid_parameters_still_forge() {
    let own = params(KesScheme::HashWots);
    let mut pool1 = pool(31, &own);
    let header = pool1
        .forge(&mut Ledger::new(own.clone(), [3; 32]), 11, b"txs")
        .unwrap();
    assert!(kes::verify_any(
        &own,
        &pool1.kes_public_key(),
        1,
        3,
        &header.body.signed_bytes(),
        header.kes_sig.as_ref().unwrap(),
    ));

    // Depth, not exact equality (issue #349): 5 and 8 periods share
    // depth 3, as do 5 and 8 slots, so a same-depth ledger in range
    // is what the verifier intentionally accepts.
    let mut same_depth = own.clone();
    same_depth.max_kes_periods = 5;
    same_depth.slots_per_kes_period = 5;
    let mut pool2 = pool(32, &own);
    let header = pool2
        .forge(&mut Ledger::new(same_depth.clone(), [3; 32]), 7, b"txs")
        .unwrap();
    assert!(kes::verify_any(
        &same_depth,
        &pool2.kes_public_key(),
        1,
        2,
        &header.body.signed_bytes(),
        header.kes_sig.as_ref().unwrap(),
    ));

    // An ML-DSA key has no slots per period (`KesKey::generate`
    // ignores them; the ledger's period length only maps the slot to
    // a period), so a wider ledger period is not drift for it.
    let own_ml = params(KesScheme::MlDsa44);
    let mut wide_ml = own_ml.clone();
    wide_ml.slots_per_kes_period = 16;
    let mut pool3 = pool(33, &own_ml);
    let header = pool3
        .forge(&mut Ledger::new(wide_ml.clone(), [3; 32]), 16, b"txs")
        .unwrap();
    assert!(kes::verify_any(
        &wide_ml,
        &pool3.kes_public_key(),
        1,
        0,
        &header.body.signed_bytes(),
        header.kes_sig.as_ref().unwrap(),
    ));
}

#[test]
fn classical_headers_stay_ungated_by_kes_parameters() {
    // Issue #323: the preflight belongs to the schemes that sign
    // with the key. A classical header on a ledger whose KES
    // parameters are nothing like the key's still forges, and does
    // not spend the key.
    let own = params(KesScheme::HashWots);
    let mut classical = own
        .clone()
        .with_eras(EraSchedule::always(Era::Classical, KesScheme::MlDsa44));
    classical.max_kes_periods = 1;
    classical.slots_per_kes_period = 16;
    let mut pool = pool(41, &own);
    let header = pool
        .forge(&mut Ledger::new(classical, [3; 32]), 64, b"txs")
        .expect("a classical header needs no KES key");
    assert!(header.kes_sig.is_none() && header.classical_sig.is_some());
    early_still_forges(&mut pool, &own);
}
