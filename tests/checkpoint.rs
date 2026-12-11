//! Integration tests for the durable hash-KES checkpoint store (SPEC §12):
//! a restarted forger must never re-sign a slot it already signed, and a
//! signature is never released without a persisted checkpoint behind it.

use std::fs;

use tesseract::checkpoint::CheckpointStore;
use tesseract::forge::Forger;
use tesseract::hashkes::{HashKesSecret, HashKesState};
use tesseract::kes::KesSig;
use tesseract::ledger::Ledger;
use tesseract::params::{KesScheme, Params};

/// A store over a fresh temporary directory, cleaned before use.
fn temp_store(name: &str, params: &Params) -> CheckpointStore {
    let dir = std::env::temp_dir().join(format!("tesseract-ckpt-it-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    CheckpointStore::new(
        dir.join("kes.ckpt"),
        params.max_kes_periods,
        params.slots_per_kes_period,
    )
}

/// A registered, committed pool on a fresh ledger, optionally checkpointed.
fn setup(params: &Params, seed: &[u8; 32], store: Option<CheckpointStore>) -> (Ledger, Forger) {
    let mut ledger = Ledger::new(params.clone(), [42; 32]);
    let mut pool = match store {
        Some(s) => Forger::restored(seed, params, s).unwrap(),
        None => Forger::new(seed, params),
    };
    pool.register(&mut ledger, 100).unwrap();
    pool.commit(&mut ledger, 0, None).unwrap();
    pool.commit(&mut ledger, 1, None).unwrap();
    (ledger, pool)
}

/// First slot >= `from` (bounded) where the pool leads.
fn next_lead(ledger: &mut Ledger, pool: &Forger, from: u64) -> u64 {
    (from..from + 10_000)
        .find(|&s| pool.check_leader(ledger, s).is_some())
        .expect("a committed epoch has leads")
}

#[test]
fn restart_does_not_resign_a_released_slot() {
    let params = Params::small().with_kes(KesScheme::HashWots);
    let seed = [7; 32];
    let store = temp_store("restart", &params);

    // First run: forge one block; the checkpoint lands on disk.
    let (mut ledger, mut pool) = setup(&params, &seed, Some(store.clone()));
    let slot = next_lead(&mut ledger, &pool, 0);
    assert!(pool.forge(&mut ledger, slot, b"txs").is_some());
    assert_eq!(
        store.load().unwrap(),
        Some(HashKesState {
            period: params.kes_period_of(slot).unwrap(),
            last_signed: Some(params.slot_in_kes_period(slot)),
        })
    );

    // Restart on a fresh ledger: the restored forger cannot produce a header
    // for the slot it already signed — the one-time key is spent.
    let (mut ledger2, mut pool2) = setup(&params, &seed, Some(store.clone()));
    assert!(pool2.forge(&mut ledger2, slot, b"txs").is_none());

    // A fresh key from the same seed WOULD re-sign it: that is the WOTS+
    // reuse the store exists to prevent.
    let (mut ledger3, mut pool3) = setup(&params, &seed, None);
    assert!(pool3.forge(&mut ledger3, slot, b"txs").is_some());

    // The restored forger can still sign a later slot, and the checkpoint
    // moves with it.
    let later = next_lead(&mut ledger2, &pool2, slot + 1);
    assert!(pool2.forge(&mut ledger2, later, b"txs").is_some());
    assert_eq!(
        store.load().unwrap(),
        Some(HashKesState {
            period: params.kes_period_of(later).unwrap(),
            last_signed: Some(params.slot_in_kes_period(later)),
        })
    );
}

#[test]
fn crash_before_persist_reopens_unsigned_slots_only() {
    let params = Params::small();
    let store = temp_store("crash", &params);
    let mut k = HashKesSecret::generate(
        &[11; 32],
        params.max_kes_periods,
        params.slots_per_kes_period,
    );
    for j in 0..3u64 {
        assert!(k.sign(j, b"h").is_some());
    }
    store.save(&k.checkpoint()).unwrap(); // persisted through offset 2
    for j in 3..5u64 {
        assert!(k.sign(j, b"h").is_some()); // signed, then crash before persist
    }
    assert_eq!(store.load().unwrap().unwrap().last_signed, Some(2));
    let mut r = HashKesSecret::restore(
        &[11; 32],
        params.max_kes_periods,
        params.slots_per_kes_period,
        &store.load().unwrap().unwrap(),
    )
    .unwrap();
    // Released slots stay refused...
    assert!(r.sign(2, b"h").is_none());
    assert!(r.sign(0, b"h").is_none());
    // ...while the slots lost in the crash re-open (documented write-ahead
    // loss: re-signing them is safe, the signatures were never released).
    assert!(r.sign(3, b"h").is_some());
}

#[test]
fn ml_dsa_scheme_writes_no_checkpoint() {
    let params = Params::small().with_kes(KesScheme::MlDsa44);
    let seed = [21; 32];
    let store = temp_store("mldsa", &params);
    let (mut ledger, mut pool) = setup(&params, &seed, Some(store.clone()));
    let slot = next_lead(&mut ledger, &pool, 0);
    assert!(pool.forge(&mut ledger, slot, b"txs").is_some());
    // Per-period ML-DSA keys are not one-time keys: nothing to guard.
    assert!(!store.path().exists());
    // A restored forger forges on regardless.
    let (mut ledger2, mut pool2) = setup(&params, &seed, Some(store.clone()));
    let slot2 = next_lead(&mut ledger2, &pool2, slot + 1);
    assert!(pool2.forge(&mut ledger2, slot2, b"txs").is_some());
}

#[test]
fn rotation_resets_the_checkpoint_to_the_new_key() {
    let params = Params::small().with_kes(KesScheme::HashWots);
    let seed = [31; 32];
    let store = temp_store("rotate", &params);
    let (mut ledger, mut pool) = setup(&params, &seed, Some(store.clone()));
    let slot = next_lead(&mut ledger, &pool, 0);
    assert!(pool.forge(&mut ledger, slot, b"txs").is_some());
    assert!(store.load().unwrap().unwrap().last_signed.is_some());
    // The rotated key is independent of the checkpointed one: the store must
    // describe the new key's fresh state, not block its first slots.
    pool.rotate_kes(&mut ledger, &[99; 32], 0, None).unwrap();
    assert_eq!(
        store.load().unwrap(),
        Some(HashKesState {
            period: 0,
            last_signed: None,
        })
    );
}

#[test]
fn restored_fails_loudly_on_a_checkpoint_it_cannot_honour() {
    let params = Params::small().with_kes(KesScheme::HashWots);
    let seed = [41; 32];
    let store = temp_store("corrupt-it", &params);
    fs::create_dir_all(store.path().parent().unwrap()).unwrap();
    // Truncated file.
    fs::write(store.path(), [0xAA; 5]).unwrap();
    assert!(Forger::restored(&seed, &params, store.clone()).is_err());
    // A bare identity-less state, and a period this key does not have:
    fs::write(
        store.path(),
        HashKesState {
            period: params.max_kes_periods,
            last_signed: None,
        }
        .encode(),
    )
    .unwrap();
    assert!(Forger::restored(&seed, &params, store.clone()).is_err());
    // No file at all: starts fresh, exactly like Forger::new.
    fs::remove_file(store.path()).unwrap();
    let (mut ledger, mut pool) = setup(&params, &seed, Some(store.clone()));
    let slot = next_lead(&mut ledger, &pool, 0);
    assert!(pool.forge(&mut ledger, slot, b"txs").is_some());
}

#[test]
fn image_restore_of_an_older_valid_checkpoint_reopens_released_slots() {
    let params = Params::small().with_kes(KesScheme::HashWots);
    let seed = [51; 32];
    let store = temp_store("rollback", &params);

    // Run 1: three releases, each persisted before the signature is handed
    // out (write-ahead). The checkpoint state at the first release is the
    // "snapshot moment": an image restored from backup later carries it,
    // while the later signatures have already been released to the caller.
    let (mut ledger, mut pool) = setup(&params, &seed, Some(store.clone()));
    let slot_a = next_lead(&mut ledger, &pool, 0);
    assert!(pool.forge(&mut ledger, slot_a, b"a").is_some());
    let snapshot_state = store.load().unwrap().unwrap();
    let snapshot = fs::read(store.path()).unwrap();

    // Two more leads inside the SAME KES period: the boundary under test is
    // about one period, where the one-time keys are that period's WOTS+
    // leaves. Two, not one, so the test cannot be read as bounding a
    // rollback to a single reused leaf.
    let period_a = params.kes_period_of(slot_a);
    let later: Vec<u64> = (slot_a + 1..slot_a + 10_000)
        .filter(|&s| {
            params.kes_period_of(s) == period_a && pool.check_leader(&mut ledger, s).is_some()
        })
        .take(2)
        .collect();
    assert_eq!(later.len(), 2, "a KES period has two more leads");
    let originals: Vec<_> = later
        .iter()
        .map(|&slot| {
            pool.forge(&mut ledger, slot, b"original")
                .expect("original release")
        })
        .collect();
    let live = store.load().unwrap().unwrap();
    assert!(live.last_signed.unwrap() > snapshot_state.last_signed.unwrap());

    // Simulate a backup / filesystem / VM-snapshot restore: the store's
    // file goes back, whole, to the older VALID record. The record binds
    // the state to the pool's key history (issue #233) but carries no
    // timestamp, monotonic counter or chain anchor, so the loader cannot
    // tell this state from a current one — it is well-formed and in range,
    // and is accepted. Local history is rollback-erasable by construction.
    fs::write(store.path(), &snapshot).unwrap();

    // The restored forger honours the stale watermark: it refuses slot_a,
    // still covered by it...
    let (mut ledger2, mut pool2) = setup(&params, &seed, Some(store.clone()));
    assert!(pool2.forge(&mut ledger2, slot_a, b"a-again").is_none());
    // ...but re-signs BOTH slots released after the snapshot point, in
    // increasing order, each over a DIFFERENT body from its original
    // release: the same WOTS+ one-time leaf (period, offset) signs a
    // second, distinct message. Distinctness is asserted, not assumed —
    // re-forging the identical body on the identical ledger would only
    // reproduce the first signature and show no one-time-key reuse at all.
    // These assertions PIN THE MEASURED BOUNDARY — that reuse is possible
    // after an image rollback — not a desired property. If rollback
    // protection is ever added, they must flip and the SPEC §12 /
    // checkpoint.rs wording must be relabelled with them.
    for (&slot, original) in later.iter().zip(&originals) {
        let reforged = pool2
            .forge(&mut ledger2, slot, b"different-after-restore")
            .expect("the rolled-back checkpoint reopens the released slot");
        assert_ne!(reforged.body.signed_bytes(), original.body.signed_bytes());
        assert_ne!(reforged.kes_sig, original.kes_sig);
        match &reforged.kes_sig {
            Some(KesSig::Hash(s)) => {
                assert_eq!(s.period, params.kes_period_of(slot).unwrap());
                assert_eq!(s.offset, params.slot_in_kes_period(slot));
            }
            other => panic!("expected a hash-KES signature, got {other:?}"),
        }
    }
    // The guard moves again as the restored key signs, so this restored
    // process refuses a slot it has just re-signed. That bounds each
    // re-opened offset to one further release in this process; it is not
    // a one-release-per-rollback bound (both re-opened slots above were
    // re-signed), and nothing here stops a further rollback re-opening
    // them again.
    assert!(pool2.forge(&mut ledger2, later[1], b"third").is_none());
}
