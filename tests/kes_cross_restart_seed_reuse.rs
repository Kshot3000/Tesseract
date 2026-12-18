//! Cross-restart seed-reuse boundary for a storeless forger (SPEC §12,
//! issue #231): the one state the #233 histories do not reach.
//!
//! Issue #224's refusal consults the keys the forger has held; issue
//! #233 carried that history across restart in the persisted local
//! record and on the external anchor (pinned in
//! `tests/kes_key_history.rs` and `tests/monotonic_anchor.rs`). A
//! storeless forger — `Forger::new`, no checkpoint store, no anchor —
//! keeps the history in memory alone, so a fresh process-equivalent
//! forger built from the same pool seed holds only its initial key.
//! This pin measures that boundary on the block forger's rotation
//! path, exactly as observed; it changes no behaviour.
//!
//! Separate forger instances on separate ledgers stand in for
//! separate processes, the modelling the #233 pins use. Nothing here
//! is a claim about a production store or adapter.

use tesseract::forge::Forger;
use tesseract::kes::KesKey;
use tesseract::ledger::{Error, Ledger};
use tesseract::params::{KesScheme, Params};

fn params() -> Params {
    Params::small().with_kes(KesScheme::HashWots)
}

/// A registered, committed storeless pool on a fresh ledger.
fn on_ledger(p: &Params, seed: &[u8; 32]) -> (Ledger, Forger) {
    let mut ledger = Ledger::new(p.clone(), [42; 32]);
    let mut pool = Forger::new(seed, p);
    pool.register(&mut ledger, 100).unwrap();
    pool.commit(&mut ledger, 0, None).unwrap();
    pool.commit(&mut ledger, 1, None).unwrap();
    (ledger, pool)
}

/// The first slot in KES period 0 where the pool leads.
fn first_period0_lead(ledger: &mut Ledger, pool: &Forger, p: &Params) -> u64 {
    (0..10_000)
        .find(|&s| p.kes_period_of(s) == Some(0) && pool.check_leader(ledger, s).is_some())
        .expect("a period-0 lead")
}

#[test]
fn storeless_restart_reopens_a_released_rotation_position() {
    let p = params();
    let seed = [131; 32];
    let rot: [u8; 32] = [132; 32];
    let key_b = KesKey::generate(
        KesScheme::HashWots,
        &rot,
        p.max_kes_periods,
        p.slots_per_kes_period,
    )
    .public_key();

    // First process: a storeless forger rotates A -> B and releases a
    // signature at one (period, offset) over the original body.
    let (mut l1, mut pool1) = on_ledger(&p, &seed);
    let slot = first_period0_lead(&mut l1, &pool1, &p);
    pool1.rotate_kes(&mut l1, &rot, 0, None).unwrap();
    assert_eq!(pool1.kes_public_key(), key_b);
    let h1 = pool1
        .forge(&mut l1, slot, b"original")
        .expect("first release forges");

    // CONTROL (in-process, issue #224): the same forger refuses to
    // rotate to B's seed again, and the released position stays shut.
    assert_eq!(
        pool1.rotate_kes(&mut l1, &rot, 0, None),
        Err(Error::KesKeyReused)
    );
    assert!(pool1
        .forge(&mut l1, slot, b"different-in-process")
        .is_none());

    // FRESH STATE (the boundary): an independent storeless forger from
    // the same pool seed — the process-equivalent of a restart with no
    // store and no anchor — holds only its initial key, never B.
    let (mut l2, mut pool2) = on_ledger(&p, &seed);
    assert_ne!(pool2.kes_public_key(), key_b);

    // Observed: its rotation to B's seed is NOT refused — B is not in
    // the fresh history — and it re-signs the exact released position
    // over a different body.
    pool2.rotate_kes(&mut l2, &rot, 0, None).unwrap();
    assert_eq!(pool2.kes_public_key(), key_b);
    let h2 = pool2
        .forge(&mut l2, slot, b"different-after-restart")
        .expect("fresh forger re-signs the released position (observed)");

    // Re-opening, by the model's definition: a second, distinct
    // signature under key B at the same (period, offset), and both
    // signatures verify under that path's verifier.
    let period = p.kes_period_of(slot).unwrap();
    let offset = p.slot_in_kes_period(slot);
    let s1 = h1.kes_sig.as_ref().expect("hash-KES signature");
    let s2 = h2.kes_sig.as_ref().expect("hash-KES signature");
    assert_ne!(s1, s2);
    assert!(tesseract::kes::verify_any(
        &p,
        &key_b,
        period,
        offset,
        &h1.body.signed_bytes(),
        s1
    ));
    assert!(tesseract::kes::verify_any(
        &p,
        &key_b,
        period,
        offset,
        &h2.body.signed_bytes(),
        s2
    ));
}
