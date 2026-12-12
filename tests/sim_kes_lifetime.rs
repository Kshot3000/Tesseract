//! Issue #351: the CLI simulators never rotate block-KES keys, so a run
//! past one key's lifetime is not a longer simulation. `Params::small()`
//! keys cover 64 periods x 300 slots = 19,200 slots, exactly 8 epochs:
//! `sim 1 9` panicked unwrapping the first post-expiry forge, and
//! `netsim pools=1 epochs=9` exited 0 printing rates and a common-prefix
//! verdict for slots in which no block could be produced.

use std::process::Command;

use tesseract::params::Params;

fn refused(bin: &str, args: &[&str]) {
    let out = Command::new(bin).args(args).output().expect("run bin");
    assert_eq!(
        out.status.code(),
        Some(2),
        "{bin} {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.stdout.is_empty(),
        "no report: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("do not rotate"), "{err}");
    assert!(err.contains("19200"), "{err}");
}

#[test]
fn lifetime_is_derived_and_checked() {
    let p = Params::small();
    assert_eq!(p.kes_key_lifetime_slots(), Some(19_200));
    // 8 epochs exactly fits the half-open slot range; one slot more does not.
    assert_eq!(8 * p.slots_per_epoch, 19_200);
    // A lifetime past u64 is None: every representable run fits inside it,
    // so callers must not refuse on this ground.
    let mut huge = Params::small();
    huge.max_kes_periods = u32::MAX;
    huge.slots_per_kes_period = u64::MAX;
    assert_eq!(huge.kes_key_lifetime_slots(), None);
}

#[test]
fn sim_refuses_epochs_past_the_key_lifetime() {
    refused(env!("CARGO_BIN_EXE_sim"), &["1", "9"]);
}

#[test]
fn netsim_refuses_epochs_past_the_key_lifetime_every_scheme() {
    for kes in ["hash", "anchored", "mldsa"] {
        refused(
            env!("CARGO_BIN_EXE_netsim"),
            &["pools=1", "epochs=9", &format!("kes={kes}")],
        );
    }
}
