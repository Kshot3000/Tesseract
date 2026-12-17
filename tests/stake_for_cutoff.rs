//! Issue #463: a stake snapshot cutoff past the last representable slot must
//! include an entry dated at that slot. Saturating the cutoff to
//! `u64::MAX` collapsed "past the end" into "exactly at the end",
//! so the strict `< cutoff` comparison dropped that entry forever.

use tesseract::block::COLD_VK_LEN;
use tesseract::ledger::Ledger;
use tesseract::params::Params;

#[test]
fn cutoff_past_u64_max_includes_last_slot_entry() {
    let mut l = Ledger::new(Params::small(), [7; 32]);
    let a = l.register_pool(vec![1; COLD_VK_LEN], 100, None).unwrap();
    l.set_stake(&a, 40, u64::MAX).unwrap();
    // Epoch u64::MAX at 2,400 slots an epoch: the true cutoff is far
    // past u64::MAX, so every logged entry is in the snapshot.
    assert_eq!(l.stake_for(&a, u64::MAX), (40, 40));
}

#[test]
fn exact_cutoff_still_excludes_entry_at_the_boundary() {
    // Normal boundary: an entry at the first slot of epoch 1 is not
    // in epoch 2's snapshot (taken at that slot), and is in epoch 3's.
    let p = Params::small();
    let spe = p.slots_per_epoch;
    let mut l = Ledger::new(p, [7; 32]);
    let a = l.register_pool(vec![1; COLD_VK_LEN], 100, None).unwrap();
    l.set_stake(&a, 40, spe).unwrap();
    assert_eq!(l.stake_for(&a, 2), (100, 100));
    assert_eq!(l.stake_for(&a, 3), (40, 40));

    // Exact u64::MAX cutoff is not "past the end": with one epoch of
    // u64::MAX slots, epoch 2's cutoff is exactly u64::MAX, so an
    // entry dated there is excluded; epoch 3's cutoff is past it.
    let mut p = Params::small();
    p.slots_per_epoch = u64::MAX;
    let mut l = Ledger::new(p, [7; 32]);
    let a = l.register_pool(vec![1; COLD_VK_LEN], 100, None).unwrap();
    l.set_stake(&a, 40, u64::MAX).unwrap();
    assert_eq!(l.stake_for(&a, 2), (100, 100));
    assert_eq!(l.stake_for(&a, 3), (40, 40));
}
