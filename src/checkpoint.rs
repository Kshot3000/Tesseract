//! Durable storage for hash-KES signing checkpoints (SPEC §12).
//!
//! [`crate::hashkes::HashKesState`] snapshots how far a key has signed and
//! [`crate::hashkes::HashKesSecret::restore`] rebuilds the key from it, but
//! the prototype had nowhere to put the snapshot: the no-reuse guard died
//! with the process. This module is the storage layer.
//!
//! [`CheckpointStore::save`] is write-ahead: the new checkpoint goes to a
//! temporary file next to the live one, is flushed, and is then renamed over
//! the live file, so a crash mid-write leaves the previous checkpoint intact.
//! A forger that persists before releasing each signature (see
//! [`crate::forge::Forger`]) therefore always has a durable record of every
//! released signature, and a restart restores to at least that state — a
//! slot signed before the crash is never signed again.
//!
//! The guarantee covers process crash/restart against the live store, not
//! backup, filesystem, or VM-snapshot restore: an image rolled back to an
//! older *valid* checkpoint is indistinguishable from a current one (the
//! 13-byte encoding carries no timestamp, monotonic counter, or chain
//! anchor), and the restored key re-signs offsets released after the
//! rolled-back state. `tests/checkpoint.rs` pins that boundary (issue #149).
//! The primary defense against it is the external monotonic anchor in
//! [`crate::anchor`] (issue #219), which a forger opts into with
//! `Forger::restored_with_anchor`; this local store alone never provides it.
//!
//! [`CheckpointStore::load`] returns `Ok(None)` when no checkpoint exists yet
//! and fails loudly on a file that cannot describe a key with the store's
//! parameters. A well-formed but older state is not in that class: it loads
//! as if current, which is the rollback boundary above.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::hashkes::HashKesState;

/// A file-backed checkpoint store for one pool's hash KES key.
#[derive(Clone, Debug)]
pub struct CheckpointStore {
    path: PathBuf,
    max_periods: u32,
    slots_per_period: u64,
}

impl CheckpointStore {
    /// A store at `path`, validating checkpoints against a key with
    /// `max_periods` periods of `slots_per_period` slots each. The parent
    /// directory is created on the first `save`.
    pub fn new(path: impl Into<PathBuf>, max_periods: u32, slots_per_period: u64) -> Self {
        CheckpointStore {
            path: path.into(),
            max_periods,
            slots_per_period,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Persist `state` atomically: write and flush a temporary file next to
    /// the live checkpoint, then rename it into place. A crash at any point
    /// leaves either the old checkpoint or the new one as the live file,
    /// never a half-written one.
    pub fn save(&self, state: &HashKesState) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let tmp = self.tmp_path();
        let mut f = File::create(&tmp)?;
        f.write_all(&state.encode())?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, &self.path)?;
        Ok(())
    }

    /// The stored checkpoint: `Ok(None)` when no file exists yet, an
    /// `InvalidData` error when the file exists but cannot describe a key
    /// with these parameters (corrupt, truncated, or out of range).
    pub fn load(&self) -> io::Result<Option<HashKesState>> {
        match fs::read(&self.path) {
            Ok(bytes) => HashKesState::decode(&bytes, self.max_periods, self.slots_per_period)
                .map(Some)
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("corrupt hash KES checkpoint at {}", self.path.display()),
                    )
                }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn tmp_path(&self) -> PathBuf {
        let mut s = self.path.as_os_str().to_os_string();
        s.push(".tmp");
        PathBuf::from(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A store over a fresh temporary directory, cleaned before and after.
    fn tmp_store(name: &str, max_periods: u32, slots_per_period: u64) -> CheckpointStore {
        let dir = std::env::temp_dir().join(format!(
            "tesseract-ckpt-{name}-{}-{}",
            std::process::id(),
            std::thread::current()
                .name()
                .unwrap_or("t")
                .replace("::", "_")
        ));
        let _ = fs::remove_dir_all(&dir);
        CheckpointStore::new(dir.join("kes.ckpt"), max_periods, slots_per_period)
    }

    fn tmp_of(store: &CheckpointStore) -> PathBuf {
        let mut s = store.path().as_os_str().to_os_string();
        s.push(".tmp");
        PathBuf::from(s)
    }

    #[test]
    fn save_load_roundtrip() {
        let store = tmp_store("roundtrip", 4, 10);
        let state = HashKesState {
            period: 2,
            last_signed: Some(7),
        };
        assert_eq!(store.load().unwrap(), None);
        store.save(&state).unwrap();
        assert_eq!(store.load().unwrap(), Some(state));
        assert_eq!(
            fs::read(store.path()).unwrap().len(),
            HashKesState::ENCODED_LEN
        );
        // A second save replaces the live file atomically.
        let next = HashKesState {
            period: 2,
            last_signed: Some(8),
        };
        store.save(&next).unwrap();
        assert_eq!(store.load().unwrap(), Some(next));
        assert!(!tmp_of(&store).exists(), "the temp file is renamed away");
    }

    #[test]
    fn crash_mid_write_leaves_the_previous_checkpoint() {
        let store = tmp_store("midwrite", 4, 10);
        let first = HashKesState {
            period: 0,
            last_signed: Some(1),
        };
        store.save(&first).unwrap();
        // A crash halfway through the next save's temp write: the live file
        // must still describe the previous state.
        fs::write(tmp_of(&store), [9, 9, 9]).unwrap();
        assert_eq!(store.load().unwrap(), Some(first));
        // And the next real save still works over the leftover temp file.
        let next = HashKesState {
            period: 0,
            last_signed: Some(5),
        };
        store.save(&next).unwrap();
        assert_eq!(store.load().unwrap(), Some(next));
    }

    #[test]
    fn corrupt_checkpoint_fails_loudly() {
        let store = tmp_store("corrupt", 4, 10);
        // Truncated file.
        fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        fs::write(store.path(), [0u8; HashKesState::ENCODED_LEN - 1]).unwrap();
        assert!(matches!(
            store.load(),
            Err(ref e) if e.kind() == io::ErrorKind::InvalidData
        ));
        // Right length, unknown tag.
        let mut bad_tag = HashKesState {
            period: 1,
            last_signed: Some(2),
        }
        .encode();
        bad_tag[4] = 2;
        fs::write(store.path(), bad_tag).unwrap();
        assert!(store.load().is_err());
        // Well-formed encoding, but out of range for this store's parameters.
        fs::write(
            store.path(),
            HashKesState {
                period: 9,
                last_signed: None,
            }
            .encode(),
        )
        .unwrap();
        assert!(store.load().is_err());
    }
}
