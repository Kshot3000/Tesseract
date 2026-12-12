//! Issue #371: `Forger::forge` forges on top of the ledger's tip —
//! `prev` and `block_no` come from it — but discarded the tip's slot,
//! so a slot at or before the tip returned a signed header SPEC rule
//! 2 refuses first (`NotAfterTip`). In a KES era that spent the
//! forward-only key (and, anchored, the external reservation and the
//! checkpoint) on a header that cannot stand. It is not an
//! equivocation flow: a competing block is forged against a view
//! whose tip is the parent, not on top of the block it competes
//! with. Builder/verifier consistency and honest-operator liveness
//! only: the ledger already refused every case.

use std::fs;
use std::sync::Arc;

use tesseract::anchor::{InMemorySignerAnchor, SignerMonotonicAnchor};
use tesseract::checkpoint::CheckpointStore;
use tesseract::forge::Forger;
use tesseract::ledger::{Error, Ledger};
use tesseract::params::{Era, EraSchedule, KesScheme, Params};

fn params(era: Era) -> Params {
    Params::small().with_eras(EraSchedule::always(era, KesScheme::HashWots))
}

fn register(ledger: &mut Ledger, pool: &mut Forger) {
    pool.register(ledger, 100).unwrap();
    pool.commit(ledger, 0, None).unwrap();
    pool.commit(ledger, 1, None).unwrap();
}

/// Two registered, committed pools, and the empty view before any
/// block lands.
fn setup(era: Era) -> (Ledger, Ledger, Vec<Forger>) {
    let p = params(era);
    let mut ledger = Ledger::new(p.clone(), [42; 32]);
    let mut pools: Vec<Forger> = (0..2)
        .map(|i| Forger::new(&[i as u8 + 1; 32], &p))
        .collect();
    for pool in pools.iter_mut() {
        register(&mut ledger, pool);
    }
    (ledger.clone(), ledger, pools)
}

fn next_lead(ledger: &mut Ledger, pool: &Forger, from: u64) -> u64 {
    (from..from + 10_000)
        .find(|&s| pool.check_leader(ledger, s).is_some())
        .expect("a committed epoch has leads")
}

/// Pool 0 advances the tip into KES period 2 (300-slot periods);
/// returns the tip slot.
fn advance_tip(ledger: &mut Ledger, pools: &mut [Forger]) -> u64 {
    let tip = next_lead(ledger, &pools[0], 600);
    let header = pools[0].forge(ledger, tip, b"txs").unwrap();
    ledger.apply(&header).unwrap();
    assert_eq!(ledger.tip().unwrap().2, tip);
    tip
}

#[test]
fn kes_eras_refuse_at_or_before_the_tip_without_spending_the_key() {
    for era in [Era::PqOnly, Era::Hybrid] {
        let (mut empty, mut ledger, mut pools) = setup(era);
        let tip = advance_tip(&mut ledger, &mut pools);
        // Pre-fix every one of these returned a signed header the
        // ledger refuses `NotAfterTip`, after evolving the fresh
        // key out of period 0. The wrappers inherit the root.
        assert!(pools[1].forge(&mut ledger, tip, b"txs").is_none());
        assert!(pools[1].forge(&mut ledger, tip - 1, b"txs").is_none());
        assert!(pools[1].forge_block(&mut ledger, tip, vec![]).is_none());
        assert!(pools[1]
            .forge_block_with_payload(&mut ledger, tip - 300, vec![], b"x")
            .is_none());
        // The refusals spent nothing: period 0 still signs on the
        // empty view.
        assert!(pools[1].forge(&mut empty, 3, b"txs").is_some());
        // And honest forging after the tip still stands.
        let slot = next_lead(&mut ledger, &pools[1], tip + 1);
        let header = pools[1].forge(&mut ledger, slot, b"txs").unwrap();
        ledger.apply(&header).unwrap();
        assert_eq!(ledger.tip().unwrap().2, slot);
    }
}

#[test]
fn classical_refuses_at_or_before_the_tip_too() {
    // No KES to spend (issue #323), but rule 2 is scheme-blind: the
    // producer does not emit a header its ledger refuses first.
    let (_empty, mut ledger, mut pools) = setup(Era::Classical);
    let tip = advance_tip(&mut ledger, &mut pools);
    assert!(pools[1].forge(&mut ledger, tip, b"txs").is_none());
    assert!(pools[1].forge(&mut ledger, tip - 1, b"txs").is_none());
    let slot = next_lead(&mut ledger, &pools[1], tip + 1);
    let header = pools[1].forge(&mut ledger, slot, b"txs").unwrap();
    assert!(header.kes_sig.is_none() && header.classical_sig.is_some());
    ledger.apply(&header).unwrap();
}

#[test]
fn an_empty_ledger_has_no_tip_to_be_after() {
    // Genesis: slot 0 forges (the ledger's `None` arm sets no slot
    // bound), and the first honest block still lands.
    let (_empty, mut ledger, mut pools) = setup(Era::PqOnly);
    assert!(pools[0].forge(&mut ledger, 0, b"txs").is_some());
    let slot = next_lead(&mut ledger, &pools[0], 1);
    let header = pools[0].forge(&mut ledger, slot, b"txs").unwrap();
    ledger.apply(&header).unwrap();
    // A header moved back to the tip slot by hand is still the
    // verifier's refusal, unchanged.
    assert_eq!(ledger.apply(&header), Err(Error::NotAfterTip));
}

#[test]
fn a_refused_slot_reserves_no_anchor_and_moves_no_checkpoint() {
    let p = params(Era::PqOnly);
    let dir = std::env::temp_dir().join(format!("tesseract-forgetip-371-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let store = CheckpointStore::new(
        dir.join("kes.ckpt"),
        p.max_kes_periods,
        p.slots_per_kes_period,
    );
    let seed = [2; 32];
    let identity = Forger::new(&seed, &p);
    let anchor = Arc::new(InMemorySignerAnchor::new(
        identity.pool_id(),
        identity.kes_public_key(),
    ));
    let mut ledger = Ledger::new(p.clone(), [42; 32]);
    let mut pools = vec![
        Forger::new(&[1; 32], &p),
        Forger::restored_with_anchor(&seed, &p, store.clone(), anchor.clone()).unwrap(),
    ];
    for pool in pools.iter_mut() {
        register(&mut ledger, pool);
    }
    let tip = advance_tip(&mut ledger, &mut pools);
    // Startup reconciliation persisted the initial record; nothing
    // is reserved externally yet.
    let before = store.load().unwrap();
    assert_eq!(
        anchor
            .high_water(&identity.pool_id(), &identity.kes_public_key())
            .unwrap(),
        None
    );
    assert!(pools[1].forge(&mut ledger, tip, b"txs").is_none());
    assert!(pools[1].forge(&mut ledger, tip - 1, b"txs").is_none());
    assert_eq!(store.load().unwrap(), before);
    assert_eq!(
        anchor
            .high_water(&identity.pool_id(), &identity.kes_public_key())
            .unwrap(),
        None
    );
    // The first honest header after the tip reserves and persists
    // exactly as before.
    let slot = next_lead(&mut ledger, &pools[1], tip + 1);
    let header = pools[1].forge(&mut ledger, slot, b"txs").unwrap();
    ledger.apply(&header).unwrap();
    assert_ne!(store.load().unwrap(), before);
    assert!(anchor
        .high_water(&identity.pool_id(), &identity.kes_public_key())
        .unwrap()
        .is_some());
    let _ = fs::remove_dir_all(&dir);
}
