//! Integration tests for the external monotonic anchor (SPEC §12,
//! issue #219): an image rollback of the local checkpoint must not
//! re-open a hash-KES one-time leaf, in the same period or across a
//! period boundary, and every doubt fails closed.
//!
//! The adapter here is the in-memory reference model, kept alive
//! across the simulated rollback exactly as a real external anchor
//! (separate signer, TPM/HSM counter, append-only witness) would be:
//! the rollback rewrites only the node's local checkpoint file. These
//! tests pin the forger's side of the contract, not any production
//! adapter's atomicity or durability.

use std::fs;
use std::sync::{Arc, Barrier};

use tesseract::anchor::{AnchorError, HighWater, InMemorySignerAnchor, SignerMonotonicAnchor};
use tesseract::checkpoint::CheckpointStore;
use tesseract::forge::Forger;
use tesseract::ledger::Ledger;
use tesseract::params::{KesScheme, Params};

fn temp_store(name: &str, params: &Params) -> CheckpointStore {
    let dir =
        std::env::temp_dir().join(format!("tesseract-anchor-it-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    CheckpointStore::new(
        dir.join("kes.ckpt"),
        params.max_kes_periods,
        params.slots_per_kes_period,
    )
}

fn params() -> Params {
    Params::small().with_kes(KesScheme::HashWots)
}

/// An anchor enrolled for the pool `seed` derives, with its first key.
fn enrolled(params: &Params, seed: &[u8; 32]) -> Arc<InMemorySignerAnchor> {
    let pool = Forger::new(seed, params);
    Arc::new(InMemorySignerAnchor::new(
        pool.pool_id(),
        pool.kes_public_key(),
    ))
}

fn signer(params: &Params, seed: &[u8; 32]) -> [u8; 32] {
    Forger::new(seed, params).pool_id()
}

fn setup(
    params: &Params,
    seed: &[u8; 32],
    store: CheckpointStore,
    anchor: &Arc<InMemorySignerAnchor>,
) -> (Ledger, Forger) {
    let mut ledger = Ledger::new(params.clone(), [42; 32]);
    let mut pool = Forger::restored_with_anchor(seed, params, store, anchor.clone()).unwrap();
    pool.register(&mut ledger, 100).unwrap();
    pool.commit(&mut ledger, 0, None).unwrap();
    pool.commit(&mut ledger, 1, None).unwrap();
    (ledger, pool)
}

/// The first `n` lead slots in KES `period` at or after `from`.
fn leads(
    ledger: &mut Ledger,
    pool: &Forger,
    p: &Params,
    period: u32,
    from: u64,
    n: usize,
) -> Vec<u64> {
    let out: Vec<u64> = (from..from + 10_000)
        .filter(|&s| p.kes_period_of(s) == Some(period) && pool.check_leader(ledger, s).is_some())
        .take(n)
        .collect();
    assert_eq!(out.len(), n, "period {period} has {n} leads from {from}");
    out
}

fn at(p: &Params, slot: u64) -> HighWater {
    HighWater {
        period: p.kes_period_of(slot).unwrap(),
        offset: p.slot_in_kes_period(slot),
    }
}

#[test]
fn same_period_rollback_cannot_resign_and_future_signing_works() {
    let p = params();
    let seed = [61; 32];
    let store = temp_store("same", &p);
    let anchor = enrolled(&p, &seed);
    let key = Forger::new(&seed, &p).kes_public_key();

    let (mut ledger, mut pool) = setup(&p, &seed, store.clone(), &anchor);
    let slots = leads(&mut ledger, &pool, &p, 0, 0, 4);
    assert!(pool.forge(&mut ledger, slots[0], b"a").is_some());
    let snapshot = fs::read(store.path()).unwrap();
    for &s in &slots[1..3] {
        assert!(pool.forge(&mut ledger, s, b"original").is_some());
    }
    assert_eq!(
        anchor.high_water(&signer(&p, &seed), &key).unwrap(),
        Some(at(&p, slots[2]))
    );

    // Image rollback: local file returns to the older valid checkpoint;
    // the anchor, outside the image, does not.
    fs::write(store.path(), &snapshot).unwrap();
    let (mut ledger2, mut pool2) = setup(&p, &seed, store.clone(), &anchor);
    // Fast-forwarded to the mark, locally persisted too.
    assert_eq!(
        store.load().unwrap().unwrap().last_signed,
        Some(at(&p, slots[2]).offset)
    );
    for &s in &slots[..3] {
        assert!(
            pool2
                .forge(&mut ledger2, s, b"different-after-restore")
                .is_none(),
            "released slot {s} must stay burned"
        );
    }
    // Normal future signing still works and advances both states.
    assert!(pool2.forge(&mut ledger2, slots[3], b"future").is_some());
    assert_eq!(
        anchor.high_water(&signer(&p, &seed), &key).unwrap(),
        Some(at(&p, slots[3]))
    );
}

#[test]
fn cross_period_rollback_cannot_reopen_the_later_period() {
    let p = params();
    let seed = [71; 32];
    let store = temp_store("cross", &p);
    let anchor = enrolled(&p, &seed);

    let (mut ledger, mut pool) = setup(&p, &seed, store.clone(), &anchor);
    let p0 = leads(&mut ledger, &pool, &p, 0, 0, 2);
    let p1 = leads(&mut ledger, &pool, &p, 1, p.slots_per_kes_period, 3);
    assert!(pool.forge(&mut ledger, p0[0], b"a").is_some());
    let snapshot = fs::read(store.path()).unwrap();
    assert_eq!(store.load().unwrap().unwrap().period, 0);
    assert!(pool.forge(&mut ledger, p0[1], b"original").is_some());
    for &s in &p1[..2] {
        assert!(pool.forge(&mut ledger, s, b"original").is_some());
    }

    // Roll the image back across the period boundary, to period 0.
    fs::write(store.path(), &snapshot).unwrap();
    let (mut ledger2, mut pool2) = setup(&p, &seed, store.clone(), &anchor);
    assert_eq!(store.load().unwrap().unwrap().period, 1);
    // Neither the rest of period 0 nor the released period-1 slots
    // re-open, each attempted over a distinct body.
    assert!(pool2.forge(&mut ledger2, p0[1], b"different").is_none());
    for &s in &p1[..2] {
        assert!(pool2.forge(&mut ledger2, s, b"different").is_none());
    }
    assert!(pool2.forge(&mut ledger2, p1[2], b"future").is_some());
}

#[test]
fn unavailable_anchor_releases_nothing() {
    let p = params();
    let seed = [81; 32];
    let store = temp_store("unavail", &p);
    let anchor = enrolled(&p, &seed);
    let key = Forger::new(&seed, &p).kes_public_key();
    let (mut ledger, mut pool) = setup(&p, &seed, store.clone(), &anchor);
    let slots = leads(&mut ledger, &pool, &p, 0, 0, 2);
    assert!(pool.forge(&mut ledger, slots[0], b"a").is_some());
    let local = store.load().unwrap().unwrap();

    anchor.set_available(false);
    assert!(pool.forge(&mut ledger, slots[1], b"b").is_none());
    // Startup against an unavailable anchor is refused too.
    assert!(Forger::restored_with_anchor(&seed, &p, store.clone(), anchor.clone()).is_err());
    anchor.set_available(true);
    // Nothing was reserved or checkpointed for the refused slot, so it
    // is still signable once the anchor returns.
    assert_eq!(
        anchor.high_water(&signer(&p, &seed), &key).unwrap(),
        Some(at(&p, slots[0]))
    );
    assert_eq!(store.load().unwrap().unwrap(), local);
    assert!(pool.forge(&mut ledger, slots[1], b"b").is_some());
}

#[test]
fn wrong_key_and_unsafe_mismatch_fail_closed() {
    let p = params();
    let seed = [91; 32];
    let store = temp_store("mismatch", &p);

    // Anchor enrolled for another pool, and one for this pool whose
    // current key is not the supplied one.
    let other = enrolled(&p, &[92; 32]);
    assert!(Forger::restored_with_anchor(&seed, &p, store.clone(), other).is_err());
    let wrong_key = Arc::new(InMemorySignerAnchor::new(
        signer(&p, &seed),
        Forger::new(&[92; 32], &p).kes_public_key(),
    ));
    assert!(Forger::restored_with_anchor(&seed, &p, store.clone(), wrong_key).is_err());

    // Signed history an anchor never reserved (unanchored run first):
    // neither a fresh anchor nor one behind the checkpoint is trusted.
    let mut ledger = Ledger::new(p.clone(), [42; 32]);
    let mut pool = Forger::restored(&seed, &p, store.clone()).unwrap();
    pool.register(&mut ledger, 100).unwrap();
    pool.commit(&mut ledger, 0, None).unwrap();
    let slots = leads(&mut ledger, &pool, &p, 0, 0, 2);
    assert!(pool.forge(&mut ledger, slots[1], b"unanchored").is_some());

    let fresh = enrolled(&p, &seed);
    assert!(Forger::restored_with_anchor(&seed, &p, store.clone(), fresh).is_err());
    let behind = enrolled(&p, &seed);
    behind
        .reserve(
            &signer(&p, &seed),
            &Forger::new(&seed, &p).kes_public_key(),
            at(&p, slots[0]),
        )
        .unwrap();
    assert!(Forger::restored_with_anchor(&seed, &p, store.clone(), behind).is_err());

    // ML-DSA has no one-time keys: asking for an anchor is an error,
    // not a silently unanchored forger.
    let ml = Params::small().with_kes(KesScheme::MlDsa44);
    assert!(Forger::restored_with_anchor(
        &seed,
        &ml,
        temp_store("mldsa", &ml),
        enrolled(&p, &seed)
    )
    .is_err());
}

#[test]
fn cloned_signers_cannot_both_reserve_the_same_offset() {
    let p = params();
    let seed = [101; 32];
    let anchor = enrolled(&p, &seed);
    // Two clones of one image: same key, separate local checkpoints,
    // one external anchor. Both start before either signs.
    let (ledger_a, pool_a) = setup(&p, &seed, temp_store("clone-a", &p), &anchor);
    let (ledger_b, pool_b) = setup(&p, &seed, temp_store("clone-b", &p), &anchor);
    let mut probe = Ledger::new(p.clone(), [42; 32]);
    let mut probe_pool = Forger::new(&seed, &p);
    probe_pool.register(&mut probe, 100).unwrap();
    probe_pool.commit(&mut probe, 0, None).unwrap();
    let slot = leads(&mut probe, &probe_pool, &p, 0, 0, 1)[0];

    let barrier = Arc::new(Barrier::new(2));
    let wins: usize = std::thread::scope(|s| {
        let mut handles = Vec::new();
        for (mut ledger, mut pool) in [(ledger_a, pool_a), (ledger_b, pool_b)] {
            let b = barrier.clone();
            handles.push(s.spawn(move || {
                b.wait();
                pool.forge(&mut ledger, slot, b"clone").is_some()
            }));
        }
        handles
            .into_iter()
            .map(|h| h.join().unwrap() as usize)
            .sum()
    });
    assert_eq!(wins, 1, "exactly one clone may release the slot");
}

#[test]
fn rotation_enrolls_the_successor_on_the_same_anchor_only() {
    let p = params();
    let seed = [111; 32];
    let store = temp_store("rotate", &p);
    let anchor = enrolled(&p, &seed);
    let old_key = Forger::new(&seed, &p).kes_public_key();
    let (mut ledger, mut pool) = setup(&p, &seed, store.clone(), &anchor);
    let slots = leads(&mut ledger, &pool, &p, 0, 0, 1);
    assert!(pool.forge(&mut ledger, slots[0], b"a").is_some());

    // Plain rotation around the external history is refused.
    assert!(pool.rotate_kes(&mut ledger, &[112; 32], 0, None).is_err());

    let new_key = tesseract::kes::KesKey::generate(
        KesScheme::HashWots,
        &[112; 32],
        p.max_kes_periods,
        p.slots_per_kes_period,
    )
    .public_key();
    pool.rotate_kes_anchored(&mut ledger, &[112; 32], 0, None)
        .unwrap();
    assert_eq!(pool.kes_public_key(), new_key);
    let history = anchor.key_history(&signer(&p, &seed)).unwrap();
    assert_eq!(
        history.iter().map(|e| e.key).collect::<Vec<_>>(),
        vec![old_key, new_key]
    );
    assert_eq!(
        anchor.high_water(&signer(&p, &seed), &new_key).unwrap(),
        None
    );
    // The old key is refused for signing by the anchor itself.
    assert_eq!(
        anchor.reserve(&signer(&p, &seed), &old_key, at(&p, slots[0])),
        Err(AnchorError::NotCurrentKey)
    );
}

#[test]
fn recovery_rotation_cannot_reuse_a_kes_key_this_forger_has_held() {
    let p = params();
    let seed = [121; 32];
    let store = temp_store("rotate-reuse", &p);
    let anchor = enrolled(&p, &seed);
    let (mut ledger, mut pool) = setup(&p, &seed, store.clone(), &anchor);
    let slots = leads(&mut ledger, &pool, &p, 0, 0, 2);
    let rotated_key = |s: &[u8; 32]| {
        tesseract::kes::KesKey::generate(
            KesScheme::HashWots,
            s,
            p.max_kes_periods,
            p.slots_per_kes_period,
        )
        .public_key()
    };

    // Rotate onto a genuinely new key and release one signature.
    let key_a = rotated_key(&[122; 32]);
    pool.rotate_kes_anchored(&mut ledger, &[122; 32], 0, None)
        .unwrap();
    assert!(pool.forge(&mut ledger, slots[0], b"original").is_some());
    assert_eq!(
        anchor.high_water(&signer(&p, &seed), &key_a).unwrap(),
        Some(at(&p, slots[0]))
    );

    // Reusing that rotation seed must not reset the checkpoint around a
    // key whose one-time leaf was already released.
    assert_eq!(
        pool.rotate_kes_anchored(&mut ledger, &[122; 32], 0, None),
        Err(tesseract::ledger::Error::KesKeyReused)
    );
    assert_eq!(pool.kes_public_key(), key_a);
    assert!(pool
        .forge(&mut ledger, slots[0], b"different-after-seed-reuse")
        .is_none());
    assert!(pool.forge(&mut ledger, slots[1], b"future").is_some());

    // Nor can the forger rotate away and later rotate back to key A.
    let key_b = rotated_key(&[123; 32]);
    pool.rotate_kes_anchored(&mut ledger, &[123; 32], 0, None)
        .unwrap();
    assert_eq!(
        pool.rotate_kes_anchored(&mut ledger, &[122; 32], 0, None),
        Err(tesseract::ledger::Error::KesKeyReused)
    );
    assert_eq!(pool.kes_public_key(), key_b);
}

#[test]
fn plain_rotation_reuse_is_refused_and_a_failed_rotation_does_not_poison_the_key() {
    let p = params();
    let rotated_key = |s: &[u8; 32]| {
        tesseract::kes::KesKey::generate(
            KesScheme::HashWots,
            s,
            p.max_kes_periods,
            p.slots_per_kes_period,
        )
        .public_key()
    };

    // The unanchored entry point carries the same #224 refusal, named.
    let mut ledger = Ledger::new(p.clone(), [42; 32]);
    let mut pool = Forger::new(&[124; 32], &p);
    pool.register(&mut ledger, 100).unwrap();
    pool.rotate_kes(&mut ledger, &[125; 32], 0, None).unwrap();
    assert_eq!(
        pool.rotate_kes(&mut ledger, &[125; 32], 0, None),
        Err(tesseract::ledger::Error::KesKeyReused)
    );
    assert_eq!(pool.kes_public_key(), rotated_key(&[125; 32]));

    // A rotation refused before enrollment never held the new key: an
    // unavailable anchor, and a ledger that does not know the pool, both
    // leave the same seed usable for the correct retry (issue #233).
    let seed = [126; 32];
    let store = temp_store("rotate-retry", &p);
    let anchor = enrolled(&p, &seed);
    let (mut ledger, mut pool) = setup(&p, &seed, store, &anchor);
    let key_c = rotated_key(&[127; 32]);
    anchor.set_available(false);
    assert!(pool
        .rotate_kes_anchored(&mut ledger, &[127; 32], 0, None)
        .is_err());
    anchor.set_available(true);
    let mut empty = Ledger::new(p.clone(), [42; 32]);
    assert!(pool
        .rotate_kes_anchored(&mut empty, &[127; 32], 0, None)
        .is_err());
    assert_eq!(anchor.key_history(&signer(&p, &seed)).unwrap().len(), 1);
    pool.rotate_kes_anchored(&mut ledger, &[127; 32], 0, None)
        .unwrap();
    assert_eq!(pool.kes_public_key(), key_c);
}
