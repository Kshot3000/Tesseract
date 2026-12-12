//! Issue #314: a duplicate header must not smuggle a swapped body past
//! the `body_hash` check, in the chain store or the mempool.

use tesseract::block::{Block, Registration};
use tesseract::chain::{Added, ChainStore};
use tesseract::forge::Forger;
use tesseract::ledger::{Error, Ledger};
use tesseract::mempool::Mempool;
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

/// A genuine block by pool 1 carrying pool 0's epoch-2 commitment, that
/// registration, and a different registration a swapped body can claim.
fn fixture() -> (Ledger, Block, Registration, Registration) {
    let (genesis, mut pools) = setup();
    let spe = genesis.params.slots_per_epoch;
    let reg = Registration::Commitment {
        pool: pools[0].pool_id(),
        epoch: 2,
        commitment: pools[0].prepare_commitment(2, spe),
    };
    let other = Registration::Commitment {
        pool: pools[0].pool_id(),
        epoch: 3,
        commitment: pools[0].prepare_commitment(3, spe),
    };
    let mut view = genesis.clone();
    let s = (0..)
        .find(|&s| pools[1].check_leader(&mut view, s).is_some())
        .unwrap();
    let block = pools[1]
        .forge_block(&mut view, s, vec![reg.clone()])
        .unwrap();
    (genesis, block, reg, other)
}

#[test]
fn swapped_body_duplicate_is_wrong_body_hash_not_duplicate() {
    let (genesis, block, _reg, other) = fixture();
    let mut store = ChainStore::new(genesis, 10);
    assert_eq!(
        store.add_block(&block),
        Ok(Added::NewTip { rolled_back: 0 })
    );
    // The genuine duplicate is still a duplicate.
    assert_eq!(store.add_block(&block), Ok(Added::Duplicate));

    // Same stored header, swapped registrations or payload: the body
    // the header does not commit to is refused, as on a fresh store.
    let mut swapped = block.clone();
    swapped.registrations = vec![other];
    assert_eq!(store.add_block(&swapped), Err(Error::WrongBodyHash));
    let mut padded = block.clone();
    padded.payload = b"other txs".to_vec();
    assert_eq!(store.add_block(&padded), Err(Error::WrongBodyHash));
    let mut emptied = block;
    emptied.registrations = vec![];
    assert_eq!(store.add_block(&emptied), Err(Error::WrongBodyHash));
}

#[test]
fn mempool_ignores_a_body_the_header_does_not_commit_to() {
    let (_genesis, block, reg, other) = fixture();
    let mut mp = Mempool::new();
    assert!(mp.submit(reg.clone()));
    assert!(mp.submit(other.clone()));
    mp.include_block(&block);
    assert_eq!(mp.pending(), std::slice::from_ref(&other));

    // The swapped-body copy claims to carry `other`: it must neither
    // drain it from pending nor overwrite the real rollback record.
    let mut swapped = block.clone();
    swapped.registrations = vec![other.clone()];
    mp.include_block(&swapped);
    assert_eq!(mp.pending(), std::slice::from_ref(&other));
    assert_eq!(mp.rolled_back(&block.header.hash(), &[]), 1);
    assert_eq!(mp.pending(), &[other, reg]);
}

#[test]
fn mempool_first_record_wins_and_genuine_duplicate_still_drains() {
    let (_genesis, block, reg, other) = fixture();
    let mut mp = Mempool::new();
    // A swapped body arriving first records nothing at all.
    let mut swapped = block.clone();
    swapped.registrations = vec![other.clone()];
    assert!(mp.submit(other.clone()));
    mp.include_block(&swapped);
    assert_eq!(mp.pending(), std::slice::from_ref(&other));
    assert_eq!(mp.rolled_back(&block.header.hash(), &[]), 0);

    // The genuine block then records normally, and a genuine duplicate
    // copy still drains a late re-submission of what it carries (the
    // simulator's existing duplicate behaviour, unchanged).
    mp.include_block(&block);
    assert!(mp.submit(reg.clone()));
    mp.include_block(&block);
    assert_eq!(mp.pending(), std::slice::from_ref(&other));
    assert_eq!(mp.rolled_back(&block.header.hash(), &[]), 1);
    assert_eq!(mp.pending(), &[other, reg]);
}
