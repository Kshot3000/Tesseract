//! `adopt_heaviest` eligibility: an ineligible global maximum must not
//! mask the heaviest chain the node may actually switch to.

use tesseract::block::Header;
use tesseract::chain::{Added, ChainStore};
use tesseract::forge::Forger;
use tesseract::hash::Hash;
use tesseract::ledger::Ledger;
use tesseract::params::Params;

fn setup(n: usize) -> (Ledger, Vec<Forger>) {
    let params = Params::small();
    let mut ledger = Ledger::new(params.clone(), [42; 32]);
    let mut pools: Vec<Forger> = (0..n)
        .map(|i| Forger::new(&[i as u8 + 50; 32], &params))
        .collect();
    for p in pools.iter_mut() {
        p.register(&mut ledger, 100).unwrap();
        p.commit(&mut ledger, 0, None).unwrap();
        p.commit(&mut ledger, 1, None).unwrap();
    }
    (ledger, pools)
}

fn forge_on(state: &Ledger, pools: &mut [Forger], i: usize, from: u64) -> Header {
    let mut view = state.clone();
    let s = (from..)
        .find(|&s| pools[i].check_leader(&mut view, s).is_some())
        .unwrap();
    pools[i].forge(&mut view, s, b"txs").unwrap()
}

fn after(state: &Ledger, h: &Header) -> Ledger {
    let mut s = state.clone();
    s.apply(h).unwrap();
    s
}

/// k = 1. Tip a1-a2-a3; `shallow` forks from a2 (switching rolls back
/// exactly 1); `deep` forks from genesis (switching would roll back 3).
/// Neither carries a boost yet, so the tip is a3.
fn scenario() -> (ChainStore, Hash, Hash, Hash) {
    let (genesis, mut pools) = setup(3);
    let mut store = ChainStore::new(genesis.clone(), 1);
    let a1 = forge_on(&genesis, &mut pools, 0, 0);
    let s1 = after(&genesis, &a1);
    let a2 = forge_on(&s1, &mut pools, 0, a1.body.slot + 1);
    let s2 = after(&s1, &a2);
    let a3 = forge_on(&s2, &mut pools, 0, a2.body.slot + 1);
    // A different slot than a3, so the equal-length slot tie-break
    // cannot switch on insertion.
    let shallow = forge_on(&s2, &mut pools, 1, a3.body.slot + 1);
    let deep = forge_on(&genesis, &mut pools, 2, 0);
    store.add(&a1).unwrap();
    store.add(&a2).unwrap();
    store.add(&a3).unwrap();
    assert_eq!(store.add(&shallow), Ok(Added::SideBranch));
    assert_eq!(store.add(&deep), Ok(Added::SideBranch));
    assert_eq!(store.tip_hash(), a3.hash());
    (store, a3.hash(), shallow.hash(), deep.hash())
}

#[test]
fn too_deep_boosted_chain_does_not_mask_an_adoptable_one() {
    let (mut store, tip, shallow, deep) = scenario();
    assert!(store.record_boost(&shallow, 5));
    assert!(store.record_boost(&deep, 100));
    assert!(store.chain_weight(&deep) > store.chain_weight(&shallow));
    assert!(store.chain_weight(&shallow) > store.chain_weight(&tip));
    // The global maximum is beyond k; selection must fall through to
    // the heaviest eligible chain, not give up.
    assert!(store.adopt_heaviest());
    assert_eq!(store.tip_hash(), shallow);
    assert_eq!(store.max_rollback, 1);
}

#[test]
fn too_deep_chain_alone_is_still_refused() {
    let (mut store, tip, _shallow, deep) = scenario();
    assert!(store.record_boost(&deep, 100));
    assert!(!store.adopt_heaviest());
    assert_eq!(store.tip_hash(), tip);
}

#[test]
fn adoptable_boosted_chain_alone_is_adopted() {
    let (mut store, _tip, shallow, _deep) = scenario();
    assert!(store.record_boost(&shallow, 5));
    assert!(store.adopt_heaviest());
    assert_eq!(store.tip_hash(), shallow);
}
