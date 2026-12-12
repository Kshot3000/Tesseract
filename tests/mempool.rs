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

/// A commitment with arbitrary bytes: the mempool keys on identity
/// only, so eviction tests do not need real iVRF commitments.
fn raw_commitment(pools: &[Forger], epoch: u64) -> Registration {
    Registration::Commitment {
        pool: pools[0].pool_id(),
        epoch,
        commitment: [7; 32],
    }
}

fn pending_epochs(mp: &Mempool) -> Vec<u64> {
    mp.pending()
        .iter()
        .map(|r| match r {
            Registration::Commitment { epoch, .. } => *epoch,
            Registration::OpCert { .. } | Registration::Anchor { .. } => u64::MAX,
        })
        .collect()
}

#[test]
fn capacity_evicts_the_oldest_fresh_entry_first() {
    let (_genesis, pools) = setup(1);
    let mut mp = Mempool::with_capacity(3);
    assert!(mp.submit(raw_commitment(&pools, 0)));
    assert!(mp.submit(raw_commitment(&pools, 1)));
    assert!(mp.submit(raw_commitment(&pools, 2)));
    // Full: each further fresh submission evicts the oldest fresh
    // entry, and the pending set never exceeds the capacity.
    assert!(mp.submit(raw_commitment(&pools, 3)));
    assert_eq!(pending_epochs(&mp), vec![1, 2, 3]);
    assert_eq!(mp.evicted(), 1);
    assert!(mp.submit(raw_commitment(&pools, 4)));
    assert_eq!(pending_epochs(&mp), vec![2, 3, 4]);
    assert_eq!(mp.evicted(), 2);
}

#[test]
fn rebroadcasts_survive_eviction_pressure_ahead_of_fresh_submissions() {
    let (genesis, mut pools) = setup(2);
    let spe = genesis.params.slots_per_epoch;
    let reg = commitment(&mut pools, 0, 2, spe);
    let mut mp = Mempool::with_capacity(3);
    assert!(mp.submit(reg.clone()));
    let block = forge_block_on(&genesis, &mut pools, 1, 0, vec![reg.clone()]);
    mp.include_block(&block);
    // The rollback turns the queued entry into a protected re-broadcast.
    assert_eq!(mp.rolled_back(&block.header.hash(), &[]), 1);

    assert!(mp.submit(raw_commitment(&pools, 10)));
    assert!(mp.submit(raw_commitment(&pools, 11)));
    // Full: [reg (re-broadcast), 10, 11]. Overflow evicts the oldest
    // FRESH entry (10), never the re-broadcast — evicting it first
    // would reintroduce the lost-commitment failure.
    assert!(mp.submit(raw_commitment(&pools, 12)));
    assert!(mp.pending().contains(&reg));
    assert!(!mp.pending().contains(&raw_commitment(&pools, 10)));
    assert_eq!(mp.evicted(), 1);
    // Issue #93 counters pin the survival edge: the protection held
    // without reaching the re-broadcast fallback or refusing anything.
    assert_eq!(mp.evicted_rebroadcast(), 0);
    assert_eq!(mp.refused_fresh(), 0);
}

#[test]
fn a_full_pool_of_rebroadcasts_refuses_fresh_but_not_rebroadcasts() {
    let (genesis, mut pools) = setup(2);
    let spe = genesis.params.slots_per_epoch;
    let a = commitment(&mut pools, 0, 2, spe);
    let b = commitment(&mut pools, 0, 3, spe);
    let mut mp = Mempool::with_capacity(2);

    // Queue a and b, carry each in turn, roll both back: the pending
    // set is now full and every entry is a protected re-broadcast.
    assert!(mp.submit(a.clone()));
    let block_a = forge_block_on(&genesis, &mut pools, 1, 0, vec![a.clone()]);
    mp.include_block(&block_a);
    assert_eq!(mp.rolled_back(&block_a.header.hash(), &[]), 1);
    assert!(mp.submit(b.clone()));
    let block_b = forge_block_on(
        &genesis,
        &mut pools,
        1,
        block_a.header.body.slot + 1,
        vec![b.clone()],
    );
    mp.include_block(&block_b);
    assert_eq!(mp.rolled_back(&block_b.header.hash(), &[]), 1);
    assert_eq!(mp.pending().len(), 2);

    // A fresh submission is refused rather than displacing either.
    assert!(!mp.submit(raw_commitment(&pools, 9)));
    assert_eq!(mp.pending().len(), 2);
    assert_eq!(mp.evicted(), 0);
    // Issue #93 counters pin the break edge: the refusal is counted,
    // and no eviction happened (nothing was displaced).
    assert_eq!(mp.refused_fresh(), 1);
    assert_eq!(mp.evicted_rebroadcast(), 0);

    // A third re-broadcast still gets in, evicting the oldest
    // re-broadcast (FIFO among equals): carry a out, queue and carry
    // c, then roll c and a back in that order.
    let c = commitment(&mut pools, 0, 4, spe);
    let block_a2 = forge_block_on(
        &genesis,
        &mut pools,
        1,
        block_b.header.body.slot + 1,
        vec![a.clone()],
    );
    mp.include_block(&block_a2);
    assert!(mp.submit(c.clone()));
    let block_c = forge_block_on(
        &genesis,
        &mut pools,
        1,
        block_a2.header.body.slot + 1,
        vec![c.clone()],
    );
    mp.include_block(&block_c);
    assert_eq!(mp.rolled_back(&block_c.header.hash(), &[]), 1);
    // Pending is [b, c], both re-broadcasts; a's re-broadcast evicts b.
    assert_eq!(mp.rolled_back(&block_a2.header.hash(), &[]), 1);
    assert!(mp.pending().contains(&c));
    assert!(mp.pending().contains(&a));
    assert!(!mp.pending().contains(&b));
    assert_eq!(mp.evicted(), 1);
    // The FIFO-among-equals eviction is counted as a protected
    // re-broadcast eviction: the bound discarded a recovery path.
    assert_eq!(mp.evicted_rebroadcast(), 1);
    assert_eq!(mp.refused_fresh(), 1);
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

#[test]
fn capacity_zero_queues_nothing_and_counts_refusals_honestly() {
    // Issue #347: capacity 0 is a true zero, never clamped to 1.
    // Nothing queues, so a repeat fresh submission is another refusal
    // (there is no pending identity to duplicate), and a rollback
    // re-broadcast is refused too — but it is not a fresh submission
    // and it is not already pending.
    let (genesis, mut pools) = setup(2);
    let spe = genesis.params.slots_per_epoch;
    let reg = commitment(&mut pools, 0, 2, spe);
    let mut mp = Mempool::with_capacity(0);
    assert!(!mp.submit(reg.clone()));
    assert!(!mp.submit(reg.clone()));
    assert!(mp.is_empty());
    assert_eq!(mp.refused_fresh(), 2);
    assert_eq!(mp.evicted(), 0);

    // A block can still be recorded in flight (it was forged
    // elsewhere); its rollback has nowhere to re-queue to. The record
    // is consumed — capacity never changes, so a retry could never
    // succeed — and the loss is counted as a refusal, not hidden.
    let block = forge_block_on(&genesis, &mut pools, 1, 0, vec![reg.clone()]);
    mp.include_block(&block);
    let out = mp.rolled_back_detail(&block.header.hash(), &[]);
    assert_eq!(out.requeued, 0);
    assert_eq!(out.landed, 0);
    assert_eq!(
        out.already_pending, 0,
        "nothing can be pending at capacity 0"
    );
    assert_eq!(out.refused, 1);
    assert!(!out.no_record);
    assert!(mp.is_empty());
    assert_eq!(mp.refused_fresh(), 2, "a re-broadcast is not fresh");
    assert_eq!(mp.refused_rebroadcast(), 1);
    assert_eq!(mp.evicted(), 0);
    assert!(mp.rolled_back_detail(&block.header.hash(), &[]).no_record);
}

#[test]
fn capacity_one_controls_are_unchanged() {
    // Issue #347 control: at capacity 1 a genuine duplicate is still
    // already-pending and a fresh submission is still refused rather
    // than displacing the protected re-broadcast.
    let (genesis, mut pools) = setup(2);
    let spe = genesis.params.slots_per_epoch;
    let reg = commitment(&mut pools, 0, 2, spe);
    let mut mp = Mempool::with_capacity(1);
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
    assert_eq!(mp.rolled_back_detail(&a.header.hash(), &[]).requeued, 1);
    let dup = mp.rolled_back_detail(&b.header.hash(), &[]);
    assert_eq!(dup.requeued, 0);
    assert_eq!(dup.already_pending, 1);
    assert_eq!(dup.refused, 0);
    assert_eq!(mp.refused_rebroadcast(), 0);
    assert!(!mp.submit(raw_commitment(&pools, 9)));
    assert_eq!(mp.refused_fresh(), 1);
    assert_eq!(mp.pending(), std::slice::from_ref(&reg));
}
