//! Issue #253: well-formed extreme CLI values must exit 2, not wrap.
//! 2^59 epochs wrapped `epochs * 2400` to 0 (netsim printed "common
//! prefix: held" over zero slots, exit 0); delay=u64::MAX wrapped the
//! delivery slot to the current slot and delivered near-instantly.

use std::process::Command;

fn refused(bin: &str, args: &[&str], needle: &str) {
    let out = Command::new(bin).args(args).output().expect("run bin");
    assert_eq!(out.status.code(), Some(2), "{bin} {args:?}");
    assert!(
        out.stdout.is_empty(),
        "no report: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains(needle), "{err}");
}

#[test]
fn extreme_epochs_and_delay_refuse_instead_of_wrapping() {
    let wrap = "576460752303423488"; // 2^59; * 2400 = 75 * 2^64
    refused(env!("CARGO_BIN_EXE_sim"), &["1", wrap], "does not fit u64");
    refused(
        env!("CARGO_BIN_EXE_sim"),
        &["1", "18446744073709551615"],
        "does not fit u64",
    );
    refused(
        env!("CARGO_BIN_EXE_netsim"),
        &["pools=2", &format!("epochs={wrap}")],
        "does not fit u64",
    );
    refused(
        env!("CARGO_BIN_EXE_netsim"),
        &["pools=2", "epochs=1", "delay=18446744073709551615"],
        "latest delivery slot",
    );
    refused(
        env!("CARGO_BIN_EXE_netsim"),
        &["pools=2", "epochs=1", "cross=18446744073709551615"],
        "latest delivery slot",
    );
}

/// Issue #261: vote-key periods past u32 exit 2, not wrap.
/// epochs=572662306 round=5 needs exactly 2^32 periods (cast to 0,
/// keygen panic exit 101); epochs=458129845 round=4 needs 2^32 + 1
/// (cast to 1, keys expiring almost at once). Both voting gadgets.
#[test]
fn vote_periods_past_u32_refuse_instead_of_wrapping() {
    for args in [
        vec!["pools=2", "fin=1", "epochs=572662306", "round=5"],
        vec!["pools=2", "fin=1", "epochs=458129845", "round=4"],
        vec!["pools=2", "peras=1", "epochs=572662306", "round=5"],
    ] {
        refused(env!("CARGO_BIN_EXE_netsim"), &args, "past u32");
    }
}

/// Issue #397: unrepresentable counts exit 2, not capacity-overflow
/// panic 101. All three were verified exit 101 on 6249c3c; seats are
/// dealt even in a non-voting run, so inert `seats=` refuses too.
#[test]
fn unrepresentable_counts_refuse_instead_of_panicking() {
    let max = usize::MAX.to_string();
    refused(env!("CARGO_BIN_EXE_sim"), &[&max, "1"], "cannot fit a Vec");
    refused(
        env!("CARGO_BIN_EXE_netsim"),
        &[&format!("pools={max}"), "epochs=1"],
        "cannot fit a Vec",
    );
    refused(
        env!("CARGO_BIN_EXE_netsim"),
        &["pools=2", "epochs=1", &format!("seats={max}")],
        "cannot fit a Vec",
    );
    // Control: a small honest run still runs.
    let out = Command::new(env!("CARGO_BIN_EXE_sim"))
        .args(["2", "1"])
        .output()
        .expect("run sim");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
