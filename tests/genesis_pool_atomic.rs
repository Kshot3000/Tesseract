//! Issue #333: `GenesisPool::apply` must be atomic, like the ledger apply
//! paths of issue #279. It registered the pool first and its registrations
//! after, so a refused later registration left the pool, its stake, and
//! any earlier registrations in the caller's ledger — and a corrected
//! retry for the same pool then met `DuplicatePool`.

use tesseract::block::Registration;
use tesseract::genesis::GenesisPool;
use tesseract::ledger::{Error, Ledger};
use tesseract::params::Params;

fn pool(b: u8, stake: u64, registrations: Vec<Registration>) -> GenesisPool {
    GenesisPool {
        cold_vk: vec![b; 32],
        stake,
        registrations,
    }
}

fn commitment(p: &GenesisPool, epoch: u64, c: u8) -> Registration {
    Registration::Commitment {
        pool: p.pool_id(),
        epoch,
        commitment: [c; 32],
    }
}

/// A ledger already holding one honest pool, so "unchanged" is observable
/// in the stake snapshots and the live total, not just in an empty state.
fn ledger_with_one_pool() -> (Ledger, [u8; 32]) {
    let mut l = Ledger::new(Params::small(), [7; 32]);
    let honest = pool(1, 100, vec![]);
    let id = honest.apply(&mut l).unwrap();
    (l, id)
}

fn observable(l: &Ledger, a: &[u8; 32], b: &[u8; 32]) -> Vec<((u64, u64), (u64, u64))> {
    [0, 1, 2, 3, 10]
        .iter()
        .map(|&e| (l.stake_for(a, e), l.stake_for(b, e)))
        .collect()
}

#[test]
fn wrong_pool_registration_leaves_no_trace_and_retry_works() {
    let (mut l, honest) = ledger_with_one_pool();
    let mut entry = pool(2, 50, vec![]);
    entry.registrations = vec![
        commitment(&entry, 0, 9),
        Registration::Commitment {
            pool: [99; 32],
            epoch: 0,
            commitment: [8; 32],
        },
    ];
    let id = entry.pool_id();
    let before = observable(&l, &honest, &id);
    assert_eq!(entry.apply(&mut l), Err(Error::UnknownPool));
    assert_eq!(
        observable(&l, &honest, &id),
        before,
        "refused apply mutated"
    );
    assert_eq!(l.relative_stake(&honest), 1.0);

    // The corrected entry — same pool, only its own registration — lands.
    entry.registrations.truncate(1);
    assert_eq!(entry.apply(&mut l), Ok(id));
    assert_eq!(l.stake_for(&id, 1), (50, 150));
}

#[test]
fn late_genesis_commitment_leaves_no_trace_and_retry_works() {
    let (mut l, honest) = ledger_with_one_pool();
    let mut entry = pool(3, 25, vec![]);
    // Epoch 0 is fine at genesis; epoch 2 is not (rule 7.1, `None` timing).
    entry.registrations = vec![commitment(&entry, 0, 9), commitment(&entry, 2, 8)];
    let id = entry.pool_id();
    let before = observable(&l, &honest, &id);
    assert_eq!(
        entry.apply(&mut l),
        Err(Error::LateCommitment {
            target: 2,
            slot: None
        })
    );
    assert_eq!(
        observable(&l, &honest, &id),
        before,
        "refused apply mutated"
    );

    entry.registrations.truncate(1);
    assert_eq!(entry.apply(&mut l), Ok(id));
    assert_eq!(l.stake_for(&id, 1), (25, 125));
}

#[test]
fn valid_entry_applies_and_a_duplicate_is_refused_unchanged() {
    let (mut l, honest) = ledger_with_one_pool();
    let mut entry = pool(4, 40, vec![]);
    entry.registrations = vec![commitment(&entry, 0, 9), commitment(&entry, 1, 8)];
    let id = entry.pool_id();
    assert_eq!(entry.apply(&mut l), Ok(id));
    assert_eq!(l.stake_for(&id, 1), (40, 140));
    let before = observable(&l, &honest, &id);
    assert_eq!(entry.apply(&mut l), Err(Error::DuplicatePool));
    assert_eq!(observable(&l, &honest, &id), before);
}
