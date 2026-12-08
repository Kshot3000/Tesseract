//! Mempool re-submission (SPEC §12): a registration whose carrying block
//! is rolled back returns to the pending set, unless the same registration
//! already landed on the chain that replaced the block.

use tesseract::block::{Block, Registration};
use tesseract::forge::Forger;
use tesseract::kes::KesKey;
use tesseract::ledger::Ledger;
use tesseract::mempool::Mempool;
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

/// Pool `i` forges a block carrying `regs` at its first leader slot after
/// `from`, on `state`.
fn forge_block_on(
    state: &Ledger,
    pools: &mut [Forger],
    i: usize,
    from: u64,
    regs: Vec<Registration>,
) -> Block {
    let mut view = state.clone();
    let s = (from..)
        .find(|&s| pools[i].check_leader(&mut view, s).is_some())
        .unwrap();
    pools[i].forge_block(&mut view, s, regs).unwrap()
}

fn commitment(pools: &mut [Forger], i: usize, epoch: u64, spe: u64) -> Registration {
    Registration::Commitment {
        pool: pools[i].pool_id(),
        epoch,
        commitment: pools[i].prepare_commitment(epoch, spe),
    }
}

#[test]
fn submit_dedups_by_identity_and_the_first_one_wins() {
    let (genesis, mut pools) = setup(1);
    let spe = genesis.params.slots_per_epoch;
    let mut mp = Mempool::new();

    let first = commitment(&mut pools, 0, 2, spe);
    assert!(mp.submit(first.clone()));
    // Same pool and epoch, different commitment bytes: the ledger takes
    // the first commitment on a branch, so the mempool keeps the first
    // submission too.
    let rival = Registration::Commitment {
        pool: pools[0].pool_id(),
        epoch: 2,
        commitment: [7; 32],
    };
    assert!(!mp.submit(rival));
    assert_eq!(mp.pending(), std::slice::from_ref(&first));

    // A different epoch is a different registration.
    let next = commitment(&mut pools, 0, 3, spe);
    assert!(mp.submit(next));
    assert_eq!(mp.pending().len(), 2);
}

#[test]
fn opcert_identity_includes_the_counter() {
    let (genesis, pools) = setup(1);
    let params = genesis.params.clone();
    let scheme_id = params.scheme_id_at(0);
    let kes = KesKey::generate(
        params.kes_scheme(),
        &[7; 32],
        params.max_kes_periods,
        params.slots_per_kes_period,
    );
    let reg = |counter: u64| Registration::OpCert {
        pool: pools[0].pool_id(),
        opcert: pools[0]
            .cold
            .issue_opcert(scheme_id, None, kes.public_key(), counter, 0),
    };
    let mut mp = Mempool::new();
    assert!(mp.submit(reg(1)));
    assert!(!mp.submit(reg(1))); // same counter: a duplicate
    assert!(mp.submit(reg(2))); // a rotation is a new registration
    assert_eq!(mp.pending().len(), 2);
}

#[test]
fn inclusion_drains_pending_and_rollback_resubmits() {
    let (genesis, mut pools) = setup(2);
    let spe = genesis.params.slots_per_epoch;
    let reg = commitment(&mut pools, 0, 2, spe);
    let mut mp = Mempool::new();
    assert!(mp.submit(reg.clone()));

    let block = forge_block_on(&genesis, &mut pools, 1, 0, vec![reg.clone()]);
    mp.include_block(&block);
    assert!(mp.is_empty(), "carried registrations leave the pending set");

    // The carrying block is rolled back and nothing replaced it: the
    // registration comes back, once. The block's record is consumed, so
    // a second report of the same rollback re-queues nothing.
    assert_eq!(mp.rolled_back(&block.header.hash(), &[]), 1);
    assert_eq!(mp.pending(), std::slice::from_ref(&reg));
    assert_eq!(mp.rolled_back(&block.header.hash(), &[]), 0);
}

#[test]
fn rollback_does_not_resubmit_what_landed_on_the_surviving_chain() {
    let (genesis, mut pools) = setup(2);
    let spe = genesis.params.slots_per_epoch;
    let reg = commitment(&mut pools, 0, 2, spe);
    let mut mp = Mempool::new();
    assert!(mp.submit(reg.clone()));

    // Two competing blocks carry the same registration (the equivocation
    // shape: same registrations, different bodies).
    let a = forge_block_on(&genesis, &mut pools, 1, 0, vec![reg.clone()]);
    let b = forge_block_on(
        &genesis,
        &mut pools,
        1,
        a.header.body.slot + 1,
        vec![reg.clone()],
    );
    mp.include_block(&a);
    mp.include_block(&b);
    assert!(mp.is_empty());

    // A rolls back, but B — carrying the same registration — is on the
    // surviving chain: nothing to re-submit.
    assert_eq!(
        mp.rolled_back(&a.header.hash(), std::slice::from_ref(&reg)),
        0
    );
    assert!(mp.is_empty());

    // If B later rolls back too with no replacement, the registration
    // finally returns.
    assert_eq!(mp.rolled_back(&b.header.hash(), &[]), 1);
    assert_eq!(mp.pending(), std::slice::from_ref(&reg));
}

#[test]
fn settled_blocks_forget_their_registrations() {
    let (genesis, mut pools) = setup(2);
    let spe = genesis.params.slots_per_epoch;
    let reg = commitment(&mut pools, 0, 2, spe);
    let mut mp = Mempool::new();
    assert!(mp.submit(reg.clone()));

    let block = forge_block_on(&genesis, &mut pools, 1, 0, vec![reg]);
    mp.include_block(&block);
    mp.settled(&block.header.hash());
    // Past the rollback limit the block cannot leave the chain, so a
    // (spurious) rollback report re-queues nothing.
    assert_eq!(mp.rolled_back(&block.header.hash(), &[]), 0);
    assert!(mp.is_empty());
}
