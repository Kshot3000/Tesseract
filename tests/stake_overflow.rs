//! Issue #292: malformed stake distributions must be refused, not panic
//! (debug) or wrap the total and invert the leader check (release).

use tesseract::genesis::{Genesis, GenesisPool};
use tesseract::leader::{is_leader_exact, neg_ln_one_minus};
use tesseract::ledger::Ledger;
use tesseract::params::Params;

fn genesis(stakes: &[(u8, u64)]) -> Genesis {
    Genesis {
        params: Params::small(),
        nonce: [7; 32],
        pools: stakes
            .iter()
            .map(|&(b, stake)| GenesisPool {
                cold_vk: vec![b; 32],
                stake,
                registrations: vec![],
            })
            .collect(),
    }
}

/// Observable stake state: snapshots for both pools across epochs plus
/// the live relative stakes (which read `total_stake` directly).
fn observable(l: &Ledger, a: &[u8; 32], b: &[u8; 32]) -> Vec<(u64, u64, u64, u64)> {
    [0, 1, 2, 3, 10, u64::MAX]
        .iter()
        .map(|&e| {
            let (sa, ta) = l.stake_for(a, e);
            let (sb, tb) = l.stake_for(b, e);
            assert_eq!(ta, tb);
            (
                sa,
                sb,
                ta,
                l.relative_stake(a).to_bits() ^ l.relative_stake(b).to_bits(),
            )
        })
        .collect()
}

#[test]
fn overflowing_genesis_is_refused() {
    assert!(genesis(&[(1, u64::MAX), (2, 2)]).ledger().is_err());
    assert!(genesis(&[(1, u64::MAX - 100), (2, 101)]).ledger().is_err());
}

#[test]
fn set_stake_overflow_is_refused() {
    let g = genesis(&[(1, u64::MAX - 1), (2, 1)]);
    let id = g.pools[1].pool_id();
    let mut l = g.ledger().unwrap();
    assert!(l.set_stake(&id, 2, 10).is_err());
}

#[test]
fn boundary_total_is_accepted() {
    let g = genesis(&[(1, u64::MAX - 1), (2, 1)]);
    let id = g.pools[0].pool_id();
    let l = g.ledger().unwrap();
    assert_eq!(l.stake_for(&id, 1), (u64::MAX - 1, u64::MAX));
}

#[test]
fn refusals_leave_state_unchanged_and_order_is_enforced() {
    use tesseract::ledger::Error;
    let g = genesis(&[(1, u64::MAX - 1), (2, 1)]);
    let (a, b) = (g.pools[0].pool_id(), g.pools[1].pool_id());
    let mut l = g.ledger().unwrap();
    let before = observable(&l, &a, &b);
    assert_eq!(l.set_stake(&b, 2, 10), Err(Error::StakeOverflow));
    assert_eq!(observable(&l, &a, &b), before, "overflow set_stake mutated");
    assert_eq!(l.stake_for(&b, 3), (1, u64::MAX));
    // Duplicate id, and a new pool that would overflow.
    assert_eq!(
        l.register_pool(vec![1; 32], 0, Some(10)),
        Err(Error::DuplicatePool)
    );
    assert_eq!(
        l.register_pool(vec![3; 32], 1, Some(10)),
        Err(Error::StakeOverflow)
    );
    assert_eq!(
        observable(&l, &a, &b),
        before,
        "duplicate/overflow register mutated"
    );
    // A clone taken now is a rollback/branch state: the log is per-ledger,
    // so a later change on `l` must not poison the clone's order check.
    let mut branch = l.clone();
    // In-order change lands; backdated and genesis-after-slotted do not.
    // (Without the order check, a backdated entry could make a snapshot
    // overflow even though every current total fit.)
    l.set_stake(&a, 0, 5_000).unwrap();
    let after_change = observable(&l, &a, &b);
    assert_eq!(
        l.register_pool(vec![3; 32], u64::MAX - 1, Some(10)),
        Err(Error::StakeChangeOutOfOrder)
    );
    assert_eq!(l.set_stake(&b, 1, 4_999), Err(Error::StakeChangeOutOfOrder));
    assert_eq!(
        l.register_pool(vec![3; 32], 1, None),
        Err(Error::StakeChangeOutOfOrder)
    );
    assert_eq!(
        observable(&l, &a, &b),
        after_change,
        "out-of-order refusal mutated"
    );
    // The branch clone never saw the slot-5_000 change, so an entry dated
    // 10 is still in order there -- rollback to a parent state and a
    // competing branch are not refused by another branch's log. (In-repo
    // blocks never append stake entries at all: the only callers are
    // genesis, with `None`, and direct tests.)
    branch.set_stake(&a, 0, 10).unwrap();
    // Same slot is in order; snapshot sums stay exact.
    l.register_pool(vec![3; 32], u64::MAX - 1, Some(5_000))
        .unwrap();
    assert_eq!(l.stake_for(&a, 1), (u64::MAX - 1, u64::MAX));
    assert_eq!(l.stake_for(&a, 10).1, u64::MAX);
    // Direct huge epoch: the u128 cutoff is exact past u64::MAX (#463).
    assert_eq!(l.stake_for(&a, u64::MAX).1, u64::MAX);
}

#[test]
fn leader_check_refuses_stake_above_total() {
    // Direct-caller belt (issue #292): a checked ledger can no longer
    // produce stake > total, but `is_leader_exact` is public. Output zero
    // leads for any positive relative stake, so this pins the new guard:
    // before it, the 2-of-1 case returned true here.
    let c = neg_ln_one_minus(1, 20);
    assert!(is_leader_exact(&[0; 32], &c, 1, 1));
    assert!(!is_leader_exact(&[0; 32], &c, 2, 1));
    assert!(!is_leader_exact(&[0; 32], &c, u64::MAX, 1));
}
