//! A live Peras run needs a positive certificate boost. `boost=0`
//! used to exit 0: `record_boost` returns false when the boost does
//! not exceed the recorded 0, so every observed quorum was counted
//! as no quorum and the node entered cooldown instead of certifying.

use std::process::{Command, Output};

fn netsim(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_netsim"))
        .args(args)
        .output()
        .expect("run netsim")
}

#[test]
fn live_peras_boost_zero_exits_2() {
    let out = netsim(&["epochs=1", "peras=1", "boost=0"]);
    assert_eq!(out.status.code(), Some(2), "must exit 2");
    let msg = String::from_utf8(out.stderr).unwrap();
    assert!(msg.contains("boost=0"), "expected boost=0 in {msg:?}");
    assert!(out.stdout.is_empty(), "must print no report");
}

#[test]
fn smallest_positive_boost_and_inert_zero_still_run() {
    // boost=1 is representable; boost=0 without live Peras is
    // set-but-inert (fin wins over peras, as documented).
    for args in [
        &["epochs=1", "peras=1", "boost=1"][..],
        &["epochs=1", "boost=0"][..],
        &["epochs=1", "fin=1", "peras=1", "boost=0"][..],
    ] {
        let out = netsim(args);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!out.stdout.is_empty(), "{args:?} must print a report");
    }
}

#[test]
fn cooldown_zero_counts_no_cooldowns_and_boost_one_certifies() {
    let out = netsim(&["epochs=1", "peras=1", "cooldown=0"]);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.contains("cooldowns entered by honest nodes: 0;"),
        "{text}"
    );
    let out = netsim(&["epochs=1", "peras=1", "boost=1"]);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        !text.contains("certificates recorded by honest nodes: 0;"),
        "{text}"
    );
}
