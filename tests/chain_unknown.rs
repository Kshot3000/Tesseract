//! Unknown-hash and non-ancestor inputs to chain selection (issue
//! #301): `density_after` used to panic on the stored-block map and
//! count a stored non-ancestor fork from the chain start, and
//! genesis counted as an unknown hash's ancestor.

use tesseract::block::Header;
use tesseract::chain::{ChainStore, FinalizeError};
use tesseract::forge::Forger;
use tesseract::justification::Justification;
use tesseract::ledger::Ledger;
use tesseract::params::Params;

const GENESIS: [u8; 32] = [0; 32];
const UNKNOWN: [u8; 32] = [9; 32];

/// A two-block chain plus a stored one-block rival branch.
fn setup() -> (ChainStore, Vec<Header>, Header) {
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
    let forge = |state: &Ledger, pools: &mut [Forger], i: usize, from: u64| {
        let mut view = state.clone();
        let s = (from..)
            .find(|&s| pools[i].check_leader(&mut view, s).is_some())
            .unwrap();
        pools[i].forge(&mut view, s, b"txs").unwrap()
    };
    let a1 = forge(&ledger, &mut pools, 0, 0);
    let mut state = ledger.clone();
    state.apply(&a1).unwrap();
    let a2 = forge(&state, &mut pools, 0, a1.body.slot + 1);
    let rival = forge(&ledger, &mut pools, 1, 0);
    let mut store = ChainStore::new(ledger, 10);
    store.add(&a1).unwrap();
    store.add(&a2).unwrap();
    store.add(&rival).unwrap();
    (store, vec![a1, a2], rival)
}

#[test]
fn density_refuses_unknown_and_non_ancestor_hashes() {
    let (store, hs, rival) = setup();
    let tip = hs[1].hash();
    // Used to panic ("no entry found for key") in ancestry / slot_of.
    assert_eq!(store.density_after(&UNKNOWN, &GENESIS, u64::MAX), None);
    assert_eq!(store.density_after(&tip, &UNKNOWN, u64::MAX), None);
    assert_eq!(store.density_after(&UNKNOWN, &UNKNOWN, u64::MAX), None);
    // A stored rival fork used to count both blocks from chain start;
    // a descendant is not its ancestor's fork either.
    assert_eq!(store.density_after(&tip, &rival.hash(), u64::MAX), None);
    assert_eq!(store.density_after(&hs[0].hash(), &tip, u64::MAX), None);
    assert_eq!(store.density_after(&GENESIS, &tip, u64::MAX), None);
    // Stored counts are unchanged, and a real zero stays Some(0).
    assert_eq!(store.density_after(&tip, &GENESIS, u64::MAX), Some(2));
    assert_eq!(store.density_after(&tip, &hs[0].hash(), u64::MAX), Some(1));
    assert_eq!(store.density_after(&tip, &tip, u64::MAX), Some(0));
    assert_eq!(store.density_after(&GENESIS, &GENESIS, u64::MAX), Some(0));
}

#[test]
fn unknown_hashes_fail_closed_across_selection() {
    let (mut store, hs, _) = setup();
    let tip = hs[1].hash();
    // Genesis used to be an unknown hash's ancestor.
    assert!(!store.is_ancestor(&GENESIS, &UNKNOWN));
    assert!(!store.is_ancestor(&UNKNOWN, &tip));
    assert!(!store.is_ancestor(&tip, &UNKNOWN));
    assert!(!store.is_ancestor(&UNKNOWN, &UNKNOWN));
    assert!(store.is_ancestor(&GENESIS, &tip));
    assert!(store.is_ancestor(&GENESIS, &GENESIS));
    // The other selection paths refuse it too, tip unmoved.
    assert_eq!(store.chain_weight(&UNKNOWN), None);
    assert_eq!(store.height_of(&UNKNOWN), None);
    assert!(!store.record_boost(&UNKNOWN, 15));
    assert!(!store.genesis_prefers(&UNKNOWN, u64::MAX));
    assert!(!store.adopt_genesis(&UNKNOWN, u64::MAX));
    assert_eq!(store.finalize(&UNKNOWN), Err(FinalizeError::Unknown));
    assert!(Justification::build(&store, &GENESIS, [&UNKNOWN]).is_none());
    assert!(Justification::build(&store, &UNKNOWN, [&tip]).is_none());
    assert_eq!(store.tip_hash(), tip);
}
