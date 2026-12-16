//! Netsim splits a fixed 1,000,000 integer stake units. A stated
//! side of that split must not truncate to zero and then publish a
//! report for a different scenario: a tiny positive `adv=` used to
//! register the adversary with no stake, a near-one `adv=` used to
//! register every honest pool with no stake, and more pools than
//! stake units used to register everyone with no stake.

use std::process::{Command, Output};

fn netsim(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_netsim"))
        .args(args)
        .output()
        .expect("run netsim")
}

fn assert_refused(args: &[&str], needle: &str) {
    let out = netsim(args);
    assert_eq!(out.status.code(), Some(2), "{args:?} must exit 2");
    let msg = String::from_utf8(out.stderr).unwrap();
    assert!(
        msg.contains(needle),
        "{args:?}: expected {needle:?} in {msg:?}"
    );
    assert!(out.stdout.is_empty(), "{args:?} must print no report");
}

#[test]
fn stated_adversary_or_honest_side_truncating_to_zero_exits_2() {
    // 0.0000001 * 1,000,000 truncates the adversary to 0 units.
    assert_refused(
        &["pools=3", "epochs=1", "adv=0.0000001"],
        "adversary stake truncates to 0",
    );
    // The honest total itself truncates to 0 units.
    assert_refused(
        &["pools=3", "epochs=1", "adv=0.9999999"],
        "honest stake truncates to 0",
    );
    // One honest unit in total still leaves each of two honest
    // pools at 0 under the existing equal split; the fix refuses
    // rather than redistributing remainders into a new scenario.
    assert_refused(
        &["pools=3", "epochs=1", "adv=0.999999"],
        "honest stake truncates to 0",
    );
}

#[test]
fn more_pools_than_stake_units_exits_2() {
    // Not run against the unmodified binary: it would try to build
    // every pool before discovering each stake is 0. The refusal
    // belongs with argument validation, before any pool exists.
    assert_refused(
        &["pools=1000001", "epochs=1"],
        "per-pool stake truncates to 0",
    );
}

#[test]
fn smallest_representable_sides_still_run() {
    // One adversary unit, one unit for each honest pool, and the
    // stated degenerate endpoint adv=1 (not a truncation).
    for adv in ["adv=0.000001", "adv=0.999997", "adv=1"] {
        let out = netsim(&["pools=3", "epochs=1", adv]);
        assert!(
            out.status.success(),
            "{adv}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(String::from_utf8(out.stdout)
            .unwrap()
            .contains("3 pools, 1 epochs"));
    }
}
