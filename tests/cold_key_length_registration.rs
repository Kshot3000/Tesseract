//! Issue #457: a pool cold key is an SLH-DSA-SHA2-128s verification key, exactly
//! `COLD_VK_LEN` bytes: `OpCert::verify` can never accept any other
//! length, the genesis wire form carries no length for it, and the
//! genesis encoder already refuses it. The ledger is the remaining
//! boundary -- registering one used to land a pool that can never
//! certify a KES key, while its nonzero stake still counted in
//! later snapshots' denominators.

use tesseract::block::{pool_id, COLD_VK_LEN};
use tesseract::genesis::GenesisPool;
use tesseract::ledger::{Error, Ledger};
use tesseract::params::Params;

#[test]
fn wrong_length_cold_keys_are_refused_untouched() {
    let mut l = Ledger::new(Params::small(), [7; 32]);
    let good = l.register_pool(vec![1; COLD_VK_LEN], 100, None).unwrap();
    assert_eq!(good, pool_id(&[1; COLD_VK_LEN]));
    assert_eq!(l.stake_for(&good, 1), (100, 100));

    for len in [0, COLD_VK_LEN - 1, COLD_VK_LEN + 1] {
        assert_eq!(
            l.register_pool(vec![2; len], 900, None),
            Err(Error::BadColdKeyLength),
            "{len}-byte cold key"
        );
        assert_eq!(l.stake_for(&good, 1), (100, 100), "{len} bytes mutated");
        assert_eq!(l.stake_for(&pool_id(&vec![2; len]), 1), (0, 100));
        // `stake_for` reads only the stake log; `relative_stake`
        // reads the pools map and the live total, so these pin that
        // neither landed either.
        assert_eq!(l.relative_stake(&good), 1.0, "{len} bytes");
        assert_eq!(l.relative_stake(&pool_id(&vec![2; len])), 0.0);
    }

    // A refused slotted registration must not append to the stake log
    // either: a corrected pool dated earlier still lands, and counts
    // only from the snapshot after its slot.
    assert_eq!(
        l.register_pool(vec![3; COLD_VK_LEN - 1], 900, Some(5_000)),
        Err(Error::BadColdKeyLength)
    );
    let late = l.register_pool(vec![3; COLD_VK_LEN], 50, Some(10)).unwrap();
    assert_eq!(l.stake_for(&good, 1), (100, 100));
    assert_eq!(l.stake_for(&late, 10), (50, 150));
    assert_eq!(l.relative_stake(&pool_id(&[3; COLD_VK_LEN - 1])), 0.0);
    assert_eq!(l.relative_stake(&late), 50.0 / 150.0);

    // Shape is checked first: a wrong-length key that is also
    // out of order and would overflow the total is still the
    // length refusal, and still mutates nothing.
    assert_eq!(
        l.register_pool(vec![4; COLD_VK_LEN + 1], u64::MAX, None),
        Err(Error::BadColdKeyLength)
    );
    assert_eq!(l.stake_for(&late, 10), (50, 150));
    assert_eq!(l.relative_stake(&late), 50.0 / 150.0);
    assert_eq!(l.relative_stake(&pool_id(&[4; COLD_VK_LEN + 1])), 0.0);
}

#[test]
fn genesis_pool_with_wrong_length_cold_key_is_refused_untouched() {
    let mut l = Ledger::new(Params::small(), [7; 32]);
    let good = l.register_pool(vec![1; COLD_VK_LEN], 100, None).unwrap();
    let bad = GenesisPool {
        cold_vk: vec![2; COLD_VK_LEN + 1],
        stake: 900,
        registrations: vec![],
    };
    assert_eq!(bad.apply(&mut l), Err(Error::BadColdKeyLength));
    assert_eq!(l.stake_for(&good, 1), (100, 100));
    assert_eq!(l.relative_stake(&good), 1.0);
    assert_eq!(l.relative_stake(&bad.pool_id()), 0.0);
    // The corrected entry is not poisoned by the refusal.
    let fixed = GenesisPool {
        cold_vk: vec![2; COLD_VK_LEN],
        stake: 900,
        registrations: vec![],
    };
    let id = fixed.apply(&mut l).unwrap();
    assert_eq!(l.stake_for(&id, 1), (900, 1_000));
}
