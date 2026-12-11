//! Atomicity of the direct `Ledger` apply paths: a block or header that
//! fails validation leaves the ledger exactly as it was. SPEC says a
//! registration that fails validation invalidates the whole block, so a
//! registration is never half-applied; `ChainStore` always had that
//! property by applying to a scratch clone, and these tests pin it for
//! the public direct and sync paths too.

use tesseract::block::{Block, Header, Registration};
use tesseract::forge::Forger;
use tesseract::ledger::{Error, Ledger, VerifyCache};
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

/// Pool `i` forges a header at its first leader slot after `from`, on `state`.
fn forge_on(state: &Ledger, pools: &mut [Forger], i: usize, from: u64) -> Header {
    let mut view = state.clone();
    let s = (from..)
        .find(|&s| pools[i].check_leader(&mut view, s).is_some())
        .unwrap();
    pools[i].forge(&mut view, s, b"txs").unwrap()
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

/// A valid epoch-2 commitment for pool 0 followed by a commitment for a
/// pool that does not exist: the second registration fails, so neither
/// the header nor the first registration may survive.
fn poisoned_regs(ledger: &Ledger, pools: &mut [Forger]) -> (Registration, Vec<Registration>) {
    let c = pools[0].prepare_commitment(2, ledger.params.slots_per_epoch);
    let valid = Registration::Commitment {
        pool: pools[0].pool_id(),
        epoch: 2,
        commitment: c,
    };
    let regs = vec![
        valid.clone(),
        Registration::Commitment {
            pool: [99; 32],
            epoch: 2,
            commitment: [7; 32],
        },
    ];
    (valid, regs)
}

#[test]
fn failed_block_leaves_no_trace_on_the_direct_path() {
    let (genesis, mut pools) = setup();
    let spe = genesis.params.slots_per_epoch;
    let (valid, regs) = poisoned_regs(&genesis, &mut pools);
    let bad = forge_block_on(&genesis, &mut pools, 1, 0, regs);

    let mut direct = genesis.clone();
    assert_eq!(direct.apply_block(&bad), Err(Error::UnknownPool));
    // Neither the header nor the first, valid registration survived.
    assert_eq!(direct.tip(), genesis.tip());
    assert_eq!(
        direct.preview_next_nonce(None),
        genesis.preview_next_nonce(None)
    );

    // Control: the same valid registration in a block without the bad
    // one still applies (pool 1's next leader slot; the hash KES refuses
    // to sign one slot twice).
    let good = forge_block_on(
        &genesis,
        &mut pools,
        1,
        bad.header.body.slot + 1,
        vec![valid],
    );
    let mut control = genesis.clone();
    assert_eq!(control.apply_block(&good), Ok(()));
    assert_eq!(
        control.tip(),
        Some((good.header.hash(), 0, good.header.body.slot))
    );

    // Pool 0 still has no epoch-2 commitment on the state the failed
    // block was offered to.
    let h = forge_on(&genesis, &mut pools, 0, 2 * spe);
    assert_eq!(direct.apply(&h), Err(Error::NoCommitment { epoch: 2 }));
    assert_eq!(direct.tip(), genesis.tip());
}

#[test]
fn failed_sync_block_leaves_exactly_the_blocks_before_it() {
    let (genesis, mut pools) = setup();
    let spe = genesis.params.slots_per_epoch;
    let (_valid, regs) = poisoned_regs(&genesis, &mut pools);

    let first = forge_block_on(&genesis, &mut pools, 1, 0, vec![]);
    let mut after_first = genesis.clone();
    after_first.apply_block(&first).unwrap();
    let bad = forge_block_on(
        &after_first,
        &mut pools,
        1,
        first.header.body.slot + 1,
        regs,
    );

    let mut sync = genesis.clone();
    assert_eq!(
        sync.apply_blocks(&[first, bad], 1),
        Err((1, Error::UnknownPool))
    );
    // The documented contract: the blocks before the failure are applied,
    // and nothing of the failing block is.
    assert_eq!(sync.tip(), after_first.tip());
    assert_eq!(
        sync.preview_next_nonce(None),
        after_first.preview_next_nonce(None)
    );
    let h = forge_on(&after_first, &mut pools, 0, 2 * spe);
    assert_eq!(sync.apply(&h), Err(Error::NoCommitment { epoch: 2 }));
    assert_eq!(sync.tip(), after_first.tip());
}

#[test]
fn failed_header_does_not_finalise_epoch_nonces() {
    let (mut genesis, mut pools) = setup();
    let spe = genesis.params.slots_per_epoch;
    // Pool 0's epoch-2 commitment, on chain in time, so an epoch-2 header
    // gets past the commitment check and reaches the nonce resolution
    // that finalises epoch 2 before the leader proof is checked.
    pools[0].commit(&mut genesis, 2, Some(0)).unwrap();
    let mut h = forge_on(&genesis, &mut pools, 0, 2 * spe);
    h.body.leader_proof.value[0] ^= 1;

    // Finalising epoch 2 here would fix its nonce from the accumulator
    // as it stands now, before epoch 1's later blocks feed it, and clear
    // that accumulator — a rejected header moving the ledger.
    let mut direct = genesis.clone();
    assert_eq!(direct.apply(&h), Err(Error::BadLeaderProof));
    assert_eq!(direct.tip(), genesis.tip());
    assert_eq!(
        direct.preview_next_nonce(None),
        genesis.preview_next_nonce(None)
    );

    let mut cached = genesis.clone();
    assert_eq!(
        cached.apply_with(&h, &VerifyCache::default()),
        Err(Error::BadLeaderProof)
    );
    assert_eq!(cached.tip(), genesis.tip());
    assert_eq!(
        cached.preview_next_nonce(None),
        genesis.preview_next_nonce(None)
    );
}
