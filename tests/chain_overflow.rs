//! Extreme operator parameters for chain selection: `k`, Peras boosts,
//! the Genesis density window and `3k/f` must not panic in debug or
//! wrap into the opposite decision in release.

use tesseract::block::Header;
use tesseract::chain::{Added, ChainStore};
use tesseract::forge::Forger;
use tesseract::ledger::Ledger;
use tesseract::params::Params;

fn setup() -> (Ledger, Vec<Forger>) {
    let params = Params::small();
    let mut ledger = Ledger::new(params.clone(), [42; 32]);
    let mut pools: Vec<Forger> = (0..2)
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

fn linear(genesis: &Ledger, pools: &mut [Forger], n: usize) -> Vec<Header> {
    let mut out = Vec::new();
    let mut state = genesis.clone();
    let mut from = 0;
    for _ in 0..n {
        let h = forge_on(&state, pools, 0, from);
        from = h.body.slot + 1;
        state = after(&state, &h);
        out.push(h);
    }
    out
}

#[test]
fn extreme_boost_weight_is_exact_and_selection_keeps_it() {
    let (genesis, mut pools) = setup();
    let hs = linear(&genesis, &mut pools, 2);
    let rival = forge_on(&genesis, &mut pools, 1, 0);
    let mut store = ChainStore::new(genesis, 10);
    store.add(&hs[0]).unwrap();
    assert!(store.record_boost(&hs[0].hash(), u64::MAX));
    // Insertion weighs the candidate against the boosted tip too.
    assert_eq!(store.add(&hs[1]), Ok(Added::NewTip { rolled_back: 0 }));
    assert!(store.record_boost(&hs[1].hash(), u64::MAX));
    // Two blocks worth 1 + u64::MAX each: exact, not saturated (the
    // old u64 sum panicked in debug and wrapped to 1 in release).
    assert_eq!(store.chain_weight(&hs[1].hash()), Some(1u128 << 65));
    assert_eq!(store.add(&rival), Ok(Added::SideBranch));
    assert_eq!(store.tip_hash(), hs[1].hash());
    assert!(!store.adopt_heaviest());
}

#[test]
fn extreme_k_prunes_nothing() {
    let (genesis, mut pools) = setup();
    let hs = linear(&genesis, &mut pools, 3);
    let mut store = ChainStore::new(genesis, u64::MAX);
    for h in &hs {
        store.add(h).unwrap();
    }
    // Release used to prune all 3 states, the tip's included.
    assert_eq!(store.prune_settled(), 0);
    assert_eq!(store.stored_states(), 3);
    assert!(store.state_at(&hs[2].hash()).is_some());
    assert_eq!(store.tip_hash(), hs[2].hash());
}

#[test]
fn extreme_density_window_covers_every_descendant() {
    let (genesis, mut pools) = setup();
    let hs = linear(&genesis, &mut pools, 3);
    assert!(hs[0].body.slot > 0 || hs[1].body.slot > 0);
    let mut store = ChainStore::new(genesis, 10);
    for h in &hs {
        store.add(h).unwrap();
    }
    // Fork at a block with a nonzero slot so slot + MAX overflows.
    let fork = hs.iter().find(|h| h.body.slot > 0).unwrap();
    let want = hs.len() as u64 - (fork.body.block_no + 1);
    assert!(want > 0);
    assert_eq!(
        store.density_after(&hs[2].hash(), &fork.hash(), u64::MAX),
        Some(want)
    );
}

#[test]
fn extreme_security_param_stability_window_is_none_not_wrapped() {
    let mut p = Params::small();
    assert_eq!(p.praos_stability_window(), Some(1_200));
    p.security_param = u64::MAX;
    assert_eq!(p.praos_stability_window(), None);
    // Numerator past u128: still exactly None, no wider type needed.
    p.active_slot_coeff = (u64::MAX, u64::MAX);
    assert_eq!(p.praos_stability_window(), None);
    // The u64 boundary at f = 1, and one past it; ceiling preserved.
    p.active_slot_coeff = (1, 1);
    p.security_param = u64::MAX / 3;
    assert_eq!(p.praos_stability_window(), Some(u64::MAX));
    p.security_param += 1;
    assert_eq!(p.praos_stability_window(), None);
    p.security_param = 1;
    p.active_slot_coeff = (2, 1);
    assert_eq!(p.praos_stability_window(), Some(2));
    p.active_slot_coeff = (0, 1);
    assert_eq!(p.praos_stability_window(), None);
    p.active_slot_coeff = (1, 0);
    assert_eq!(p.praos_stability_window(), None);
}

#[test]
fn public_counters_saturate_instead_of_wrapping() {
    let (genesis, mut pools) = setup();
    let hs = linear(&genesis, &mut pools, 5);
    let mut store = ChainStore::new(genesis.clone(), 2);
    for h in &hs {
        store.add(h).unwrap();
    }
    store.pruned_states = u64::MAX;
    assert_eq!(store.prune_settled(), 2);
    assert_eq!(store.pruned_states, u64::MAX);

    // A rollback switch with the counter already at the ceiling.
    let b1 = forge_on(&genesis, &mut pools, 1, 0);
    let b2 = forge_on(&after(&genesis, &b1), &mut pools, 1, b1.body.slot + 1);
    let mut store = ChainStore::new(genesis, 10);
    store.add(&hs[0]).unwrap();
    store.rollbacks = u64::MAX;
    store.add(&b1).unwrap();
    store.add(&b2).unwrap();
    assert_eq!(store.tip_hash(), b2.hash());
    assert_eq!(store.rollbacks, u64::MAX);
    assert!(store.max_rollback > 0);
}
