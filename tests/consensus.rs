use tesseract::block::Header;
use tesseract::forge::Forger;
use tesseract::ledger::{Error, Ledger};
use tesseract::params::Params;

fn setup(n: usize) -> (Ledger, Vec<Forger>) {
    let params = Params::small();
    let mut ledger = Ledger::new(params.clone(), [42; 32]);
    let mut pools: Vec<Forger> = (0..n)
        .map(|i| Forger::new(&[i as u8 + 1; 32], params.max_kes_periods))
        .collect();
    for p in pools.iter_mut() {
        p.register(&mut ledger, 100).unwrap();
        p.commit(&mut ledger, 0, None).unwrap();
        p.commit(&mut ledger, 1, None).unwrap();
    }
    (ledger, pools)
}

/// First slot >= `from` where pool `i` leads.
fn next_lead(ledger: &mut Ledger, pools: &[Forger], i: usize, from: u64) -> u64 {
    (from..)
        .find(|&s| pools[i].check_leader(ledger, s).is_some())
        .unwrap()
}

fn forge_at(ledger: &mut Ledger, pools: &mut [Forger], i: usize, from: u64) -> Header {
    let s = next_lead(ledger, pools, i, from);
    pools[i].forge(ledger, s, b"txs").unwrap()
}

#[test]
fn honest_block_is_accepted() {
    let (mut ledger, mut pools) = setup(3);
    let hd = forge_at(&mut ledger, &mut pools, 0, 0);
    ledger.apply(&hd).unwrap();
    assert_eq!(ledger.tip().unwrap().1, 0);
}

#[test]
fn non_leader_slot_is_rejected() {
    let (mut ledger, mut pools) = setup(3);
    let s = (0..)
        .find(|&s| pools[0].check_leader(&mut ledger, s).is_none())
        .unwrap();
    // Forge anyway, skipping the leader check.
    let hd = pools[0].forge(&mut ledger, s, b"txs").unwrap();
    assert_eq!(ledger.apply(&hd), Err(Error::NotLeader));
}

#[test]
fn stolen_slot_proof_is_rejected() {
    let (mut ledger, mut pools) = setup(3);
    let mut hd = forge_at(&mut ledger, &mut pools, 0, 0);
    // Another pool tries to claim the win as its own.
    hd.body.pool_id = pools[1].pool_id();
    assert_eq!(ledger.apply(&hd), Err(Error::BadLeaderProof));
}

#[test]
fn tampered_header_is_rejected() {
    let (mut ledger, mut pools) = setup(3);
    let mut hd = forge_at(&mut ledger, &mut pools, 0, 0);
    hd.body.body_hash[0] ^= 1;
    assert_eq!(ledger.apply(&hd), Err(Error::BadKesSignature));
}

#[test]
fn late_commitment_is_rejected() {
    let (mut ledger, mut pools) = setup(1);
    let slots = ledger.params.slots_per_epoch;
    // During epoch 1, committing for epoch 2 is too late (its nonce is being formed now).
    assert!(matches!(
        pools[0].commit(&mut ledger, 2, Some(slots + 5)),
        Err(Error::LateCommitment { .. })
    ));
    // Committing for epoch 3 is on time.
    pools[0].commit(&mut ledger, 3, Some(slots + 5)).unwrap();
}

#[test]
fn missing_commitment_means_no_block() {
    let (mut ledger, mut pools) = setup(1);
    let slot = ledger.params.slots_per_epoch * 2; // epoch 2, never committed
    assert!(pools[0].check_leader(&mut ledger, slot).is_none());
    assert!(pools[0].forge(&mut ledger, slot, b"").is_none());
}

#[test]
fn replayed_header_is_rejected() {
    let (mut ledger, mut pools) = setup(2);
    let hd = forge_at(&mut ledger, &mut pools, 0, 0);
    ledger.apply(&hd).unwrap();
    assert_eq!(ledger.apply(&hd), Err(Error::NotAfterTip));
}

#[test]
fn rotating_kes_key_revokes_the_old_one() {
    let (mut ledger, mut pools) = setup(2);
    let old = forge_at(&mut ledger, &mut pools, 0, 0);
    // The pool rotates its hot key before publishing; the old header is now stale.
    pools[0].rotate_kes(&mut ledger, &[99; 32], 0).unwrap();
    assert_eq!(ledger.apply(&old), Err(Error::StaleOpCert));
    let new = pools[0].forge(&mut ledger, old.body.slot, b"txs").unwrap();
    ledger.apply(&new).unwrap();
}

#[test]
fn opcert_must_be_signed_by_pool_and_counter_must_increase() {
    let (mut ledger, pools) = setup(2);
    let other = Forger::new(&[200; 32], 64);
    // Signed by the wrong cold key.
    let forged = other.cold.issue_opcert([1; 32], 5, 0);
    assert_eq!(
        ledger.register_opcert(&pools[0].pool_id(), forged),
        Err(Error::BadOpCert)
    );
    // Replaying counter 0 is not an upgrade.
    let replay = pools[0].cold.issue_opcert([1; 32], 0, 0);
    assert_eq!(
        ledger.register_opcert(&pools[0].pool_id(), replay),
        Err(Error::OpCertCounterNotIncreased)
    );
}

#[test]
fn header_fits_cardano_cap() {
    let (mut ledger, mut pools) = setup(3);
    let hd = forge_at(&mut ledger, &mut pools, 0, 0);
    assert!(hd.size() < 5_000, "header is {} bytes", hd.size());
}

#[test]
fn cold_key_is_hash_based_and_small() {
    let (_, pools) = setup(1);
    // SLH-DSA-SHA2-128s public key: 32 bytes, the same size as Ed25519's today.
    assert_eq!(pools[0].cold.vk.len(), 32);
}
