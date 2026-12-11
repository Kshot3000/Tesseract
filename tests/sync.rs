//! Parallel header pre-verification for sync (SPEC §7c): the expensive
//! checks of a run of headers run ahead of time on several threads, and
//! applying the run in order then accepts and rejects exactly what plain
//! `apply_block` does.

use tesseract::block::{Block, Registration};
use tesseract::forge::Forger;
use tesseract::kes::{KesScheme, KesSig};
use tesseract::ledger::{Error, Ledger, VerifyCache};
use tesseract::params::Params;

/// A single honest chain over `epochs` epochs of `Params::small()`, with
/// commitments carried in blocks and, under the anchored scheme, pool 0's
/// period anchors carried in blocks while the other pools' headers
/// self-anchor. Returns the genesis state and the blocks in order.
fn chain(kes: KesScheme, pools_n: usize, epochs: u64) -> (Ledger, Vec<Block>) {
    let params = Params::small().with_kes(kes);
    let mut genesis = Ledger::new(params.clone(), [42; 32]);
    let mut pools: Vec<Forger> = (0..pools_n)
        .map(|i| Forger::new(&[i as u8 + 90; 32], &params))
        .collect();
    for p in pools.iter_mut() {
        p.register(&mut genesis, 100).unwrap();
        p.commit(&mut genesis, 0, None).unwrap();
        p.commit(&mut genesis, 1, None).unwrap();
    }
    let mut state = genesis.clone();
    let mut pending: Vec<Registration> = Vec::new();
    let mut blocks = Vec::new();
    for slot in 1..epochs * params.slots_per_epoch {
        if params.slot_in_epoch(slot) == 0 {
            let e = params.epoch_of(slot) + 2;
            for p in pools.iter_mut() {
                let commitment = p.prepare_commitment(e, params.slots_per_epoch);
                pending.push(Registration::Commitment {
                    pool: p.pool_id(),
                    epoch: e,
                    commitment,
                });
            }
        }
        if kes == KesScheme::HashAnchored && params.slot_in_kes_period(slot) == 0 {
            let next = params.kes_period_of(slot).unwrap() + 1;
            pending.extend(pools[0].anchor(next));
        }
        let Some(i) =
            (0..pools_n).find(|&i| pools[i].check_leader(&mut state.clone(), slot).is_some())
        else {
            continue;
        };
        let mut view = state.clone();
        let block = pools[i]
            .forge_block(&mut view, slot, std::mem::take(&mut pending))
            .expect("leader forges");
        state.apply_block(&block).expect("honest block applies");
        blocks.push(block);
    }
    (genesis, blocks)
}

fn sequential(genesis: &Ledger, blocks: &[Block]) -> Ledger {
    let mut s = genesis.clone();
    for b in blocks {
        s.apply_block(b).unwrap();
    }
    s
}

#[test]
fn batched_sync_matches_sequential_apply() {
    for kes in [KesScheme::HashAnchored, KesScheme::HashWots] {
        let (genesis, blocks) = chain(kes, 4, 3);
        assert!(blocks.len() > 200, "{} blocks", blocks.len());
        let mut seq = sequential(&genesis, &blocks);
        for threads in [1, 2, 4] {
            let mut par = genesis.clone();
            let hits = par.apply_blocks(&blocks, threads).unwrap();
            assert_eq!(par.tip(), seq.tip(), "{kes:?} threads={threads}");
            // Same nonce state: the next epoch's nonce agrees.
            assert_eq!(par.nonce_for(4), seq.nonce_for(4));
            // On an honest chain every header reuses its parallel check:
            // later epochs' nonces, commitments and anchors are all
            // worked out from the run itself.
            assert_eq!(hits, blocks.len(), "{kes:?} threads={threads}");
        }
    }
}

#[test]
fn anchored_chain_reuses_self_anchoring_and_short_headers() {
    let (genesis, blocks) = chain(KesScheme::HashAnchored, 4, 1);
    let full = blocks
        .iter()
        .filter(|b| matches!(b.header.kes_sig, Some(KesSig::Hash(_))))
        .count();
    assert!(full > 0, "pools 1-3 self-anchor");
    let headers: Vec<_> = blocks.iter().map(|b| &b.header).collect();
    // From headers alone, pool 0's anchors (registered in block bodies)
    // are unknown, but the anchors self-anchoring headers prove are not.
    let from_headers = genesis.preverify(&headers, 4);
    // With the bodies, every input is known ahead: every header has an
    // entry.
    let cache = genesis.preverify_blocks(&blocks, 4);
    assert!(from_headers.len() < cache.len());
    assert_eq!(cache.len(), blocks.len());
    let mut par = genesis.clone();
    let mut hits = 0;
    for b in &blocks {
        hits += par.apply_block_with(b, &cache).unwrap() as usize;
    }
    assert_eq!(par.tip(), sequential(&genesis, &blocks).tip());
    assert_eq!(hits, blocks.len());
}

#[test]
fn a_tampered_header_fails_at_the_same_block_with_the_same_error() {
    let (genesis, mut blocks) = chain(KesScheme::HashAnchored, 4, 1);
    let j = blocks.len() / 2;
    match blocks[j].header.kes_sig.as_mut().unwrap() {
        KesSig::Slot(s) => s.wots[0][0] ^= 1,
        KesSig::Hash(s) => s.wots[0][0] ^= 1,
        KesSig::MlDsa(_) => unreachable!(),
    }
    let mut seq = genesis.clone();
    let mut seq_err = None;
    for (i, b) in blocks.iter().enumerate() {
        if let Err(e) = seq.apply_block(b) {
            seq_err = Some((i, e));
            break;
        }
    }
    assert_eq!(seq_err, Some((j, Error::BadKesSignature)));
    let mut par = genesis.clone();
    assert_eq!(
        par.apply_blocks(&blocks, 4),
        Err((j, Error::BadKesSignature))
    );
    // Blocks before the bad one were applied, the bad one was not.
    assert_eq!(par.tip(), seq.tip());
}

#[test]
fn a_cache_from_another_state_is_never_used() {
    let (genesis, blocks) = chain(KesScheme::HashAnchored, 4, 1);
    let headers: Vec<_> = blocks.iter().map(|b| &b.header).collect();
    // The same pools and chain under another genesis nonce: every
    // leader-proof input differs, so no entry's key can match, and the
    // headers fail as they would without a cache.
    let mut other = Ledger::new(genesis.params.clone(), [43; 32]);
    let params = genesis.params.clone();
    for i in 0..4 {
        let mut p = Forger::new(&[i as u8 + 90; 32], &params);
        p.register(&mut other, 100).unwrap();
        p.commit(&mut other, 0, None).unwrap();
        p.commit(&mut other, 1, None).unwrap();
    }
    let cache = genesis.preverify(&headers, 2);
    assert!(!cache.is_empty());
    let mut plain = other.clone();
    let mut cached = other.clone();
    let e1 = plain.apply_block(&blocks[0]).unwrap_err();
    let e2 = cached.apply_block_with(&blocks[0], &cache).unwrap_err();
    assert_eq!(e1, e2);
    // An empty cache is plain `apply`.
    let mut s = genesis.clone();
    for b in &blocks {
        assert!(!s.apply_block_with(b, &VerifyCache::default()).unwrap());
    }
    assert_eq!(s.tip(), sequential(&genesis, &blocks).tip());
}
