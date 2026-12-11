//! Anchored hash KES (SPEC §7b, issue #33): headers carry only the per-slot
//! half of the KES signature; the per-period half is a registered anchor.

use tesseract::block::{Block, Header, Registration};
use tesseract::chain::{Added, ChainStore};
use tesseract::forge::Forger;
use tesseract::kes::{KesScheme, KesSig};
use tesseract::ledger::{Error, Ledger};
use tesseract::params::{Era, EraSchedule, Params};

const P: u64 = 300; // slots per KES period in Params::small()

fn params(kes: KesScheme) -> Params {
    Params::small().with_kes(kes)
}

fn setup_with(params: Params, n: usize) -> (Ledger, Vec<Forger>) {
    let mut ledger = Ledger::new(params.clone(), [42; 32]);
    let mut pools: Vec<Forger> = (0..n)
        .map(|i| Forger::new(&[i as u8 + 60; 32], &params))
        .collect();
    for p in pools.iter_mut() {
        p.register(&mut ledger, 100).unwrap();
        p.commit(&mut ledger, 0, None).unwrap();
        p.commit(&mut ledger, 1, None).unwrap();
    }
    (ledger, pools)
}

fn setup(n: usize) -> (Ledger, Vec<Forger>) {
    setup_with(params(KesScheme::HashAnchored), n)
}

fn leader_slot(state: &Ledger, pool: &Forger, from: u64, to: u64) -> u64 {
    let mut view = state.clone();
    (from..to)
        .find(|&s| pool.check_leader(&mut view, s).is_some())
        .expect("pool leads a slot in range")
}

/// Pool `i` forges a header at its first leader slot in `[from, to)` on `state`.
fn forge_in(state: &Ledger, pools: &mut [Forger], i: usize, from: u64, to: u64) -> Header {
    let s = leader_slot(state, &pools[i], from, to);
    let mut view = state.clone();
    pools[i].forge(&mut view, s, b"txs").unwrap()
}

fn block_in(
    state: &Ledger,
    pools: &mut [Forger],
    i: usize,
    from: u64,
    to: u64,
    regs: Vec<Registration>,
) -> Block {
    let s = leader_slot(state, &pools[i], from, to);
    let mut view = state.clone();
    pools[i].forge_block(&mut view, s, regs).unwrap()
}

/// A second forger with pool 0's keys, for signing a slot pool 0 already
/// signed (the hash KES refuses to sign a slot twice).
fn twin(genesis: &Ledger) -> Forger {
    let mut t = Forger::new(&[60; 32], &genesis.params);
    t.commit(&mut genesis.clone(), 0, None).unwrap();
    t.commit(&mut genesis.clone(), 1, None).unwrap();
    t
}

fn after(state: &Ledger, h: &Header) -> Ledger {
    let mut s = state.clone();
    s.apply(h).unwrap();
    s
}

#[test]
fn anchored_header_validates_and_is_smaller() {
    let (ledger, mut pools) = setup(1);
    let h = forge_in(&ledger, &mut pools, 0, 0, P);
    assert_eq!(h.body.scheme_id, 0x07);
    assert!(matches!(h.kes_sig, Some(KesSig::Slot(_))));
    ledger.clone().apply(&h).unwrap();

    let (plain, mut plain_pools) = setup_with(params(KesScheme::HashWots), 1);
    let full = forge_in(&plain, &mut plain_pools, 0, 0, P);
    plain.clone().apply(&full).unwrap();
    // The anchor's top WOTS+ signature and top path (and their counts),
    // the period, offset and public seed are no longer in the header.
    assert!(
        h.size() + 600 < full.size(),
        "{} vs {}",
        h.size(),
        full.size()
    );
}

#[test]
fn short_header_without_a_registered_anchor_is_rejected() {
    let (ledger, mut pools) = setup(1);
    // Genesis registered period 0's anchor only. Forged where period 1's
    // anchor is registered, the header is short, and it needs that anchor.
    let mut with = ledger.clone();
    pools[0].register_anchor(&mut with, 1).unwrap();
    let h = forge_in(&with, &mut pools, 0, P, 2 * P);
    assert!(matches!(h.kes_sig, Some(KesSig::Slot(_))));
    assert_eq!(ledger.clone().apply(&h), Err(Error::NoAnchor { period: 1 }));
    with.apply(&h).unwrap();
}

#[test]
fn header_without_a_registered_anchor_carries_its_own() {
    // The anchor-eclipse fix (issue #87): a pool whose period anchor never
    // reached the chain signs its header in full. The full signature proves
    // the anchor, the header registers it, and the pool's later headers in
    // the period are short again, with no anchor gossip at all.
    let (ledger, mut pools) = setup(1);
    let h = forge_in(&ledger, &mut pools, 0, P, 2 * P);
    assert!(matches!(h.kes_sig, Some(KesSig::Hash(_))));
    let state = after(&ledger, &h);
    let Some(Registration::Anchor { anchor, .. }) = pools[0].anchor(1) else {
        panic!("anchored scheme has anchors")
    };
    assert!(state.has_anchor(&pools[0].pool_id(), &anchor));
    let next = forge_in(&state, &mut pools, 0, h.body.slot + 1, 2 * P);
    assert!(matches!(next.kes_sig, Some(KesSig::Slot(_))));
    assert!(
        next.size() + 600 < h.size(),
        "{} vs {}",
        next.size(),
        h.size()
    );
    after(&state, &next);

    // A tampered full signature proves nothing and registers nothing.
    let mut bad = forge_in(&ledger, &mut [twin(&ledger)], 0, P, 2 * P);
    if let Some(KesSig::Hash(sig)) = bad.kes_sig.as_mut() {
        sig.top_wots[0][0] ^= 1;
    }
    assert_eq!(ledger.clone().apply(&bad), Err(Error::BadKesSignature));
}

#[test]
fn anchor_registration_is_branch_local() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 10);
    let anchor = pools[0].anchor(1).unwrap();

    // Branch A: pool 1 carries pool 0's period-1 anchor in a period-0 block.
    let a1 = block_in(&genesis, &mut pools, 1, 0, P, vec![anchor.clone()]);
    assert_eq!(store.add_block(&a1), Ok(Added::NewTip { rolled_back: 0 }));
    let a_state = store.tip_state().clone();

    // Branch B from genesis: never carries it.
    let b1 = forge_in(&genesis, &mut pools, 1, a1.header.body.slot + 1, P + 1);
    let b_state = after(&genesis, &b1);

    // Pool 0's first period-1 header is short on A, where the anchor is.
    let s = leader_slot(&a_state, &pools[0], P.max(b1.body.slot + 1), 2 * P);
    let on_a = {
        let mut v = a_state.clone();
        pools[0].forge(&mut v, s, b"txs").unwrap()
    };
    assert!(matches!(on_a.kes_sig, Some(KesSig::Slot(_))));
    a_state.clone().apply(&on_a).unwrap();

    // On B, which never carried it, the same slot's header brings its own
    // anchor and validates.
    let mut t1 = twin(&genesis);
    let on_b = t1.forge(&mut b_state.clone(), s, b"txs").unwrap();
    assert!(matches!(on_b.kes_sig, Some(KesSig::Hash(_))));
    b_state.clone().apply(&on_b).unwrap();

    // Where B has the anchor registered, only the short form is valid, so a
    // header has one valid encoding on a given parent.
    let mut b_with = b_state.clone();
    t1.register_anchor(&mut b_with, 1).unwrap();
    assert_eq!(
        b_with.clone().apply(&on_b),
        Err(Error::AnchorAlreadyOnChain { period: 1 })
    );
    let short = twin(&genesis)
        .forge(&mut b_with.clone(), s, b"txs")
        .unwrap();
    assert!(matches!(short.kes_sig, Some(KesSig::Slot(_))));
    assert_eq!(
        b_state.clone().apply(&short),
        Err(Error::NoAnchor { period: 1 })
    );
    b_with.apply(&short).unwrap();
}

#[test]
fn rollback_abandons_a_carried_anchor() {
    let (genesis, mut pools) = setup(2);
    let mut store = ChainStore::new(genesis.clone(), 10);
    let anchor = pools[0].anchor(1).unwrap();
    // A short branch carrying the anchor, then a longer one without it.
    let a1 = block_in(&genesis, &mut pools, 1, 0, P, vec![anchor]);
    assert_eq!(store.add_block(&a1), Ok(Added::NewTip { rolled_back: 0 }));
    let Registration::Anchor { anchor, .. } = pools[0].anchor(1).unwrap() else {
        unreachable!()
    };
    assert!(store.tip_state().has_anchor(&pools[0].pool_id(), &anchor));

    // Branch B: two period-0 blocks by pool 0, so it outgrows A.
    let b1 = forge_in(&genesis, &mut pools, 0, 0, P);
    let b1_state = after(&genesis, &b1);
    let b2 = forge_in(&b1_state, &mut pools, 0, b1.body.slot + 1, P);
    store.add(&b1).unwrap();
    assert_eq!(store.add(&b2), Ok(Added::NewTip { rolled_back: 1 }));
    assert!(!store.tip_state().has_anchor(&pools[0].pool_id(), &anchor));
}

#[test]
fn anchors_must_verify_under_the_pools_own_key() {
    let (mut ledger, mut pools) = setup(2);
    let Some(Registration::Anchor { anchor, .. }) = pools[0].anchor(1) else {
        panic!("anchored scheme has anchors")
    };
    // Pool 1 cannot register pool 0's anchor as its own.
    assert_eq!(
        ledger.register_anchor(&pools[1].pool_id(), anchor.clone()),
        Err(Error::BadAnchor)
    );
    // A tampered anchor is refused, and so invalidates a block carrying it.
    let mut bad = anchor.clone();
    bad.bottom_root[0] ^= 1;
    assert_eq!(
        ledger.register_anchor(&pools[0].pool_id(), bad.clone()),
        Err(Error::BadAnchor)
    );
    let reg = Registration::Anchor {
        pool: pools[0].pool_id(),
        anchor: bad,
    };
    let blk = block_in(&ledger, &mut pools, 1, 0, P, vec![reg]);
    assert_eq!(ledger.clone().apply_block(&blk), Err(Error::BadAnchor));
    // The genuine one registers, and registering it again is a no-op.
    ledger
        .register_anchor(&pools[0].pool_id(), anchor.clone())
        .unwrap();
    ledger.register_anchor(&pools[0].pool_id(), anchor).unwrap();
}

#[test]
fn signature_form_must_match_the_scheme() {
    // An anchored header's slot signature under the plain hash scheme is
    // refused before any cryptography. A full signature under the anchored
    // scheme is the self-anchoring form, refused here because period 0's
    // anchor is already on chain (one valid encoding per parent).
    let (anch, mut ap) = setup(1);
    let (plain, mut pp) = setup_with(params(KesScheme::HashWots), 1);
    let ha = forge_in(&anch, &mut ap, 0, 0, P);
    let hp = forge_in(&plain, &mut pp, 0, 0, P);
    let mut x = ha.clone();
    x.kes_sig = hp.kes_sig.clone();
    assert_eq!(
        anch.clone().apply(&x),
        Err(Error::AnchorAlreadyOnChain { period: 0 })
    );
    let mut y = hp.clone();
    y.kes_sig = ha.kes_sig.clone();
    assert_eq!(plain.clone().apply(&y), Err(Error::CredentialMismatch));
}

#[test]
fn a_rotated_key_needs_anchors_of_its_own() {
    let (mut ledger, mut pools) = setup(1);
    // Rotate at genesis: the new certificate is current at once.
    let mut pool = pools.remove(0);
    pool.rotate_kes(&mut ledger, &[9; 32], 0, None).unwrap();
    // The old key's period-0 anchor does not cover the new key: a short
    // header (forged where the new key's anchor is registered) fails
    // without it.
    let mut with = ledger.clone();
    pool.register_anchor(&mut with, 0).unwrap();
    let s = leader_slot(&ledger, &pool, 0, P);
    let short = pool.forge(&mut with.clone(), s, b"txs").unwrap();
    assert!(matches!(short.kes_sig, Some(KesSig::Slot(_))));
    assert_eq!(
        ledger.clone().apply(&short),
        Err(Error::NoAnchor { period: 0 })
    );
    with.apply(&short).unwrap();
    // Forged where it is missing, the next header carries the new key's
    // anchor itself.
    let s2 = leader_slot(&ledger, &pool, s + 1, P);
    let full = pool.forge(&mut ledger.clone(), s2, b"txs").unwrap();
    assert!(matches!(full.kes_sig, Some(KesSig::Hash(_))));
    ledger.apply(&full).unwrap();
}

#[test]
fn anchors_can_be_made_ahead_but_not_for_past_periods() {
    let (ledger, mut pools) = setup(1);
    let mut state = ledger.clone();
    // Forge in period 2 after registering only that period's anchor, made
    // while the key is still in period 0.
    pools[0].register_anchor(&mut state, 2).unwrap();
    let h = forge_in(&state, &mut pools, 0, 2 * P, 3 * P);
    state.apply(&h).unwrap();
    // The key is now in period 2: earlier periods' anchors are gone with
    // their secrets.
    assert!(pools[0].anchor(1).is_none());
    assert!(pools[0].anchor(2).is_some());
}

#[test]
fn anchored_eras_migrate() {
    const S: u64 = 2_400;
    let schedule = EraSchedule::from_eras(
        &[(0, Era::Classical), (S, Era::Hybrid), (2 * S, Era::PqOnly)],
        KesScheme::HashAnchored,
    )
    .unwrap();
    let params = Params::small().with_eras(schedule);
    let mut ledger = Ledger::new(params.clone(), [3; 32]);
    let mut pool = Forger::new(&[77; 32], &params);
    pool.register(&mut ledger, 100).unwrap();
    for e in 0..4 {
        pool.commit(&mut ledger, e, if e < 2 { None } else { Some(0) })
            .unwrap();
    }
    for (era, id) in [(0u64, 0x01u8), (1, 0x06), (2, 0x07)] {
        let s = leader_slot(&ledger, &pool, era * S, (era + 1) * S);
        let period = params.kes_period_of(s).unwrap();
        if id != 0x01 {
            pool.register_anchor(&mut ledger, period).unwrap();
        }
        let mut view = ledger.clone();
        let h = pool.forge(&mut view, s, b"txs").unwrap();
        assert_eq!(h.body.scheme_id, id);
        assert_eq!(h.classical_sig.is_some(), id != 0x07);
        assert_eq!(matches!(h.kes_sig, Some(KesSig::Slot(_))), id != 0x01);
        ledger.apply(&h).unwrap();
    }
}

#[test]
fn anchors_are_refused_where_no_scheme_uses_them() {
    // Same seed, so the same KES key, but certified for plain hash KES:
    // an anchor would only take up block space, so it is refused.
    let (mut plain, pools) = setup_with(params(KesScheme::HashWots), 1);
    let (_, mut anchored) = setup(1);
    let Some(Registration::Anchor { anchor, .. }) = anchored[0].anchor(1) else {
        panic!("anchored scheme has anchors")
    };
    assert_eq!(
        plain.register_anchor(&pools[0].pool_id(), anchor),
        Err(Error::BadAnchor)
    );
}
