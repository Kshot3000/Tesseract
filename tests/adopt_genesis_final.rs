//! `adopt_genesis` vs the finalized block (issue #197, PR #192 follow-up).
//!
//! Pins the composition of the Genesis bootstrap decision
//! (`ChainStore::adopt_genesis`) with a non-genesis finalized block.
//! The other switch paths all bound the tip by the finalized block:
//! `add` refuses a switch onto a chain that does not descend from it
//! (`Added::ConflictsWithFinal`, src/chain.rs:474-476), `adopt_heaviest`
//! filters candidates to finalized descendants (src/chain.rs:196), and
//! `finalize` moves the tip onto the finalized chain whatever the
//! rollback limit (src/chain.rs:270-301). `adopt_genesis` checked
//! preference, pruned state and `k` only (src/chain.rs:549-567).
//!
//! Three tests, all on real forged headers under two ledger seeds:
//!
//! 1. the gap pin: finalize a block, hold a denser rival that branches
//!    off genesis (so it does not descend from the finalized block),
//!    within `k` rollback — what `adopt_genesis` does today;
//! 2. control: a denser *descendant* of the finalized block is still
//!    adopted (must hold before and after the fix);
//! 3. control: the bootstrap case (`finalized` = genesis) is unchanged
//!    (the issue #174 scenario shape, must hold before and after).
//!
//! Reproduce with:
//!
//! ```text
//! cargo test --release --test adopt_genesis_final -- --nocapture --test-threads=1
//! ```

use tesseract::block::Header;
use tesseract::chain::{Added, ChainStore};
use tesseract::forge::Forger;
use tesseract::hash::Hash;
use tesseract::ledger::Ledger;
use tesseract::params::Params;

const SEEDS: [[u8; 32]; 2] = [[42; 32], [7; 32]];

fn setup(n: usize, seed: [u8; 32]) -> (Ledger, Vec<Forger>) {
    let params = Params::small();
    let mut ledger = Ledger::new(params.clone(), seed);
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

fn genesis_hash() -> Hash {
    [0; 32]
}

fn add_all(store: &mut ChainStore, hs: &[&Header]) -> Vec<Added> {
    hs.iter().map(|h| store.add(h).unwrap()).collect()
}

/// The gap pin (issue #197, step 1): finalize a2, then hold a denser
/// rival b1..b4 that branches off genesis — so it does NOT descend from
/// the finalized block. The online rule refuses to follow b4
/// (`ConflictsWithFinal`) but stores it; `adopt_genesis` prefers it on
/// density (4 blocks in the window vs 2-3 for the tip's chain), the
/// 3-block rollback is within k = 10, and on main 04b59d2 nothing stops
/// the tip from leaving the finalized chain. This test PINNED THE
/// CURRENT BEHAVIOUR before the fix; the step-2 fix flips the adoption
/// assertion to a refusal (see the follow-up commit).
#[test]
fn pin_current_adopt_genesis_can_leave_finalized() {
    for &seed in &SEEDS {
        let (genesis, mut pools) = setup(2, seed);
        let mut store = ChainStore::new(genesis.clone(), 10);

        // Chain A (pool 0): a1, a2 early; a3 far after a2 (sparse tail).
        let a1 = forge_on(&genesis, &mut pools, 0, 0);
        let sa = after(&genesis, &a1);
        let a2 = forge_on(&sa, &mut pools, 0, a1.body.slot + 1);
        let sa2 = after(&sa, &a2);
        let a3 = forge_on(&sa2, &mut pools, 0, a2.body.slot + 100);

        // Finalize a2 while it is the tip: no rollback, finalized = a2.
        add_all(&mut store, &[&a1, &a2]);
        assert_eq!(store.finalize(&a2.hash()), Ok(0));
        assert_eq!(store.finalized(), a2.hash());

        // Online tip moves to a3 (descends from the finalized block).
        let added = add_all(&mut store, &[&a3]);
        assert!(matches!(added[0], Added::NewTip { rolled_back: 0 }));
        assert_eq!(store.tip_hash(), a3.hash());

        // Chain B (pool 1): b1..b4 forged after a2's slot, on top of
        // genesis — a denser rival that does NOT descend from a2.
        let b1 = forge_on(&genesis, &mut pools, 1, a2.body.slot + 1);
        let sb = after(&genesis, &b1);
        let b2 = forge_on(&sb, &mut pools, 1, b1.body.slot + 1);
        let sb = after(&sb, &b2);
        let b3 = forge_on(&sb, &mut pools, 1, b2.body.slot + 1);
        let sb = after(&sb, &b3);
        let b4 = forge_on(&sb, &mut pools, 1, b3.body.slot + 1);

        // The online rule refuses to follow b4 but stores it: the very
        // block `adopt_genesis` is about to be asked about.
        let added = add_all(&mut store, &[&b1, &b2, &b3, &b4]);
        assert!(
            matches!(added[3], Added::ConflictsWithFinal),
            "the online rule refuses the rival: it does not descend \
             from the finalized block"
        );

        let s = b4.body.slot;
        let dens_tip = store.density_after(&store.tip_hash(), &genesis_hash(), s);
        let dens_cand = store.density_after(&b4.hash(), &genesis_hash(), s);
        let prefers = store.genesis_prefers(&b4.hash(), s);
        let adopted = store.adopt_genesis(&b4.hash(), s);

        // Observed on main 04b59d2 (pre-fix), both seeds:
        assert_eq!(dens_cand, 4, "all four rival blocks land in the window");
        assert!(
            dens_tip < dens_cand,
            "the rival is denser in the window (ours {dens_tip} vs theirs {dens_cand})"
        );
        assert!(prefers, "the density rule prefers the rival");
        // PIN: current behaviour — adoption moves the tip OFF the
        // finalized chain. Flipped by the issue #197 fix.
        assert!(
            adopted,
            "pre-fix pin: adopt_genesis follows the rival despite \
             ConflictsWithFinal"
        );
        assert_eq!(store.tip_hash(), b4.hash());
        assert_eq!(store.finalized(), a2.hash(), "finalized itself unchanged");
        assert!(
            !store.is_ancestor(&store.finalized(), &store.tip_hash()),
            "the tip's chain no longer descends from the finalized block"
        );
        println!(
            "[seed {}] gap pin: finalized=a2 dens_tip={dens_tip} dens_cand={dens_cand} \
             prefers={prefers} rollback=3 k=10 adopted={adopted} \
             tip_left_final=true finalized_unchanged=true",
            seed[0]
        );
    }
}

/// Control (must hold before AND after the fix): a denser descendant of
/// the finalized block is still adopted. Construction: finalize a2;
/// d1, d2 (pool 1) descend from a2 and become the online tip; a3..a5
/// (pool 0, forged >= d2.slot + 100 each) descend from a2 too and are
/// longer, so the online tip ends on a5. In the window s = d2.slot the
/// tail a3..a5 cannot land (all forged after it), so the density rule
/// prefers d2 (2 vs 0) deterministically under any seed; the 3-block
/// rollback is within k = 10.
#[test]
fn control_denser_descendant_of_finalized_still_adopted() {
    for &seed in &SEEDS {
        let (genesis, mut pools) = setup(2, seed);
        let mut store = ChainStore::new(genesis.clone(), 10);

        let a1 = forge_on(&genesis, &mut pools, 0, 0);
        let sa = after(&genesis, &a1);
        let a2 = forge_on(&sa, &mut pools, 0, a1.body.slot + 1);
        let sa2 = after(&sa, &a2);

        add_all(&mut store, &[&a1, &a2]);
        assert_eq!(store.finalize(&a2.hash()), Ok(0));
        assert_eq!(store.finalized(), a2.hash());

        // Dense descendant chain d1, d2 (pool 1 on top of a2).
        let d1 = forge_on(&sa2, &mut pools, 1, a2.body.slot + 1);
        let sd1 = after(&sa2, &d1);
        let d2 = forge_on(&sd1, &mut pools, 1, d1.body.slot + 1);
        let added = add_all(&mut store, &[&d1, &d2]);
        assert!(matches!(added[0], Added::NewTip { rolled_back: 0 }));
        assert!(matches!(added[1], Added::NewTip { rolled_back: 0 }));
        assert_eq!(store.tip_hash(), d2.hash());

        // Sparse tail a3..a5 (pool 0 on top of a2), each forged at least
        // 100 slots after the previous — all after the window s = d2.slot.
        let a3 = forge_on(&sa2, &mut pools, 0, d2.body.slot + 100);
        let s_a3 = after(&sa2, &a3);
        let a4 = forge_on(&s_a3, &mut pools, 0, a3.body.slot + 100);
        let s_a4 = after(&s_a3, &a4);
        let a5 = forge_on(&s_a4, &mut pools, 0, a4.body.slot + 100);
        let added = add_all(&mut store, &[&a3, &a4, &a5]);
        assert!(matches!(added[0], Added::SideBranch));
        assert!(matches!(added[1], Added::SideBranch));
        assert!(matches!(added[2], Added::NewTip { .. }));
        assert_eq!(store.tip_hash(), a5.hash());
        assert_eq!(store.height(), 5);

        let s = d2.body.slot;
        // fork(a5, d2) = a2 (both descend a1 -> a2), so densities count
        // from a2, not genesis.
        let dens_tip = store.density_after(&store.tip_hash(), &a2.hash(), s);
        let dens_cand = store.density_after(&d2.hash(), &a2.hash(), s);
        // fork(a5, d2) = a2, so densities count from a2: the tail a3..a5
        // are all after s (0) and d1, d2 are both in the window (2).
        assert_eq!((dens_tip, dens_cand), (0, 2), "window holds d1, d2 only");
        let prefers = store.genesis_prefers(&d2.hash(), s);
        assert!(prefers, "the density rule prefers the dense descendant");
        let adopted = store.adopt_genesis(&d2.hash(), s);
        assert!(
            adopted,
            "a denser descendant of the finalized block is adopted"
        );
        assert_eq!(store.tip_hash(), d2.hash());
        assert_eq!(store.finalized(), a2.hash());
        assert!(
            store.is_ancestor(&store.finalized(), &store.tip_hash()),
            "the adopted chain still descends from the finalized block"
        );
        println!(
            "[seed {}] control descendant: dens_tip={dens_tip} dens_cand={dens_cand} \
             prefers={prefers} rollback=3 k=10 adopted={adopted} tip=d2 finalized=a2",
            seed[0]
        );
    }
}

/// Control (must hold before AND after the fix): the bootstrap case —
/// nothing finalized, `finalized` = genesis — is unchanged. This is the
/// issue #174 scenario 1 shape (denser a1..a3 vs sparse b1..b4, arrival
/// B then A, k = 10): the online rule ends on B4, the density rule
/// adopts A3. Under the fix the finalized check is vacuous here
/// (genesis is everyone's ancestor), so behaviour must be identical.
#[test]
fn control_bootstrap_finalized_genesis_unchanged() {
    for &seed in &SEEDS {
        let (genesis, mut pools) = setup(2, seed);
        let mut store = ChainStore::new(genesis.clone(), 10);

        let a1 = forge_on(&genesis, &mut pools, 0, 0);
        let sa = after(&genesis, &a1);
        let a2 = forge_on(&sa, &mut pools, 0, a1.body.slot + 1);
        let a3 = forge_on(&after(&sa, &a2), &mut pools, 0, a2.body.slot + 1);

        let b1 = forge_on(&genesis, &mut pools, 1, a3.body.slot + 1);
        let sb = after(&genesis, &b1);
        let b2 = forge_on(&sb, &mut pools, 1, b1.body.slot + 1);
        let sb = after(&sb, &b2);
        let b3 = forge_on(&sb, &mut pools, 1, b2.body.slot + 1);
        let sb = after(&sb, &b3);
        let b4 = forge_on(&sb, &mut pools, 1, b3.body.slot + 1);

        add_all(&mut store, &[&b1, &b2, &b3, &b4, &a1, &a2, &a3]);
        assert_eq!(store.finalized(), genesis_hash(), "nothing finalized");
        assert_eq!(
            store.tip_hash(),
            b4.hash(),
            "online rule follows the long chain"
        );
        assert_eq!(store.height(), 4);

        let s = a3.body.slot;
        let dens_tip = store.density_after(&store.tip_hash(), &genesis_hash(), s);
        let dens_cand = store.density_after(&a3.hash(), &genesis_hash(), s);
        assert_eq!((dens_tip, dens_cand), (0, 3));
        let prefers = store.genesis_prefers(&a3.hash(), s);
        assert!(prefers);
        let adopted = store.adopt_genesis(&a3.hash(), s);
        assert!(adopted, "bootstrap adoption still works");
        assert_eq!(store.tip_hash(), a3.hash());
        assert_eq!(store.height(), 3);
        println!(
            "[seed {}] control bootstrap: dens_tip={dens_tip} dens_cand={dens_cand} \
             prefers={prefers} rollback=4 k=10 adopted={adopted} tip=A3 finalized=genesis",
            seed[0]
        );
    }
}
