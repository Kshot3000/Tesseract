//! Issue #361: a sparse honest chain whose first leader arrives after rule 7.1's
//! commitment deadline: `genesis::simulate` queued epoch 2's iVRF
//! commitments before slot 1 and carried the whole pending set in
//! whatever block came first, so a late first leader made the ledger
//! refuse its own honest block (`LateCommitment`) and the simulator
//! panicked on the `expect`. The commitments that missed the window
//! are lost for that epoch — as in netsim, whose carrying filter
//! already drops them and whose invalid uncommitted blocks are never
//! published — not carried late, and not a crash.

use tesseract::block::Registration;
use tesseract::genesis::{params_sane, simulate, Simulation};
use tesseract::kes::KesScheme;
use tesseract::params::Params;

/// Sane but sparse: 20-slot epochs, a 10-slot stability window, so a
/// commitment two epochs ahead must land in the first half of the
/// epoch it is made in (epoch 2's by slot 10), and f = 1/20 with one
/// pool makes missing that window ordinary, not extreme.
fn sparse(kes: KesScheme) -> Params {
    let mut p = Params::small().with_kes(kes);
    p.slots_per_epoch = 20;
    p.slots_per_kes_period = 16;
    p.max_kes_periods = 16;
    p.nonce_cutoff = 10;
    p.security_param = 1;
    p.stability_window = 10;
    p.opcert_activation_delay = 10;
    assert!(params_sane(&p));
    p
}

/// `(slot, target epoch)` of every commitment the chain carries.
fn commitments(sim: &Simulation) -> Vec<(u64, u64)> {
    sim.blocks
        .iter()
        .flat_map(|b| {
            b.registrations.iter().filter_map(|r| match r {
                Registration::Commitment { epoch, .. } => Some((b.header.body.slot, *epoch)),
                _ => None,
            })
        })
        .collect()
}

fn replay(sim: &Simulation) {
    let mut l = sim.genesis.ledger().unwrap();
    for b in &sim.blocks {
        l.apply_block(b).unwrap();
    }
    assert_eq!(l.tip(), sim.state.tip());
}

#[test]
fn late_first_leader_loses_the_epoch_not_the_run() {
    // Seed 21, one pool: leaders at 14, 19, 21, ... — the first is
    // past epoch 2's slot-10 deadline, the epoch-1 block at 21 is
    // inside epoch 3's window (by slot 30).
    let p = sparse(KesScheme::HashWots);
    let sim = simulate(&p, 1, 4, 21);
    let slots: Vec<u64> = sim.blocks.iter().map(|b| b.header.body.slot).collect();
    assert_eq!(slots.first(), Some(&14), "{slots:?}");
    // Epoch 2's commitment never lands, so epoch 2 (slots 40..60)
    // produces nothing; epoch 3's lands on time at 21.
    assert!(
        !commitments(&sim).iter().any(|&(_, e)| e == 2),
        "{:?}",
        commitments(&sim)
    );
    assert!(
        commitments(&sim).contains(&(21, 3)),
        "{:?}",
        commitments(&sim)
    );
    assert!(!slots.iter().any(|s| (40..60).contains(s)), "{slots:?}");
    // The chain resumes in epoch 3, and the mid-run batch is the same
    // rule: epoch 4's commitment, queued at slot 40 with no epoch-2
    // block to carry it by slot 50, is dropped at 67 rather than
    // carried late, while epoch 5's lands inside its window.
    assert!(slots.contains(&67), "{slots:?}");
    assert!(
        !commitments(&sim).iter().any(|&(_, e)| e == 4),
        "{:?}",
        commitments(&sim)
    );
    assert!(
        commitments(&sim).contains(&(67, 5)),
        "{:?}",
        commitments(&sim)
    );
    replay(&sim);
}

#[test]
fn anchored_late_chain_keeps_its_anchors() {
    // The deadline is a commitment rule: period anchors queued beside
    // a dropped commitment still ride the next block.
    let p = sparse(KesScheme::HashAnchored);
    let sim = simulate(&p, 1, 4, 21);
    assert!(!commitments(&sim).iter().any(|&(_, e)| e == 2));
    assert!(
        sim.blocks.iter().any(|b| b
            .registrations
            .iter()
            .any(|r| matches!(r, Registration::Anchor { .. }))),
        "no anchor carried"
    );
    assert!(
        !sim.blocks
            .iter()
            .any(|b| (40..60).contains(&b.header.body.slot)),
        "epoch 2 block without a commitment"
    );
    replay(&sim);
}

#[test]
fn on_time_first_leader_is_unchanged() {
    // Control: seed 3 leads at slot 1, inside the window, and epoch
    // 2's commitment rides that first block exactly as before.
    let p = sparse(KesScheme::HashWots);
    let sim = simulate(&p, 1, 2, 3);
    assert_eq!(sim.blocks.first().map(|b| b.header.body.slot), Some(1));
    assert!(
        commitments(&sim).contains(&(1, 2)),
        "{:?}",
        commitments(&sim)
    );
    replay(&sim);
}
