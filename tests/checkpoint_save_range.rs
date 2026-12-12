//! A checkpoint save must never persist a state its own loader refuses
//! (issue #337): before the fix, `save` and `save_record` reported success
//! for a period the key does not have or an offset outside the period,
//! atomically replacing a valid live checkpoint with one every restart
//! then rejected as corrupt — the prior no-reuse record gone.

use std::fs;
use std::io;

use tesseract::checkpoint::{CheckpointRecord, CheckpointStore};
use tesseract::hashkes::HashKesState;

fn temp_store(name: &str, max_periods: u32, slots_per_period: u64) -> CheckpointStore {
    let dir = std::env::temp_dir().join(format!(
        "tesseract-ckpt-range-{name}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    CheckpointStore::new(dir.join("kes.ckpt"), max_periods, slots_per_period)
}

fn state(period: u32, last_signed: Option<u64>) -> HashKesState {
    HashKesState {
        period,
        last_signed,
    }
}

#[test]
fn save_refuses_out_of_range_state_and_keeps_the_valid_checkpoint() {
    let store = temp_store("bare", 4, 10);
    let valid = state(2, Some(5));
    store.save(&valid).unwrap();
    for bad in [
        state(4, None), // a period the key does not have
        state(4, Some(0)),
        state(u32::MAX, None),
        state(0, Some(10)), // an offset outside the period
        state(3, Some(u64::MAX)),
    ] {
        assert_eq!(
            store.save(&bad).unwrap_err().kind(),
            io::ErrorKind::InvalidInput,
            "{bad:?}"
        );
        assert_eq!(store.load().unwrap(), Some(valid), "after {bad:?}");
    }
    // The exact boundary the loader accepts still saves and loads.
    let edge = state(3, Some(9));
    store.save(&edge).unwrap();
    assert_eq!(store.load().unwrap(), Some(edge));
}

#[test]
fn save_record_refuses_out_of_range_state_and_keeps_the_valid_record() {
    let store = temp_store("record", 4, 10);
    let record = CheckpointRecord {
        state: state(1, Some(3)),
        held_keys: vec![[7; 32]],
        counter: 2,
        // Absolute periods are not bounded by the key's own period count.
        start_period: 100,
    };
    store.save_record(&record).unwrap();
    for bad in [state(4, None), state(1, Some(10))] {
        let refused = CheckpointRecord {
            state: bad,
            ..record.clone()
        };
        assert_eq!(
            store.save_record(&refused).unwrap_err().kind(),
            io::ErrorKind::InvalidInput,
            "{bad:?}"
        );
        assert_eq!(store.load_record().unwrap(), Some(record.clone()));
    }
}

#[test]
fn a_refused_first_save_leaves_no_checkpoint() {
    let store = temp_store("fresh", 4, 10);
    assert!(store.save(&state(4, None)).is_err());
    assert_eq!(store.load().unwrap(), None);
    // A store whose key has no periods can describe no state at all.
    let degenerate = temp_store("degenerate", 0, 10);
    assert!(degenerate.save(&state(0, None)).is_err());
    assert_eq!(degenerate.load().unwrap(), None);
}
