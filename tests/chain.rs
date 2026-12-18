use tesseract::block::Header;
use tesseract::chain::{Added, ChainStore, FinalizeError};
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
fn genesis_density_prefers_the_denser_early_chain() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 10);

    // Branch A: pool 0's first three blocks, all in the early slots.
    let a1 = forge_on(&genesis, &mut pools, 0, 0);
    let sa = after(&genesis, &a1);
    let a2 = forge_on(&sa, &mut pools, 0, a1.body.slot + 1);
    let a3 = forge_on(&after(&sa, &a2), &mut pools, 0, a2.body.slot + 1);

    // Branch B: pool 1 forges four blocks but only from slots after a3 —
    // a longer chain that is empty in the window where A is dense (the
    // long-range shape the Genesis rule exists to reject).
    let b1 = forge_on(&genesis, &mut pools, 1, a3.body.slot + 1);
    let sb = after(&genesis, &b1);
    let b2 = forge_on(&sb, &mut pools, 1, b1.body.slot + 1);
    let sb = after(&sb, &b2);
    let b3 = forge_on(&sb, &mut pools, 1, b2.body.slot + 1);
    let b4 = forge_on(&after(&sb, &b3), &mut pools, 1, b3.body.slot + 1);

    // The longest-chain rule alone follows B (4 blocks over 3).
    for b in [&b1, &b2, &b3, &b4] {
        store.add(b).unwrap();
    }
    for a in [&a1, &a2, &a3] {
        store.add(a).unwrap();
    }
    assert_eq!(store.tip_hash(), b4.hash());
    assert_eq!(store.height(), 4);

    // In the window ending at a3's slot, A has density 3 and B has 0:
    // a syncing node adopts A despite being shorter.
    assert_eq!(
        store.density_after(&a3.hash(), &genesis_hash(), a3.body.slot),
        Some(3)
    );
    assert_eq!(
        store.density_after(&b4.hash(), &genesis_hash(), a3.body.slot),
        Some(0)
    );
    assert!(store.adopt_genesis(&a3.hash(), a3.body.slot));
    assert_eq!(store.tip_hash(), a3.hash());
    assert_eq!(store.chain(), vec![a1.hash(), a2.hash(), a3.hash()]);
}

#[test]
fn genesis_density_tie_falls_back_to_length() {
    let (genesis, mut pools) = setup(2);

    // A: pool 0's first two blocks. B: pool 1's first three blocks, the
    // third forged only after the window closes — so in the window
    // both chains have density 2 and length must decide.
    let a1 = forge_on(&genesis, &mut pools, 0, 0);
    let a2 = forge_on(&after(&genesis, &a1), &mut pools, 0, a1.body.slot + 1);
    let b1 = forge_on(&genesis, &mut pools, 1, 0);
    let sb = after(&genesis, &b1);
    let b2 = forge_on(&sb, &mut pools, 1, b1.body.slot + 1);
    let small = a2.body.slot.max(b2.body.slot); // window covers a1,a2,b1,b2
    let b3 = forge_on(&after(&sb, &b2), &mut pools, 1, small + 1);

    // With k = 0 the longer B chain cannot displace A online (switching
    // would roll back), so the tip stays A — but the Genesis comparison
    // prefers B: density ties 2-2 and B is longer.
    let mut store = ChainStore::new(genesis.clone(), 0);
    store.add(&a1).unwrap();
    store.add(&a2).unwrap();
    store.add(&b1).unwrap();
    store.add(&b2).unwrap();
    assert_eq!(store.add(&b3), Ok(Added::TooDeep));
    assert_eq!(store.tip_hash(), a2.hash());
    assert_eq!(
        store.density_after(&a2.hash(), &genesis_hash(), small),
        Some(2)
    );
    assert_eq!(
        store.density_after(&b3.hash(), &genesis_hash(), small),
        Some(2)
    );
    assert!(store.genesis_prefers(&b3.hash(), small));

    // From B's tip the reverse is not preferred: A ties on density but
    // is shorter, so neither the comparison nor adoption switches.
    let mut store = ChainStore::new(genesis.clone(), 10);
    store.add(&b1).unwrap();
    store.add(&b2).unwrap();
    store.add(&b3).unwrap();
    store.add(&a1).unwrap();
    store.add(&a2).unwrap();
    assert_eq!(store.tip_hash(), b3.hash());
    assert!(!store.genesis_prefers(&a2.hash(), small));
    assert!(!store.adopt_genesis(&a2.hash(), small));
    assert_eq!(store.tip_hash(), b3.hash());
}

#[test]
fn genesis_adoption_respects_k() {
    let (genesis, mut pools) = setup(2);
    // Current chain: three pool-1 blocks. Candidate: pool 0's first
    // block only, but the window is its own slot, where the current
    // chain (forged later) has density 0 — the density rule prefers
    // the candidate, yet switching rolls back 3 > k = 1.
    let a1 = forge_on(&genesis, &mut pools, 0, 0);
    let b1 = forge_on(&genesis, &mut pools, 1, a1.body.slot + 1);
    let sb = after(&genesis, &b1);
    let b2 = forge_on(&sb, &mut pools, 1, b1.body.slot + 1);
    let b3 = forge_on(&after(&sb, &b2), &mut pools, 1, b2.body.slot + 1);

    let mut store = ChainStore::new(genesis.clone(), 1);
    store.add(&b1).unwrap();
    store.add(&b2).unwrap();
    store.add(&b3).unwrap();
    store.add(&a1).unwrap();
    assert!(store.genesis_prefers(&a1.hash(), a1.body.slot));
    assert!(!store.adopt_genesis(&a1.hash(), a1.body.slot));
    assert_eq!(store.tip_hash(), b3.hash());
}

/// Shared shape for the two `adopt_genesis` finality tests (issue
/// #197): a common first block `c1`, branch A (pool 0) dense in the
/// slots right after it, branch B (pool 1) longer but forged only
/// after A's window closes. The online rule follows B; the Genesis
/// density rule prefers A over the window ending at a3's slot.
/// Returns the store (tip on B), the window `s`, and the hashes of
/// a3, b2 and b5.
fn genesis_finality_shape() -> (
    ChainStore,
    u64,
    tesseract::hash::Hash,
    tesseract::hash::Hash,
    tesseract::hash::Hash,
) {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 10);

    let c1 = forge_on(&genesis, &mut pools, 0, 0);
    let sc1 = after(&genesis, &c1);

    // Branch A: pool 0's next two blocks, in the early slots.
    let a2 = forge_on(&sc1, &mut pools, 0, c1.body.slot + 1);
    let a3 = forge_on(&after(&sc1, &a2), &mut pools, 0, a2.body.slot + 1);

    // Branch B: pool 1 forges four blocks on c1, all after a3's slot.
    let b2 = forge_on(&sc1, &mut pools, 1, a3.body.slot + 1);
    let sb = after(&sc1, &b2);
    let b3 = forge_on(&sb, &mut pools, 1, b2.body.slot + 1);
    let sb = after(&sb, &b3);
    let b4 = forge_on(&sb, &mut pools, 1, b3.body.slot + 1);
    let b5 = forge_on(&after(&sb, &b4), &mut pools, 1, b4.body.slot + 1);

    for b in [&c1, &b2, &b3, &b4, &b5] {
        store.add(b).unwrap();
    }
    for a in [&a2, &a3] {
        store.add(a).unwrap();
    }
    assert_eq!(store.tip_hash(), b5.hash());
    // Window from the fork point c1 to a3's slot: A has density 2,
    // B has 0, so the density rule genuinely prefers A — any refusal
    // below is the finality check's doing, not the comparison's.
    let s = a3.body.slot - c1.body.slot;
    assert_eq!(store.density_after(&a3.hash(), &c1.hash(), s), Some(2));
    assert_eq!(store.density_after(&b5.hash(), &c1.hash(), s), Some(0));
    assert!(store.genesis_prefers(&a3.hash(), s));
    (store, s, a3.hash(), b2.hash(), b5.hash())
}

#[test]
fn genesis_adoption_refuses_a_chain_that_leaves_the_finalized_block() {
    let (mut store, s, a3, b2, b5) = genesis_finality_shape();

    // Finalize b2 on the current chain: the tip already descends from
    // it, so finality moves without a switch. Branch A does not
    // descend from b2 — adopting it would abandon a finalized block,
    // which `add` refuses (ConflictsWithFinal) and `adopt_heaviest`
    // filters out. `adopt_genesis` must refuse too (issue #197).
    assert_eq!(store.finalize(&b2), Ok(0));
    assert_eq!(store.finalized(), b2);
    assert!(!store.adopt_genesis(&a3, s));
    assert_eq!(store.tip_hash(), b5);
    assert_eq!(store.finalized(), b2);
}

#[test]
fn genesis_adoption_still_adopts_a_descendant_of_the_finalized_block() {
    // Control 1: nothing finalized (finalized = genesis) — the
    // bootstrap case — adoption proceeds exactly as before.
    let (mut store, s, a3, _b2, _b5) = genesis_finality_shape();
    assert!(store.adopt_genesis(&a3, s));
    assert_eq!(store.tip_hash(), a3);

    // Control 2: the finalized block is the shared prefix c1, an
    // ancestor of the candidate — adoption still proceeds.
    let (mut store, s, a3, _b2, _b5) = genesis_finality_shape();
    let c1 = store.chain()[0];
    assert_eq!(store.finalize(&c1), Ok(0));
    assert!(store.adopt_genesis(&a3, s));
    assert_eq!(store.tip_hash(), a3);
}

fn genesis_hash() -> tesseract::hash::Hash {
    [0; 32]
}

/// A linear chain of `n` blocks by pool 0, returned with the state
/// after each block (for forging rivals on old parents).
fn linear_chain(genesis: &Ledger, pools: &mut [Forger], n: usize) -> (Vec<Header>, Vec<Ledger>) {
    let mut headers = Vec::new();
    let mut states = Vec::new();
    let mut state = genesis.clone();
    let mut from = 0;
    for _ in 0..n {
        let h = forge_on(&state, pools, 0, from);
        from = h.body.slot + 1;
        state = after(&state, &h);
        headers.push(h);
        states.push(state.clone());
    }
    (headers, states)
}

#[test]
fn prune_settled_drops_only_states_older_than_k() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 2);
    let (hs, _states) = linear_chain(&genesis, &mut pools, 5);
    for h in &hs {
        store.add(h).unwrap();
    }
    assert_eq!(store.height(), 5);
    assert_eq!(store.stored_states(), 5);

    // Heights 1 and 2 are more than k = 2 behind the tip (height 5);
    // heights 3, 4, 5 stay live.
    assert_eq!(store.prune_settled(), 2);
    assert_eq!(store.pruned_states, 2);
    assert_eq!(store.stored_states(), 3);
    assert!(store.contains(&hs[0].hash()));
    assert!(store.state_at(&hs[0].hash()).is_none());
    assert!(store.state_at(&hs[1].hash()).is_none());
    assert!(store.state_at(&hs[2].hash()).is_some());
    assert!(store.state_at(&genesis_hash()).is_some());

    // Structure survives pruning: full ancestry, heights, tip state.
    assert_eq!(store.chain().len(), 5);
    assert_eq!(store.height_of(&hs[0].hash()), Some(1));
    assert_eq!(store.tip_hash(), hs[4].hash());
    assert!(std::ptr::eq(
        store.tip_state(),
        store.state_at(&hs[4].hash()).unwrap()
    ));

    // Pruning again at the same tip drops nothing.
    assert_eq!(store.prune_settled(), 0);
    assert_eq!(store.pruned_states, 2);
}

#[test]
fn block_on_a_pruned_parent_is_rejected() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 2);
    let (hs, states) = linear_chain(&genesis, &mut pools, 5);
    for h in &hs {
        store.add(h).unwrap();
    }
    assert_eq!(store.prune_settled(), 2);

    // Pool 1 forges on the state after block 1, at its first lead
    // after that block (issue #371: from 0 the producer now refuses
    // the slot at or before the tip, which was never valid in
    // isolation) — but that parent state is pruned in the store, and
    // any chain through it would roll back 4 > k anyway.
    let rival = forge_on(&states[0], &mut pools, 1, hs[0].body.slot + 1);
    assert_eq!(store.add(&rival), Err(Error::PrunedParent));
}

#[test]
fn fork_within_k_still_validates_and_switches_after_pruning() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 2);
    let (hs, states) = linear_chain(&genesis, &mut pools, 5);
    for h in &hs {
        store.add(h).unwrap();
    }
    assert_eq!(store.prune_settled(), 2);

    // A rival branch from block 3 (state kept: exactly k behind the
    // tip) that outgrows the tip switches with a rollback of exactly k.
    let mut state = states[2].clone();
    let mut from = hs[2].body.slot + 1;
    let mut last = None;
    for _ in 0..3 {
        let h = forge_on(&state, &mut pools, 1, from);
        from = h.body.slot + 1;
        state = after(&state, &h);
        let added = store.add(&h).unwrap();
        last = Some((h, added));
    }
    let (tip, added) = last.unwrap();
    assert_eq!(added, Added::NewTip { rolled_back: 2 });
    assert_eq!(store.tip_hash(), tip.hash());
    assert_eq!(store.height(), 6);
}

#[test]
fn weight_is_length_until_a_boost_is_recorded() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 10);
    let (hs, _states) = linear_chain(&genesis, &mut pools, 3);
    for h in &hs {
        store.add(h).unwrap();
    }
    for (i, h) in hs.iter().enumerate() {
        assert_eq!(store.chain_weight(&h.hash()), Some((i + 1) as u128));
        assert_eq!(store.boost_of(&h.hash()), 0);
    }
    assert_eq!(store.chain_weight(&genesis_hash()), Some(0));
    assert_eq!(store.chain_weight(&[9; 32]), None);

    // Unknown blocks cannot be certified; a recorded boost sticks at
    // the largest value seen.
    assert!(!store.record_boost(&[9; 32], 15));
    assert!(store.record_boost(&hs[0].hash(), 15));
    assert!(!store.record_boost(&hs[0].hash(), 15));
    assert!(!store.record_boost(&hs[0].hash(), 3));
    assert_eq!(store.boost_of(&hs[0].hash()), 15);
    assert_eq!(store.chain_weight(&hs[2].hash()), Some(3 + 15));
}

#[test]
fn certified_shorter_chain_is_adopted_by_weight() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 10);
    // Branch A: three blocks by pool 0 — the tip by length.
    let a1 = forge_on(&genesis, &mut pools, 0, 0);
    let sa = after(&genesis, &a1);
    let a2 = forge_on(&sa, &mut pools, 0, a1.body.slot + 1);
    let a3 = forge_on(&after(&sa, &a2), &mut pools, 0, a2.body.slot + 1);
    // Branch B: two blocks by pool 1.
    let b1 = forge_on(&genesis, &mut pools, 1, 0);
    let b2 = forge_on(&after(&genesis, &b1), &mut pools, 1, b1.body.slot + 1);
    for h in [&a1, &a2, &a3] {
        store.add(h).unwrap();
    }
    for h in [&b1, &b2] {
        store.add(h).unwrap();
    }
    assert_eq!(store.tip_hash(), a3.hash());
    assert!(!store.adopt_heaviest(), "no boosts: length already rules");

    // Certify b2: B's weight becomes 2 + 15 = 17 against A's 3, and
    // re-evaluating selection moves the tip onto B (rollback 3 <= k).
    assert!(store.record_boost(&b2.hash(), 15));
    assert_eq!(store.chain_weight(&b2.hash()), Some(17));
    assert!(store.adopt_heaviest());
    assert_eq!(store.tip_hash(), b2.hash());
    assert_eq!(store.chain(), vec![b1.hash(), b2.hash()]);
    assert!(!store.adopt_heaviest(), "already on the heaviest chain");
}

#[test]
fn boosted_branch_wins_at_insertion() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 10);
    let a1 = forge_on(&genesis, &mut pools, 0, 0);
    let a2 = forge_on(&after(&genesis, &a1), &mut pools, 0, a1.body.slot + 1);
    let b1 = forge_on(&genesis, &mut pools, 1, 0);
    store.add(&a1).unwrap();
    store.add(&a2).unwrap();
    store.add(&b1).unwrap();
    assert_eq!(store.tip_hash(), a2.hash());

    // b1 is certified while it is a side branch; its child then wins
    // on arrival by weight (17 against 2), not by length (2 against 2
    // would only have been a slot tie, and this is not the same slot).
    assert!(store.record_boost(&b1.hash(), 15));
    let b2 = forge_on(&after(&genesis, &b1), &mut pools, 1, b1.body.slot + 1);
    assert_eq!(
        store.add(&b2),
        Ok(Added::NewTip { rolled_back: 2 }),
        "the boosted branch must win by weight"
    );
    assert_eq!(store.tip_hash(), b2.hash());
}

#[test]
fn weight_adoption_respects_k() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 1);
    let a1 = forge_on(&genesis, &mut pools, 0, 0);
    let sa = after(&genesis, &a1);
    let a2 = forge_on(&sa, &mut pools, 0, a1.body.slot + 1);
    let a3 = forge_on(&after(&sa, &a2), &mut pools, 0, a2.body.slot + 1);
    let b1 = forge_on(&genesis, &mut pools, 1, 0);
    for h in [&a1, &a2, &a3, &b1] {
        store.add(h).unwrap();
    }
    assert_eq!(store.tip_hash(), a3.hash());
    // Even a heavy boost cannot pull the tip back 3 blocks with k = 1.
    assert!(store.record_boost(&b1.hash(), 15));
    assert!(!store.adopt_heaviest());
    assert_eq!(store.tip_hash(), a3.hash());
}

#[test]
fn orphan_is_rejected() {
    let (genesis, mut pools) = setup(1);
    let mut store = ChainStore::new(genesis.clone(), 10);
    let a1 = forge_on(&genesis, &mut pools, 0, 0);
    let a2 = forge_on(&after(&genesis, &a1), &mut pools, 0, a1.body.slot + 1);
    assert_eq!(store.add(&a2), Err(Error::WrongPrev));
}

#[test]
fn finality_pins_the_chain() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 10);
    // Branch A: a1. Branch B: b1 <- b2 <- b3 (longer).
    let a1 = forge_on(&genesis, &mut pools, 0, 0);
    let b1 = forge_on(&genesis, &mut pools, 1, 0);
    let s1 = after(&genesis, &b1);
    let b2 = forge_on(&s1, &mut pools, 1, b1.body.slot + 1);
    let b3 = forge_on(&after(&s1, &b2), &mut pools, 1, b2.body.slot + 1);
    store.add(&a1).unwrap();
    assert_eq!(store.finalize(&a1.hash()), Ok(0));
    assert_eq!(store.finalized_height(), 1);
    store.add(&b1).unwrap();
    store.add(&b2).unwrap();
    assert_eq!(
        store.add(&b3),
        Ok(Added::ConflictsWithFinal),
        "a longer branch off the finalized block is never followed"
    );
    assert_eq!(store.tip_hash(), a1.hash());
    assert_eq!(
        store.finalize(&b2.hash()),
        Err(FinalizeError::Conflict),
        "a conflicting block cannot be finalized"
    );
    assert_eq!(store.finalize(&[7; 32]), Err(FinalizeError::Unknown));
    assert!(store.is_ancestor(&a1.hash(), &a1.hash()));
    assert!(!store.is_ancestor(&b1.hash(), &a1.hash()));
}

#[test]
fn finalizing_a_side_branch_switches_to_it() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 10);
    // Main chain a1 <- a2; side branch b1 <- b2 kept because it is not longer.
    let a1 = forge_on(&genesis, &mut pools, 0, 0);
    let a2 = forge_on(&after(&genesis, &a1), &mut pools, 0, a1.body.slot + 1);
    let b1 = forge_on(&genesis, &mut pools, 1, 0);
    let b2 = forge_on(&after(&genesis, &b1), &mut pools, 1, b1.body.slot + 1);
    store.add(&a1).unwrap();
    store.add(&a2).unwrap();
    store.add(&b1).unwrap();
    store.add(&b2).unwrap();
    // Whichever two-block branch won the tie-break, finalize the other's
    // first block: the store must move onto that branch's longest chain.
    let (other1, other2) = if store.tip_hash() == a2.hash() {
        (b1.hash(), b2.hash())
    } else {
        (a1.hash(), a2.hash())
    };
    assert_eq!(store.finalize(&other1), Ok(2));
    assert_eq!(store.tip_hash(), other2);
    assert_eq!(store.finalized(), other1);
}
