//! A bare checkpoint state whose period bytes spell the record magic must
//! still load as the bare state it is (issue #459). The bare encoding is exactly
//! `HashKesState::ENCODED_LEN` bytes starting with the period in little
//! endian, so one period begins with `TCK2`; dispatching on the magic
//! before the length sent that successfully saved state to the record
//! decoder, which rejected it as corrupt — a save reporting success and
//! atomically replacing a valid checkpoint with one its own loader
//! refuses, the failure class issue #337 closed for range validation.

use std::fs;
use std::io;

use tesseract::checkpoint::{CheckpointRecord, CheckpointStore};
use tesseract::hashkes::HashKesState;

/// The period whose little-endian bytes are the record magic `TCK2`.
const MAGIC_PERIOD: u32 = u32::from_le_bytes(*b"TCK2");

fn temp_store(name: &str) -> CheckpointStore {
    let dir = std::env::temp_dir().join(format!(
        "tesseract-ckpt-magic-{name}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    CheckpointStore::new(dir.join("kes.ckpt"), MAGIC_PERIOD + 1, 10)
}

fn state(period: u32, last_signed: Option<u64>) -> HashKesState {
    HashKesState {
        period,
        last_signed,
    }
}

#[test]
fn bare_state_spelling_the_record_magic_roundtrips() {
    assert_eq!(MAGIC_PERIOD, 843_793_236);
    let store = temp_store("bare");
    store.save(&state(2, Some(5))).unwrap();
    assert_eq!(store.load().unwrap(), Some(state(2, Some(5))));
    for colliding in [state(MAGIC_PERIOD, Some(9)), state(MAGIC_PERIOD, None)] {
        assert_eq!(&colliding.encode()[..4], b"TCK2");
        store.save(&colliding).unwrap();
        assert_eq!(store.load().unwrap(), Some(colliding));
        // Still a bare state: it carries no key identity, so the record
        // loader keeps refusing it rather than guessing a history.
        assert_eq!(
            store.load_record().unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
}

#[test]
fn records_and_corrupt_magic_files_are_unchanged() {
    let store = temp_store("record");
    // A real record holding that same state still decodes as a record.
    let record = CheckpointRecord {
        state: state(MAGIC_PERIOD, Some(9)),
        held_keys: vec![[7; 32]],
        counter: 2,
        start_period: 0,
    };
    store.save_record(&record).unwrap();
    assert_eq!(store.load().unwrap(), Some(record.state));
    assert_eq!(store.load_record().unwrap(), Some(record));
    // Magic-prefixed files of any other length stay corrupt: a truncated
    // record header, and a bare state with a trailing byte.
    let mut truncated = b"TCK2".to_vec();
    truncated.resize(32, 0);
    let mut trailing = state(MAGIC_PERIOD, Some(9)).encode().to_vec();
    trailing.push(0);
    for bad in [truncated, trailing, b"TCK2".to_vec()] {
        fs::write(store.path(), &bad).unwrap();
        assert_eq!(
            store.load().unwrap_err().kind(),
            io::ErrorKind::InvalidData,
            "{} bytes",
            bad.len()
        );
    }
}
