use tesseract::block::Header;
use tesseract::chain::{Added, ChainStore};
use tesseract::forge::Forger;
use tesseract::ledger::{Error, Ledger};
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

/// Pool `i` forges at its first leader slot after `from`, on top of `state`.
fn forge_on(state: &Ledger, pools: &mut [Forger], i: usize, from: u64) -> Header {
    let mut view = state.clone();
    let s = (from..)
        .find(|&s| pools[i].check_leader(&mut view, s).is_some())
        .unwrap();
    pools[i].forge(&mut view, s, b"txs").unwrap()
}

/// After applying `h` to `state`.
fn after(state: &Ledger, h: &Header) -> Ledger {
    let mut s = state.clone();
    s.apply(h).unwrap();
    s
}

#[test]
fn switches_to_a_longer_fork() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 10);

    // Branch A: one block by pool 0.
    let a1 = forge_on(&genesis, &mut pools, 0, 0);
    assert_eq!(store.add(&a1), Ok(Added::NewTip { rolled_back: 0 }));

    // Branch B: two blocks by pool 1, both built on genesis' state.
    let b1 = forge_on(&genesis, &mut pools, 1, 0);
    let b2 = forge_on(&after(&genesis, &b1), &mut pools, 1, b1.body.slot + 1);
    assert_eq!(store.add(&b1), Ok(Added::SideBranch));
    assert_eq!(store.add(&b2), Ok(Added::NewTip { rolled_back: 1 }));
    assert_eq!(store.chain(), vec![b1.hash(), b2.hash()]);
    assert_eq!(store.add(&b2), Ok(Added::Duplicate));
}

#[test]
fn refuses_rollback_deeper_than_k() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 1);

    // Honest chain of two blocks by pool 0.
    let a1 = forge_on(&genesis, &mut pools, 0, 0);
    let a2 = forge_on(&after(&genesis, &a1), &mut pools, 0, a1.body.slot + 1);
    store.add(&a1).unwrap();
    store.add(&a2).unwrap();

    // A three-block fork from genesis would roll back 2 > k = 1.
    let b1 = forge_on(&genesis, &mut pools, 1, 0);
    let s1 = after(&genesis, &b1);
    let b2 = forge_on(&s1, &mut pools, 1, b1.body.slot + 1);
    let b3 = forge_on(&after(&s1, &b2), &mut pools, 1, b2.body.slot + 1);
    store.add(&b1).unwrap();
    store.add(&b2).unwrap();
    assert_eq!(store.add(&b3), Ok(Added::TooDeep));
    assert_eq!(store.tip_hash(), a2.hash());
}

#[test]
fn invalid_block_on_a_side_branch_is_rejected() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 10);
    let a1 = forge_on(&genesis, &mut pools, 0, 0);
    store.add(&a1).unwrap();
    let mut b1 = forge_on(&genesis, &mut pools, 1, 0);
    b1.body.body_hash[0] ^= 1;
    assert_eq!(store.add(&b1), Err(Error::BadKesSignature));
}

#[test]
fn orphan_is_rejected() {
    let (genesis, mut pools) = setup(1);
    let mut store = ChainStore::new(genesis.clone(), 10);
    let a1 = forge_on(&genesis, &mut pools, 0, 0);
    let a2 = forge_on(&after(&genesis, &a1), &mut pools, 0, a1.body.slot + 1);
    assert_eq!(store.add(&a2), Err(Error::WrongPrev));
}
