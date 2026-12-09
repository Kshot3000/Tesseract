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
    // b1 is the same length as branch A, so the leader-output tie-break
    // decides whether it already switches (rolled_back 1) or stays a side
    // branch; either way the longer b2 must end up the tip.
    let b1 = forge_on(&genesis, &mut pools, 1, 0);
    let b2 = forge_on(&after(&genesis, &b1), &mut pools, 1, b1.body.slot + 1);
    store.add(&b1).unwrap();
    assert!(matches!(store.add(&b2), Ok(Added::NewTip { .. })));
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
fn slot_tie_is_broken_by_leader_output() {
    let (genesis, mut pools) = setup(2);
    // A slot both pools lead, judged on the genesis state: two competing
    // first blocks for the same slot on the same parent.
    let slot = (0..)
        .find(|&s| {
            pools[0].check_leader(&mut genesis.clone(), s).is_some()
                && pools[1].check_leader(&mut genesis.clone(), s).is_some()
        })
        .unwrap();
    let forge_at = |pools: &mut [Forger], i: usize| -> Header {
        pools[i].forge(&mut genesis.clone(), slot, b"txs").unwrap()
    };
    let a1 = forge_at(&mut pools, 0);
    let b1 = forge_at(&mut pools, 1);
    let oa = genesis.clone().leader_output(&a1.body).unwrap();
    let ob = genesis.clone().leader_output(&b1.body).unwrap();
    assert_ne!(oa, ob, "distinct pools must not share a leader output here");
    let (lo, hi) = if oa < ob { (a1, b1) } else { (b1, a1) };

    // Larger output first, then the smaller: the tie-break switches.
    let mut store = ChainStore::new(genesis.clone(), 10);
    assert_eq!(store.add(&hi), Ok(Added::NewTip { rolled_back: 0 }));
    assert_eq!(store.add(&lo), Ok(Added::NewTip { rolled_back: 1 }));
    assert_eq!(store.chain(), vec![lo.hash()]);
    assert_eq!(store.leader_output_of(&lo.hash()), Some(oa.min(ob)));

    // Smaller output first: the larger one stays a side branch.
    let mut store = ChainStore::new(genesis.clone(), 10);
    assert_eq!(store.add(&lo), Ok(Added::NewTip { rolled_back: 0 }));
    assert_eq!(store.add(&hi), Ok(Added::SideBranch));
    assert_eq!(store.chain(), vec![lo.hash()]);
}

#[test]
fn equal_length_fork_at_a_different_slot_does_not_switch() {
    let (genesis, mut pools) = setup(2);
    // Pool 0's first block, then a pool-1 block for a DIFFERENT slot whose
    // leader output is smaller: length and output both favour it, but it
    // is not a slot tie, so the current chain stays (module docs in
    // chain.rs give the simulator evidence for this restriction).
    let a1 = forge_on(&genesis, &mut pools, 0, 0);
    let oa = genesis.clone().leader_output(&a1.body).unwrap();
    let mut view = genesis.clone();
    let s = (0..)
        .find(|&s| {
            s != a1.body.slot
                && pools[1]
                    .check_leader(&mut view, s)
                    .is_some_and(|out| out < oa)
        })
        .unwrap();
    let b1 = pools[1].forge(&mut genesis.clone(), s, b"txs").unwrap();

    let mut store = ChainStore::new(genesis.clone(), 10);
    assert_eq!(store.add(&a1), Ok(Added::NewTip { rolled_back: 0 }));
    assert_eq!(store.add(&b1), Ok(Added::SideBranch));
    assert_eq!(store.tip_hash(), a1.hash());
}

#[test]
fn exact_leader_output_tie_keeps_the_current_chain() {
    let (genesis, mut pools) = setup(1);
    let params = Params::small();
    // A twin forger from the same seed holds the same keys, so its block
    // for the same slot on the same parent has the SAME leader output and
    // differs only by payload — the equivocation shape.
    let mut twin = Forger::new(&[50; 32], &params);
    twin.prepare_commitment(0, params.slots_per_epoch);
    twin.prepare_commitment(1, params.slots_per_epoch);

    let mut view = genesis.clone();
    let s = (0..)
        .find(|&s| pools[0].check_leader(&mut view, s).is_some())
        .unwrap();
    let one = pools[0]
        .forge_block_with_payload(&mut genesis.clone(), s, vec![], b"one")
        .unwrap();
    let two = twin
        .forge_block_with_payload(&mut genesis.clone(), s, vec![], b"two")
        .unwrap();
    assert_ne!(one.header.hash(), two.header.hash());

    let mut store = ChainStore::new(genesis.clone(), 10);
    assert_eq!(store.add_block(&one), Ok(Added::NewTip { rolled_back: 0 }));
    assert_eq!(store.add_block(&two), Ok(Added::SideBranch));
    assert_eq!(store.tip_hash(), one.header.hash());
}

#[test]
fn orphan_is_rejected() {
    let (genesis, mut pools) = setup(1);
    let mut store = ChainStore::new(genesis.clone(), 10);
    let a1 = forge_on(&genesis, &mut pools, 0, 0);
    let a2 = forge_on(&after(&genesis, &a1), &mut pools, 0, a1.body.slot + 1);
    assert_eq!(store.add(&a2), Err(Error::WrongPrev));
}
