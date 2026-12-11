//! Issue #296: registration timing at the u64 edges. A wire commitment
//! epoch is unbounded, and neither the rule-7.1 deadline nor an opcert
//! activation slot may panic (debug) or wrap (release).
use tesseract::forge::Forger;
use tesseract::ledger::{Error, Ledger};
use tesseract::params::Params;

#[test]
fn far_future_commitment_is_early_not_an_overflow() {
    let mut l = Ledger::new(Params::small(), [42; 32]);
    // Exact deadline is far above u64, so timing passes and the horizon
    // is the refusal -- in both debug and release.
    assert_eq!(
        l.register_commitment(&[1; 32], u64::MAX, [7; 32], Some(0)),
        Err(Error::EarlyCommitment {
            target: u64::MAX,
            slot: 0
        })
    );
}

#[test]
fn commitment_timing_is_exact_past_u64() {
    // Sane-shaped extremes: stability < epoch, slot in epoch 1.
    let mut p = Params::small();
    p.slots_per_epoch = 1 << 63;
    p.nonce_cutoff = 1;
    p.stability_window = 100;
    let mut l = Ledger::new(p, [42; 32]);
    let id = l.register_pool(vec![1; 32], 1, None).unwrap();
    let s = u64::MAX - 10;
    // s+100 is past epoch 2's first slot (2^64 exactly): late for e=3.
    assert_eq!(
        l.register_commitment(&id, 3, [7; 32], Some(s)),
        Err(Error::LateCommitment {
            target: 3,
            slot: Some(s)
        })
    );
    // Same overflowing sum is well before e=5's deadline and e=5 is
    // exactly at the 4-epoch horizon from epoch 1: accepted.
    l.register_commitment(&id, 5, [7; 32], Some(s)).unwrap();
}

#[test]
fn opcert_activation_past_u64_is_refused_untouched() {
    let params = Params::small();
    let mut ledger = Ledger::new(params.clone(), [42; 32]);
    let mut pool = Forger::new(&[1; 32], &params);
    pool.register(&mut ledger, 100).unwrap();
    let id = pool.pool_id();
    let oc = pool.cold.issue_opcert(0x03, None, [2; 32], 1, 0);
    ledger.params.opcert_activation_delay = u64::MAX;
    // 1 + MAX would wrap to slot 0 (immediate) in release.
    assert_eq!(
        ledger.register_opcert(&id, oc.clone(), Some(1)),
        Err(Error::OpCertActivationOverflow)
    );
    // Nothing was queued: the same counter retries cleanly, and an
    // activation landing exactly on u64::MAX is representable.
    ledger.register_opcert(&id, oc, Some(0)).unwrap();
}
