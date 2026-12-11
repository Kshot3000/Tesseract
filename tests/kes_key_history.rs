//! Cross-restart / cross-clone KES seed reuse (SPEC §12, issue #233).
//!
//! PR #230 refused reuse only within one process. These tests pin the two
//! histories that replace that memory: the persisted local record (ordinary
//! restart; rollback-erasable, and labelled so) and the signer-scoped
//! external anchor (authoritative across clones and image rollback). The
//! anchor adapter is the in-memory reference model kept alive across the
//! simulated restarts and rollbacks, exactly as a real external anchor
//! would be; separate forger instances with separate local stores stand in
//! for separate processes, and no production adapter's atomicity,
//! durability, or separation is proved here.

use std::fs;
use std::sync::{Arc, Barrier};

use tesseract::anchor::{EnrolledKey, InMemorySignerAnchor, SignerMonotonicAnchor};
use tesseract::checkpoint::{CheckpointRecord, CheckpointStore};
use tesseract::forge::Forger;
use tesseract::hash::Hash;
use tesseract::hashkes::HashKesState;
use tesseract::ledger::{Error, Ledger};
use tesseract::params::{KesScheme, Params};

fn params() -> Params {
    Params::small().with_kes(KesScheme::HashWots)
}

fn temp_store(name: &str, p: &Params) -> CheckpointStore {
    let dir = std::env::temp_dir().join(format!(
        "tesseract-history-it-{name}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    CheckpointStore::new(
        dir.join("kes.ckpt"),
        p.max_kes_periods,
        p.slots_per_kes_period,
    )
}

fn enrolled(p: &Params, seed: &Hash) -> Arc<InMemorySignerAnchor> {
    let pool = Forger::new(seed, p);
    Arc::new(InMemorySignerAnchor::new(
        pool.pool_id(),
        pool.kes_public_key(),
    ))
}

fn rotated_key(p: &Params, seed: &Hash) -> Hash {
    tesseract::kes::KesKey::generate(
        KesScheme::HashWots,
        seed,
        p.max_kes_periods,
        p.slots_per_kes_period,
    )
    .public_key()
}

/// Register and commit an already-constructed forger on a fresh ledger.
fn on_ledger(p: &Params, mut pool: Forger) -> (Ledger, Forger) {
    let mut ledger = Ledger::new(p.clone(), [42; 32]);
    pool.register(&mut ledger, 100).unwrap();
    pool.commit(&mut ledger, 0, None).unwrap();
    pool.commit(&mut ledger, 1, None).unwrap();
    (ledger, pool)
}

fn leads(ledger: &mut Ledger, pool: &Forger, n: usize) -> Vec<u64> {
    let out: Vec<u64> = (0..10_000)
        .filter(|&s| pool.check_leader(ledger, s).is_some())
        .take(n)
        .collect();
    assert_eq!(out.len(), n);
    out
}

const A: Hash = [122; 32];
const B: Hash = [123; 32];
const C: Hash = [124; 32];

#[test]
fn restart_from_the_local_record_refuses_a_to_b_to_a() {
    let p = params();
    let seed = [121; 32];
    let store = temp_store("restart", &p);
    let (mut ledger, mut pool) = on_ledger(&p, Forger::restored(&seed, &p, store.clone()).unwrap());
    let slots = leads(&mut ledger, &pool, 3);
    pool.rotate_kes(&mut ledger, &A, 0, None).unwrap();
    assert!(pool.forge(&mut ledger, slots[0], b"original").is_some());
    pool.rotate_kes(&mut ledger, &B, 0, None).unwrap();
    drop(pool);

    // Neither the pool's first key nor A's seed can restart it: the record
    // names B current, and no secret was persisted to argue with.
    assert!(Forger::restored(&seed, &p, store.clone()).is_err());
    assert!(Forger::restored_with_kes_seed(&seed, &A, &p, store.clone()).is_err());

    let (mut ledger, mut pool) = on_ledger(
        &p,
        Forger::restored_with_kes_seed(&seed, &B, &p, store).unwrap(),
    );
    assert_eq!(pool.kes_public_key(), rotated_key(&p, &B));
    // The exact cross-restart reuse the failing-first probe released a
    // second signature with is now refused, untouched.
    assert_eq!(
        pool.rotate_kes(&mut ledger, &A, 0, None),
        Err(Error::KesKeyReused)
    );
    assert!(pool.forge(&mut ledger, slots[1], b"normal").is_some());
    // A fresh key still rotates and signs.
    pool.rotate_kes(&mut ledger, &C, 0, None).unwrap();
    assert!(pool.forge(&mut ledger, slots[2], b"fresh").is_some());
}

#[test]
fn clones_sharing_one_anchor_cannot_reuse_or_both_enroll() {
    let p = params();
    let seed = [131; 32];
    let anchor = enrolled(&p, &seed);
    // Two clones of one image: separate local stores, one external anchor,
    // both started before either rotates.
    let (mut l1, mut one) = on_ledger(
        &p,
        Forger::restored_with_anchor(&seed, &p, temp_store("clone1", &p), anchor.clone()).unwrap(),
    );
    let (mut l2, mut two) = on_ledger(
        &p,
        Forger::restored_with_anchor(&seed, &p, temp_store("clone2", &p), anchor.clone()).unwrap(),
    );
    let slots = leads(&mut l1, &one, 2);
    one.rotate_kes_anchored(&mut l1, &A, 0, None).unwrap();
    assert!(one.forge(&mut l1, slots[0], b"original").is_some());

    // The stale clone's local history knows nothing of A, so only the
    // anchor can refuse it — reusing A, enrolling a rival successor, and
    // signing with the old key all fail closed.
    assert!(two.rotate_kes_anchored(&mut l2, &A, 0, None).is_err());
    assert!(two.rotate_kes_anchored(&mut l2, &C, 0, None).is_err());
    assert!(two.forge(&mut l2, slots[1], b"old-key").is_none());
    assert_eq!(anchor.key_history(&one.pool_id()).unwrap().len(), 2);
    assert!(one.forge(&mut l1, slots[1], b"future").is_some());
}

#[test]
fn concurrent_clone_rotations_have_exactly_one_winner() {
    let p = params();
    let seed = [141; 32];
    let anchor = enrolled(&p, &seed);
    let clones: Vec<_> = ["race1", "race2"]
        .iter()
        .map(|name| {
            on_ledger(
                &p,
                Forger::restored_with_anchor(&seed, &p, temp_store(name, &p), anchor.clone())
                    .unwrap(),
            )
        })
        .collect();
    let barrier = Arc::new(Barrier::new(2));
    let wins: usize = std::thread::scope(|s| {
        let handles: Vec<_> = clones
            .into_iter()
            .zip([A, B])
            .map(|((mut ledger, mut pool), key_seed)| {
                let b = barrier.clone();
                s.spawn(move || {
                    b.wait();
                    pool.rotate_kes_anchored(&mut ledger, &key_seed, 0, None)
                        .is_ok()
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap() as usize)
            .sum()
    });
    assert_eq!(wins, 1, "exactly one clone may enroll a successor");
    assert_eq!(
        anchor
            .key_history(&Forger::new(&seed, &p).pool_id())
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn image_rollback_to_before_a_rotation_reopens_neither_key() {
    let p = params();
    let seed = [151; 32];
    let store = temp_store("rollback", &p);
    let anchor = enrolled(&p, &seed);
    let (mut ledger, mut pool) = on_ledger(
        &p,
        Forger::restored_with_anchor(&seed, &p, store.clone(), anchor.clone()).unwrap(),
    );
    let slots = leads(&mut ledger, &pool, 3);
    pool.rotate_kes_anchored(&mut ledger, &A, 0, None).unwrap();
    assert!(pool.forge(&mut ledger, slots[0], b"a").is_some());
    let snapshot = fs::read(store.path()).unwrap();
    pool.rotate_kes_anchored(&mut ledger, &B, 0, None).unwrap();
    assert!(pool.forge(&mut ledger, slots[1], b"b-original").is_some());
    drop(pool);

    // The whole local image returns to before B; the anchor does not.
    fs::write(store.path(), &snapshot).unwrap();
    assert!(
        Forger::restored_with_anchor_and_kes_seed(&seed, &A, &p, store.clone(), anchor.clone())
            .is_err(),
        "A is no longer current, however current the image says it is"
    );
    // Supplying B reconciles from the anchor alone: B's released position
    // stays burned, A stays refused, and future signing works.
    let (mut ledger, mut pool) = on_ledger(
        &p,
        Forger::restored_with_anchor_and_kes_seed(&seed, &B, &p, store, anchor).unwrap(),
    );
    assert_eq!(pool.kes_public_key(), rotated_key(&p, &B));
    assert!(pool
        .forge(&mut ledger, slots[1], b"different-after-rollback")
        .is_none());
    assert_eq!(
        pool.rotate_kes_anchored(&mut ledger, &A, 0, None),
        Err(Error::KesKeyReused)
    );
    assert!(pool.forge(&mut ledger, slots[2], b"future").is_some());
}

#[test]
fn unavailable_or_mismatched_history_fails_closed() {
    let p = params();
    let seed = [161; 32];
    let store = temp_store("mismatch", &p);
    let anchor = enrolled(&p, &seed);
    let initial = Forger::new(&seed, &p).kes_public_key();
    let (mut ledger, mut pool) = on_ledger(
        &p,
        Forger::restored_with_anchor(&seed, &p, store.clone(), anchor.clone()).unwrap(),
    );
    pool.rotate_kes_anchored(&mut ledger, &B, 0, None).unwrap();
    drop(pool);
    let good = fs::read(store.path()).unwrap();
    let restart = |store: CheckpointStore| {
        Forger::restored_with_anchor_and_kes_seed(&seed, &B, &p, store, anchor.clone())
    };

    anchor.set_available(false);
    assert!(restart(store.clone()).is_err());
    anchor.set_available(true);

    // A divergent history, one longer than the anchor's, and one whose
    // certificate metadata disagrees with it: all refused, none guessed at.
    let state = HashKesState {
        period: 0,
        last_signed: None,
    };
    for record in [
        CheckpointRecord {
            state,
            held_keys: vec![initial, rotated_key(&p, &C)],
            counter: 1,
            start_period: 0,
        },
        CheckpointRecord {
            state,
            held_keys: vec![initial, rotated_key(&p, &B), rotated_key(&p, &C)],
            counter: 2,
            start_period: 0,
        },
        CheckpointRecord {
            state,
            held_keys: vec![initial, rotated_key(&p, &B)],
            counter: 1,
            start_period: 1,
        },
    ] {
        store.save_record(&record).unwrap();
        assert!(restart(store.clone()).is_err());
    }
    fs::write(store.path(), &good).unwrap();
    assert!(restart(store).is_ok());
}

#[test]
fn a_successful_enrollment_is_a_safe_burn_a_restart_reconciles() {
    let p = params();
    let seed = [171; 32];
    let store = temp_store("burn", &p);
    let anchor = enrolled(&p, &seed);
    let pool_id = Forger::new(&seed, &p).pool_id();
    let initial = Forger::new(&seed, &p).kes_public_key();
    let (mut ledger, mut pool) = on_ledger(
        &p,
        Forger::restored_with_anchor(&seed, &p, store.clone(), anchor.clone()).unwrap(),
    );
    let slots = leads(&mut ledger, &pool, 2);
    assert!(pool.forge(&mut ledger, slots[0], b"a").is_some());
    drop(pool);

    // The crash the write-ahead order exists for: enrollment committed
    // externally, nothing persisted locally. The old key is burned, not
    // re-opened, and the new key's seed restarts the pool.
    anchor
        .enroll_successor(
            &pool_id,
            &initial,
            EnrolledKey {
                key: rotated_key(&p, &B),
                counter: 1,
                start_period: 0,
            },
        )
        .unwrap();
    assert!(Forger::restored_with_anchor(&seed, &p, store.clone(), anchor.clone()).is_err());
    let (mut ledger, mut pool) = on_ledger(
        &p,
        Forger::restored_with_anchor_and_kes_seed(&seed, &B, &p, store, anchor).unwrap(),
    );
    assert!(pool.forge(&mut ledger, slots[1], b"after-burn").is_some());
}
