//! Migration: classical era, then hybrid (both credentials), then a
//! checkpointed PQ-only cutover.

use tesseract::block::Header;
use tesseract::chain::{checkpoint_value, ChainStore};
use tesseract::forge::Forger;
use tesseract::ledger::{Error, Ledger};
use tesseract::params::{Era, EraSchedule, KesScheme, Params};

const S: u64 = 2_400; // slots per epoch in Params::small()

fn schedule() -> EraSchedule {
    EraSchedule::from_eras(
        &[(0, Era::Classical), (S, Era::Hybrid), (2 * S, Era::PqOnly)],
        KesScheme::HashWots,
    )
    .unwrap()
}

fn setup_with(params: Params) -> (Ledger, Forger) {
    let mut ledger = Ledger::new(params.clone(), [3; 32]);
    let mut pool = Forger::new(&[77; 32], &params);
    pool.register(&mut ledger, 100).unwrap();
    pool.commit(&mut ledger, 0, None).unwrap();
    pool.commit(&mut ledger, 1, None).unwrap();
    pool.commit(&mut ledger, 2, Some(0)).unwrap();
    pool.commit(&mut ledger, 3, Some(0)).unwrap();
    (ledger, pool)
}

fn setup() -> (Ledger, Forger) {
    setup_with(Params::small().with_eras(schedule()))
}

/// Forge at the pool's first leader slot in `[from, to)` on `ledger`'s tip.
fn forge_in(ledger: &mut Ledger, pool: &mut Forger, from: u64, to: u64) -> Header {
    let s = (from..to)
        .find(|&s| pool.check_leader(ledger, s).is_some())
        .expect("a single pool leads some slot in an epoch");
    pool.forge(ledger, s, b"txs").unwrap()
}

#[test]
fn each_era_carries_exactly_its_credentials() {
    let (mut ledger, mut pool) = setup();
    let c = forge_in(&mut ledger, &mut pool, 0, S);
    assert_eq!(c.body.scheme_id, 0x01);
    assert!(c.classical_sig.is_some() && c.kes_sig.is_none());
    ledger.apply(&c).unwrap();

    let hy = forge_in(&mut ledger, &mut pool, S, 2 * S);
    assert_eq!(hy.body.scheme_id, 0x02);
    assert!(hy.classical_sig.is_some() && hy.kes_sig.is_some());
    ledger.apply(&hy).unwrap();

    let pq = forge_in(&mut ledger, &mut pool, 2 * S, 3 * S);
    assert_eq!(pq.body.scheme_id, 0x03);
    assert!(pq.classical_sig.is_none() && pq.kes_sig.is_some());
    ledger.apply(&pq).unwrap();
}

#[test]
fn hybrid_header_needs_both_signatures_valid() {
    let (mut ledger, mut pool) = setup();
    let hy = forge_in(&mut ledger, &mut pool, S, 2 * S);

    let mut no_classical = hy.clone();
    no_classical.classical_sig = None;
    assert_eq!(ledger.apply(&no_classical), Err(Error::CredentialMismatch));

    let mut no_pq = hy.clone();
    no_pq.kes_sig = None;
    assert_eq!(ledger.apply(&no_pq), Err(Error::CredentialMismatch));

    // A quantum attacker can forge the Ed25519 signature, but the PQ one still
    // has to verify. Model the forgery as a corrupted classical signature on a
    // header whose PQ signature is fine, and the reverse.
    let mut bad_classical = hy.clone();
    bad_classical.classical_sig.as_mut().unwrap()[0] ^= 1;
    assert_eq!(
        ledger.apply(&bad_classical),
        Err(Error::BadClassicalSignature)
    );

    let mut bad_pq = hy.clone();
    if let Some(tesseract::kes::KesSig::Hash(s)) = bad_pq.kes_sig.as_mut() {
        s.wots[0][0] ^= 1;
    }
    assert_eq!(ledger.apply(&bad_pq), Err(Error::BadKesSignature));

    ledger.apply(&hy).unwrap();
}

#[test]
fn tag_comes_from_the_schedule_not_the_header() {
    let (mut ledger, mut pool) = setup();
    let hy = forge_in(&mut ledger, &mut pool, S, 2 * S);

    // Downgrade attempt: relabel a hybrid-era header as PQ-only and drop the
    // classical signature. The schedule says 0x02 for this slot.
    let mut relabelled = hy.clone();
    relabelled.body.scheme_id = 0x03;
    relabelled.classical_sig = None;
    assert_eq!(
        ledger.apply(&relabelled),
        Err(Error::WrongScheme {
            expected: 0x02,
            got: 0x03
        })
    );

    let mut unknown = hy.clone();
    unknown.body.scheme_id = 0x77;
    assert_eq!(
        ledger.apply(&unknown),
        Err(Error::WrongScheme {
            expected: 0x02,
            got: 0x77
        })
    );
}

#[test]
fn signatures_cover_the_tag() {
    // Two chains identical except for their schedules: the same slot is
    // hybrid on one, PQ-only on the other. A PQ-only header's KES signature
    // can't be reused under the hybrid tag, because the tag is in the signed bytes.
    let pq_params =
        Params::small().with_eras(EraSchedule::always(Era::PqOnly, KesScheme::HashWots));
    let (mut pq_ledger, mut pq_pool) = setup_with(pq_params);
    let (mut hy_ledger, mut hy_pool) = setup();
    let pq = forge_in(&mut pq_ledger, &mut pq_pool, S, 2 * S);
    let mut hy = forge_in(&mut hy_ledger, &mut hy_pool, pq.body.slot, pq.body.slot + 1);
    hy.kes_sig = pq.kes_sig.clone();
    assert_eq!(hy_ledger.apply(&hy), Err(Error::BadKesSignature));
}

#[test]
fn hybrid_era_certificate_is_useless_after_cutover() {
    // A pool that only ever registered hybrid-era certificates can't produce
    // PQ-only headers: the certificate is bound to scheme 0x02.
    let hybrid_only =
        Params::small().with_eras(EraSchedule::always(Era::Hybrid, KesScheme::HashWots));
    let mut pool = Forger::new(&[78; 32], &hybrid_only);
    let mut ledger = Ledger::new(Params::small().with_eras(schedule()), [3; 32]);
    pool.register(&mut ledger, 100).unwrap();
    for e in 0..2 {
        pool.commit(&mut ledger, e, None).unwrap();
    }
    pool.commit(&mut ledger, 2, Some(0)).unwrap();
    let pq = forge_in(&mut ledger, &mut pool, 2 * S, 3 * S);
    assert_eq!(ledger.apply(&pq), Err(Error::NoOpCert));
}

#[test]
fn unknown_scheme_certificate_is_rejected() {
    let (mut ledger, pool) = setup();
    let oc = pool.cold.issue_opcert(0x77, None, [1; 32], 9, 0);
    assert_eq!(
        ledger.register_opcert(&pool.pool_id(), oc, None),
        Err(Error::UnknownScheme(0x77))
    );
}

#[test]
fn cutover_checkpoint_pins_history() {
    let (ledger, mut pool) = setup();
    let mut view = ledger.clone();
    let first = forge_in(&mut view, &mut pool, 0, S);
    let good = checkpoint_value(&first.hash(), &schedule());

    let mut p = ledger.params.clone();
    p.checkpoint = Some((0, good));
    let mut l = ledger.clone();
    l.params = p.clone();
    let mut store = ChainStore::new(l.clone(), 10);
    assert!(store.add(&first).is_ok());

    // Same block, but the node's checkpoint names a different block 0.
    let mut wrong = p.clone();
    wrong.checkpoint = Some((0, [9; 32]));
    l.params = wrong;
    let mut store = ChainStore::new(l, 10);
    assert_eq!(store.add(&first), Err(Error::CheckpointMismatch));
}

#[test]
fn cutover_checkpoint_binds_every_apply_path_not_only_the_store() {
    // Rule 9 is a header-validity rule (SPEC §7), but only
    // ChainStore checked it: a ledger applied to directly — the sync
    // path and the WASM light client included, since the checkpoint
    // rides in the encoded genesis — accepted a chain through the
    // wrong block at the checkpoint height.
    let (ledger, mut pool) = setup();
    let mut view = ledger.clone();
    let s = (0..S)
        .find(|&s| pool.check_leader(&mut view, s).is_some())
        .unwrap();
    let block = pool.forge_block(&mut view, s, vec![]).unwrap();
    let first = block.header.clone();
    assert_eq!(first.body.block_no, 0);

    let with = |cp: Option<(u64, [u8; 32])>| {
        let mut l = ledger.clone();
        l.params.checkpoint = cp;
        l
    };
    let wrong = || with(Some((0, [9; 32])));

    // Every public apply path refuses it, and leaves the ledger unmoved.
    let mut l = wrong();
    assert_eq!(l.apply(&first), Err(Error::CheckpointMismatch));
    assert_eq!(l.tip(), None);
    let mut l = wrong();
    let cache = l.preverify(&[&first], 2);
    assert_eq!(l.apply_with(&first, &cache), Err(Error::CheckpointMismatch));
    assert_eq!(l.tip(), None);
    let mut l = wrong();
    assert_eq!(l.apply_block(&block), Err(Error::CheckpointMismatch));
    assert_eq!(l.tip(), None);
    let mut l = wrong();
    let cache = l.preverify_blocks(std::slice::from_ref(&block), 2);
    assert_eq!(
        l.apply_block_with(&block, &cache),
        Err(Error::CheckpointMismatch)
    );
    let mut l = wrong();
    assert_eq!(
        l.apply_blocks(std::slice::from_ref(&block), 2),
        Err((0, Error::CheckpointMismatch))
    );
    assert_eq!(l.tip(), None);
    // The store still refuses it too, header and block alike.
    let mut store = ChainStore::new(wrong(), 10);
    assert_eq!(store.add_block(&block), Err(Error::CheckpointMismatch));

    // The named block itself applies on the same paths, and a checkpoint
    // at a later height does not bind this one.
    let good = checkpoint_value(&first.hash(), &schedule());
    let mut l = with(Some((0, good)));
    l.apply(&first).unwrap();
    let mut l = with(Some((0, good)));
    l.apply_blocks(std::slice::from_ref(&block), 2).unwrap();
    let mut l = with(Some((1, [9; 32])));
    l.apply(&first).unwrap();
    // ...but the next block is the checkpoint height, and it is refused.
    let mut view = l.clone();
    let second = forge_in(&mut view, &mut pool, s + 1, S);
    assert_eq!(second.body.block_no, 1);
    assert_eq!(l.apply(&second), Err(Error::CheckpointMismatch));
    assert_eq!(l.tip().unwrap().1, 0);
}
