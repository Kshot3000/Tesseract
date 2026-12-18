//! Issue #204: `FinalizeError::PrunedTarget` (the `finalize` refusal when
//! the longest stored chain through the target ends at a block whose
//! ledger state was pruned as settled) had no test pinning it.
//!
//! The PR #203 review argued from the code that the refusal is in fact
//! unreachable: `prune_settled` drops a state only for a block on the
//! then-tip's chain more than `k` behind that tip, blocks are never
//! removed from the store, and that tip stays stored as a strictly
//! deeper descendant of the pruned block — so the longest stored chain
//! through any target descending from the pruned block ends at a block
//! at least as deep as that tip, never at the pruned block itself, and
//! any other switch destination's state was never on a pruned chain.
//!
//! The switch branch itself IS reachable with a pruned target —
//! the second test below pins one construction (boost-driven tip
//! shrink, then a second capped switch drops the pruned block from
//! the tip's ancestry while the finalized block is still genesis).
//! What carries the guard is the destination argument alone: even
//! there, `finalize` switches to the pruned block's deepest stored
//! descendant, whose state is live, and returns `Ok`, never
//! `PrunedTarget`.
//!
//! These tests pin and stress-check that argument (a sampled sweep
//! is corroboration, not a proof of unreachability):
//! a direct pin of what `finalize` actually does with a pruned target,
//! the switch-branch construction, and a deterministic randomized
//! sweep over store operations asserting the refusal never fires,
//! with non-vacuity counters, so the sweep cannot pass by never
//! reaching the interesting states.

use tesseract::block::Header;
use tesseract::chain::{ChainStore, FinalizeError};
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

/// Pool `i` forges at its first leader slot after `from`, on top of `state`.
fn forge_on(state: &Ledger, pools: &mut [Forger], i: usize, from: u64) -> Header {
    let mut view = state.clone();
    let s = (from..)
        .find(|&s| pools[i].check_leader(&mut view, s).is_some())
        .unwrap();
    pools[i].forge(&mut view, s, b"txs").unwrap()
}

/// First block pool `i` can actually forge on `state` in
/// `from..upto` (`check_leader` can name a slot `forge` declines).
fn forge_try(
    state: &Ledger,
    pools: &mut [Forger],
    i: usize,
    from: u64,
    upto: u64,
) -> Option<Header> {
    for s in from..upto {
        let mut view = state.clone();
        if pools[i].check_leader(&mut view, s).is_some() {
            let mut view = state.clone();
            if let Some(h) = pools[i].forge(&mut view, s, b"txs") {
                return Some(h);
            }
        }
    }
    None
}

/// After applying `h` to `state`.
fn after(state: &Ledger, h: &Header) -> Ledger {
    let mut s = state.clone();
    s.apply(h).unwrap();
    s
}

fn genesis_hash() -> Hash {
    [0; 32]
}

/// The reachable half of the packet: a target whose own state was pruned
/// but which is an ancestor of the tip finalizes in place (`Ok(0)`),
/// because `finalize` checks the switch destination, not the target —
/// and for an ancestor of the tip there is no switch.
#[test]
fn finalize_a_pruned_ancestor_of_the_tip_is_ok_zero() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 2);
    let mut headers = Vec::new();
    let mut state = genesis.clone();
    let mut from = 0;
    for _ in 0..5 {
        let h = forge_on(&state, &mut pools, 0, from);
        from = h.body.slot + 1;
        state = after(&state, &h);
        store.add(&h).unwrap();
        headers.push(h);
    }
    // Heights 1 and 2 fall more than k = 2 behind the height-5 tip.
    assert_eq!(store.prune_settled(), 2);
    assert!(store.state_at(&headers[0].hash()).is_none());
    assert!(store.state_at(&headers[1].hash()).is_none());

    // Both pruned blocks are ancestors of the tip: finalizing either is
    // an in-place `Ok(0)`, not `PrunedTarget`, and the tip does not move.
    let tip = store.tip_hash();
    assert_eq!(store.finalize(&headers[0].hash()), Ok(0));
    assert_eq!(store.finalized(), headers[0].hash());
    assert_eq!(store.finalize(&headers[1].hash()), Ok(0));
    assert_eq!(store.finalized(), headers[1].hash());
    assert_eq!(store.tip_hash(), tip);
}

/// The switch branch with a pruned target, constructed directly:
/// a pruned block can stop being an ancestor of the tip without
/// being stranded behind the finalized block, because the rollback
/// cap is measured against the *current* tip — a boost-driven
/// switch first shrinks the pruned block's depth-behind-tip while
/// keeping it an ancestor, and a second capped switch then drops
/// it entirely. `finalize` on it enters the switch branch, lands
/// on its deepest stored descendant (state live), and returns
/// `Ok(1)` — the destination argument carrying the guard, exactly
/// as documented. (Construction: independent review of this file's
/// first draft, 2026-12-17.)
#[test]
fn finalize_a_pruned_target_can_switch_to_its_live_descendant() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 5);
    // Main chain: 7 blocks by pool 0.
    let mut main = Vec::new();
    let mut states = Vec::new();
    let mut state = genesis.clone();
    let mut from = 0;
    for _ in 0..7 {
        let h = forge_on(&state, &mut pools, 0, from);
        from = h.body.slot + 1;
        state = after(&state, &h);
        store.add(&h).unwrap();
        main.push(h);
        states.push(state.clone());
    }
    // The height-1 block is the only state more than k = 5 behind
    // the height-7 tip.
    let p = main[0].hash();
    assert_eq!(store.prune_settled(), 1);
    assert!(store.state_at(&p).is_none());

    // C: a height-3 side block off the height-2 main block, still a
    // descendant of P. A boost pulls the tip onto it: rollback 5
    // (<= k), tip height 7 -> 3, and P is now only 2 behind the tip.
    let c = forge_on(&states[1], &mut pools, 1, main[1].body.slot + 1);
    store.add(&c).unwrap();
    let c_hash = c.hash();
    assert!(store.record_boost(&c_hash, 100));
    assert!(store.adopt_heaviest());
    assert_eq!(store.tip_hash(), c_hash);

    // Q: a height-1 block off genesis, not a descendant of P. A
    // larger boost pulls the tip onto it: rollback 3 (<= k), and P
    // leaves the tip's ancestry with the finalized block still
    // genesis — P is neither a tip ancestor nor stranded.
    let q = forge_try(&genesis, &mut pools, 1, 0, 200_000)
        .or_else(|| forge_try(&genesis, &mut pools, 0, main[0].body.slot + 1, 200_000))
        .expect("no forgeable genesis-child block found");
    store.add(&q).unwrap();
    let q_hash = q.hash();
    assert!(store.record_boost(&q_hash, 10_000));
    assert!(store.adopt_heaviest());
    assert_eq!(store.tip_hash(), q_hash);
    assert!(!store.is_ancestor(&p, &store.tip_hash()));
    assert_eq!(store.finalized(), genesis_hash());

    // The switch branch, with a pruned target: the destination is
    // the main tip (P's deepest stored descendant, state live), so
    // this is `Ok(1)` — never `PrunedTarget`.
    assert_eq!(store.finalize(&p), Ok(1));
    assert_eq!(store.tip_hash(), main[6].hash());
    assert_eq!(store.finalized(), p);
}

/// Deterministic xorshift64* so the sweep is reproducible.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// Randomized operation sweep. Forging is the expensive operation in
/// this suite, so each episode first builds one rich store — a main
/// chain plus a fork, all states held externally — and then stresses
/// the store with hundreds of cheap store operations (finalize random
/// targets, prune, boost/adopt) in randomized order. Asserts
/// `finalize` never returns `PrunedTarget`, and classifies every
/// pruned-target call's outcome (in place, `Conflict`, or a switch)
/// as observed sweep data. Non-vacuity counters keep the sweep from
/// passing by never reaching the interesting states.
#[test]
fn finalize_never_returns_pruned_target_over_random_store_ops() {
    let mut rng = Rng(0x2040_1204_2026_1217);
    let mut total_blocks = 0u64;
    let mut total_pruned = 0u64;
    let mut finalize_calls = 0u64;
    let mut finalize_ok = 0u64;
    let mut finalize_on_pruned_target = 0u64;
    let mut pruned_target_ok_zero = 0u64;
    let mut pruned_target_conflict = 0u64;
    let mut pruned_target_switches = 0u64;
    let mut finalize_switches = 0u64;

    for episode in 0..6u64 {
        let (genesis, mut pools) = setup(2);
        let k = [0u64, 1, 2, 3, 5, 10][episode as usize];
        let mut store = ChainStore::new(genesis.clone(), k);

        // Main chain: 14 blocks by pool 0, states kept for forging the
        // fork and for later reference.
        let mut main: Vec<Header> = Vec::new();
        let mut states: Vec<Ledger> = Vec::new();
        let mut state = genesis.clone();
        let mut from = 0;
        for _ in 0..14 {
            let h = forge_on(&state, &mut pools, 0, from);
            from = h.body.slot + 1;
            state = after(&state, &h);
            store.add(&h).unwrap();
            main.push(h);
            states.push(state.clone());
        }
        // Fork: 8 blocks by pool 1 off main block 5 (index 4).
        let mut fork: Vec<Header> = Vec::new();
        let mut fstate = states[4].clone();
        let mut ffrom = main[4].body.slot + 1;
        for _ in 0..8 {
            let h = forge_on(&fstate, &mut pools, 1, ffrom);
            ffrom = h.body.slot + 1;
            fstate = after(&fstate, &h);
            store.add(&h).unwrap();
            fork.push(h);
        }
        let mut targets: Vec<Hash> = main.iter().chain(fork.iter()).map(|h| h.hash()).collect();
        targets.push(genesis_hash());
        total_blocks += targets.len() as u64 - 1;

        // One prune up front so every episode starts with settled
        // states already dropped, then cheap-op stress: finalize /
        // prune / boost+adopt / genesis-adopt in randomized order
        // against the same store.
        total_pruned += store.prune_settled() as u64;
        for step in 0..240u64 {
            match rng.below(100) {
                0..=54 => {
                    let target = if rng.below(16) == 0 {
                        [7u8; 32]
                    } else {
                        targets[rng.below(targets.len() as u64) as usize]
                    };
                    finalize_calls += 1;
                    let tip_before = store.tip_hash();
                    let pruned_target = target != [7u8; 32]
                        && store.contains(&target)
                        && store.state_at(&target).is_none();
                    if pruned_target {
                        finalize_on_pruned_target += 1;
                    }
                    match store.finalize(&target) {
                        Err(FinalizeError::PrunedTarget) => panic!(
                            "episode {episode} step {step}: finalize returned \
                             PrunedTarget — the refusal IS reachable; pin this \
                             case directly instead of this invariant"
                        ),
                        Ok(rolled_back) => {
                            finalize_ok += 1;
                            if store.tip_hash() != tip_before {
                                finalize_switches += 1;
                            }
                            if pruned_target {
                                // Observed-region classification only:
                                // a pruned target CAN finalize via the
                                // switch branch (pinned directly in
                                // `finalize_a_pruned_target_can_switch_
                                // to_its_live_descendant`); the sweep
                                // counts how its own calls split.
                                if rolled_back == 0 {
                                    pruned_target_ok_zero += 1;
                                } else {
                                    pruned_target_switches += 1;
                                }
                            }
                        }
                        Err(FinalizeError::Conflict) => {
                            if pruned_target {
                                pruned_target_conflict += 1;
                            }
                        }
                        Err(_) => {
                            assert!(
                                !pruned_target,
                                "episode {episode} step {step}: pruned target \
                                 refused with an unexpected error"
                            );
                        }
                    }
                }
                55..=74 => {
                    total_pruned += store.prune_settled() as u64;
                }
                75..=89 => {
                    let h = targets[rng.below(targets.len() as u64) as usize];
                    store.record_boost(&h, 1 + rng.below(20));
                    store.adopt_heaviest();
                }
                _ => {
                    let h = targets[rng.below(targets.len() as u64) as usize];
                    store.adopt_genesis(&h, rng.below(64));
                }
            }
        }
    }

    eprintln!(
        "sweep counters: blocks={total_blocks} pruned={total_pruned} \
         finalize_calls={finalize_calls} finalize_ok={finalize_ok} \
         finalize_on_pruned_target={finalize_on_pruned_target} \
         pruned_target_ok_zero={pruned_target_ok_zero} \
         pruned_target_conflict={pruned_target_conflict} \
         pruned_target_switches={pruned_target_switches} \
         finalize_switches={finalize_switches}"
    );
    // Non-vacuity: the sweep must actually have built chains, pruned
    // states, and finalized pruned targets and switching targets.
    assert!(
        total_blocks >= 100,
        "sweep built only {total_blocks} blocks"
    );
    assert!(total_pruned > 0, "sweep never pruned a state");
    assert!(
        finalize_calls > 500,
        "sweep made only {finalize_calls} finalize calls"
    );
    assert!(finalize_ok > 0, "sweep never finalized successfully");
    assert!(
        finalize_on_pruned_target > 0,
        "sweep never finalized a target whose state was pruned"
    );
    // Every pruned-target call was classified: in place, Conflict,
    // or a switch (possible in general — see the directed pin — but
    // counted here as sweep data, not asserted either way).
    assert_eq!(
        pruned_target_ok_zero + pruned_target_conflict + pruned_target_switches,
        finalize_on_pruned_target,
        "some pruned-target finalize outcome went unclassified"
    );
    assert!(
        pruned_target_ok_zero > 0,
        "sweep never finalized a pruned target in place"
    );
    assert!(
        pruned_target_conflict > 0,
        "sweep never saw a pruned target refused as Conflict"
    );
    assert!(
        finalize_switches > 0,
        "sweep never switched the tip via finalize"
    );
}
