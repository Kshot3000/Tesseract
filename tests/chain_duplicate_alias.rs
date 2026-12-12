//! Issue #385: the chain store's duplicate shortcut must key on the
//! exact submission, not only the lossy header hash. Issue #308 showed
//! `Header::encode` is not injective over in-memory public-field
//! headers, and #314 closed the swapped body; here a different header
//! or body sharing a stored hash is validated on its own merits, an
//! exact resubmission stays `Duplicate`, and the stored entry is never
//! overwritten.

use tesseract::block::{Block, Header, Registration};
use tesseract::chain::{Added, ChainStore};
use tesseract::forge::Forger;
use tesseract::kes::{KesKey, KesScheme, KesSig};
use tesseract::ledger::{Error, Ledger};
use tesseract::params::Params;

fn setup(params: Params, n: usize) -> (Ledger, Vec<Forger>) {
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

fn forge_on(state: &Ledger, pools: &mut [Forger], i: usize, from: u64) -> Header {
    let mut view = state.clone();
    let s = (from..)
        .find(|&s| pools[i].check_leader(&mut view, s).is_some())
        .unwrap();
    pools[i].forge(&mut view, s, b"txs").unwrap()
}

fn offset_alias(header: &Header) -> Header {
    let mut alias = header.clone();
    match alias.kes_sig.as_mut().unwrap() {
        KesSig::Hash(s) => s.offset += 1 << 32,
        other => panic!("expected hash KES, got {other:?}"),
    }
    assert_ne!(alias, *header);
    assert_eq!(alias.encode(), header.encode(), "the alias premise");
    assert_eq!(alias.hash(), header.hash());
    alias
}

#[test]
fn hash_kes_offset_alias_is_refused_not_duplicate() {
    let (genesis, mut pools) = setup(Params::small().with_kes(KesScheme::HashWots), 1);
    let header = forge_on(&genesis, &mut pools, 0, 0);
    let alias = offset_alias(&header);

    // Fresh, the alias is refused.
    let mut fresh = ChainStore::new(genesis.clone(), 10);
    assert_eq!(fresh.add(&alias), Err(Error::BadKesSignature));

    let mut store = ChainStore::new(genesis, 10);
    assert_eq!(store.add(&header), Ok(Added::NewTip { rolled_back: 0 }));
    assert_eq!(store.add(&header), Ok(Added::Duplicate), "exact control");
    assert_eq!(
        store.add(&alias),
        Err(Error::BadKesSignature),
        "a stored header must not change the verdict on a different one"
    );
    // The stored entry is untouched, bit for bit.
    assert_eq!(store.block_count(), 1);
    assert_eq!(store.tip_hash(), header.hash());
    assert_eq!(store.header(&header.hash()), Some(&header));
    assert_eq!(store.chain(), vec![header.hash()]);
}

#[test]
fn ml_dsa_boundary_alias_is_refused_not_duplicate() {
    let (genesis, mut pools) = setup(Params::small().with_kes(KesScheme::MlDsa44), 1);
    let header = forge_on(&genesis, &mut pools, 0, 0);
    let mut alias = header.clone();
    match alias.kes_sig.as_mut().unwrap() {
        KesSig::MlDsa(s) => {
            let byte = s.vk.pop().unwrap();
            s.sig.insert(0, byte);
        }
        other => panic!("expected ML-DSA KES, got {other:?}"),
    }
    assert_ne!(alias, header);
    assert_eq!(alias.encode(), header.encode(), "the alias premise");
    assert_eq!(alias.hash(), header.hash());

    let mut fresh = ChainStore::new(genesis.clone(), 10);
    assert_eq!(fresh.add(&alias), Err(Error::BadKesSignature));

    let mut store = ChainStore::new(genesis, 10);
    assert_eq!(store.add(&header), Ok(Added::NewTip { rolled_back: 0 }));
    assert_eq!(store.add(&header), Ok(Added::Duplicate), "exact control");
    assert_eq!(store.add(&alias), Err(Error::BadKesSignature));
    assert_eq!(store.block_count(), 1);
    assert_eq!(store.header(&header.hash()), Some(&header));
}

/// A genuine block by pool 1 carrying pool 0's next operational
/// certificate and then its epoch-2 commitment, plus the body alias
/// that folds the commitment's encoding into the certificate's
/// unframed cold signature: identical body bytes, a different
/// registration list a fresh store refuses.
fn body_fixture() -> (Ledger, Block, Block) {
    let (genesis, mut pools) = setup(Params::small(), 2);
    let params = genesis.params.clone();
    let new_kes = KesKey::generate(
        params.kes_scheme(),
        &[7; 32],
        params.max_kes_periods,
        params.slots_per_kes_period,
    );
    let opcert = Registration::OpCert {
        pool: pools[0].pool_id(),
        opcert: pools[0].cold.issue_opcert(
            params.scheme_id_at(0),
            None,
            new_kes.public_key(),
            1,
            0,
        ),
    };
    let commitment = Registration::Commitment {
        pool: pools[0].pool_id(),
        epoch: 2,
        commitment: pools[0].prepare_commitment(2, params.slots_per_epoch),
    };
    let mut view = genesis.clone();
    let s = (0..)
        .find(|&s| pools[1].check_leader(&mut view, s).is_some())
        .unwrap();
    let block = pools[1]
        .forge_block(&mut view, s, vec![opcert.clone(), commitment.clone()])
        .unwrap();

    let mut folded = Vec::new();
    commitment.encode(&mut folded);
    let Registration::OpCert { pool, mut opcert } = opcert else {
        unreachable!()
    };
    opcert.cold_sig.extend_from_slice(&folded);
    let mut alias = block.clone();
    alias.registrations = vec![Registration::OpCert { pool, opcert }];
    assert_ne!(alias.registrations, block.registrations);
    assert_eq!(alias.body_bytes(), block.body_bytes(), "the alias premise");
    assert_eq!(alias.header, block.header);
    (genesis, block, alias)
}

#[test]
fn body_alias_is_refused_not_duplicate() {
    let (genesis, block, alias) = body_fixture();

    let mut fresh = ChainStore::new(genesis.clone(), 10);
    assert_eq!(fresh.add_block(&alias), Err(Error::BadOpCert));

    let mut store = ChainStore::new(genesis, 10);
    assert_eq!(
        store.add_block(&block),
        Ok(Added::NewTip { rolled_back: 0 })
    );
    assert_eq!(
        store.add_block(&block),
        Ok(Added::Duplicate),
        "exact control"
    );
    // The exact header alone is a duplicate of the stored block too.
    assert_eq!(store.add(&block.header), Ok(Added::Duplicate));
    assert_eq!(
        store.add_block(&alias),
        Err(Error::BadOpCert),
        "identical body bytes must not smuggle a different registration list"
    );
    // A header alias on the block path is refused the same way.
    let mut header_alias = block.clone();
    header_alias.header = offset_alias(&block.header);
    assert_eq!(store.add_block(&header_alias), Err(Error::BadKesSignature));
    assert_eq!(store.block_count(), 1);
    assert_eq!(store.tip_hash(), block.header.hash());
    assert_eq!(store.header(&block.header.hash()), Some(&block.header));
}

#[test]
fn valid_block_after_its_header_is_duplicate_and_never_rewrites() {
    // The valid-but-different choice, pinned: a different submission
    // sharing the stored hash that validates on its own merits is a
    // `Duplicate` — the stored entry (which descendants may already
    // have been validated against) wins and is never rewritten — while
    // one that does not validate keeps its own error, even when the
    // store only ever saw the header.
    let (genesis, block, alias) = body_fixture();
    let mut store = ChainStore::new(genesis, 10);
    assert_eq!(
        store.add(&block.header),
        Ok(Added::NewTip { rolled_back: 0 })
    );
    assert_eq!(store.add_block(&alias), Err(Error::BadOpCert));
    assert_eq!(store.add_block(&block), Ok(Added::Duplicate));
    assert_eq!(store.block_count(), 1);
    assert_eq!(store.tip_hash(), block.header.hash());
    assert_eq!(store.header(&block.header.hash()), Some(&block.header));
}

#[test]
fn pruned_parent_exact_duplicate_stays_duplicate_alias_is_pruned() {
    // The pruned-parent choice, pinned: exact identity needs no parent
    // state, so an exact resubmission stays `Duplicate` after pruning;
    // a different submission can no longer be validated and gets
    // `PrunedParent`, never a free `Duplicate`.
    let (genesis, mut pools) = setup(Params::small(), 2);
    let mut store = ChainStore::new(genesis.clone(), 2);
    let mut state = genesis;
    let mut from = 0;
    let mut hs = Vec::new();
    for _ in 0..5 {
        let h = forge_on(&state, &mut pools, 0, from);
        from = h.body.slot + 1;
        state.apply(&h).unwrap();
        hs.push(h);
    }
    for h in &hs {
        store.add(h).unwrap();
    }
    assert_eq!(store.prune_settled(), 2);
    assert!(store.state_at(&hs[0].hash()).is_none());

    assert_eq!(store.add(&hs[1]), Ok(Added::Duplicate), "exact control");
    assert_eq!(store.add(&offset_alias(&hs[1])), Err(Error::PrunedParent));
    assert_eq!(store.block_count(), 5);
    assert_eq!(store.tip_hash(), hs[4].hash());
    assert_eq!(store.header(&hs[1].hash()), Some(&hs[1]));
}
