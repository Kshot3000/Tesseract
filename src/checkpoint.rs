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
//! The temporary name is unique to each writer (process plus a counter):
//! a shared name let concurrent saves to one store truncate, rename, or
//! splice each other's temp file, and a probe of 400 concurrent saves
//! observed both failed saves and a corrupt live checkpoint. Uniqueness
//! makes each save intact; it does not order concurrent writers, so two
//! live signers sharing one store remain outside the guarantee (the
//! external anchor is what refuses a second signer a position). On Unix
//! the parent directory is synced after the rename — for a bare relative
//! filename too, whose parent Rust spells as the empty path — and a parent
//! directory the store itself creates is synced into its own parent first,
//! so the rename and any directory made for it, not just the file
//! contents, are durable (issue #401).
//! A forger that persists before releasing each signature (see
//! [`crate::forge::Forger`]) therefore always has a durable record of every
//! released signature, and a restart restores to at least that state — a
//! slot signed before the crash is never signed again.
//!
//! The guarantee covers process crash/restart against the live store, not
//! backup, filesystem, or VM-snapshot restore: an image rolled back to an
//! older *valid* checkpoint is indistinguishable from a current one (the
//! record carries no timestamp, monotonic counter, or chain
//! anchor), and the restored key re-signs offsets released after the
//! rolled-back state. `tests/checkpoint.rs` pins that boundary (issue #149).
//! The primary defense against it is the external monotonic anchor in
//! [`crate::anchor`] (issue #219), which a forger opts into with
//! `Forger::restored_with_anchor`; this local store alone never provides it.
//!
//! A forger persists a [`CheckpointRecord`] instead of the bare state
//! (issue #233): the signing state together with the public key of every
//! KES key it has held, in adoption order, and the current operational
//! certificate counter and start period. No secret is stored — the
//! operator supplies the current key's seed on restart, and it is refused
//! unless it derives the last key in the record. That closes ordinary
//! restart seed reuse; it cannot close image rollback, because the whole
//! record rolls back with the image. The anchored path therefore treats
//! the external signer's history ([`crate::anchor`]) as authoritative and
//! this record only as the local state to reconcile against it.
//!
//! [`CheckpointStore::load`] returns `Ok(None)` when no checkpoint exists yet
//! and fails loudly on a file that cannot describe a key with the store's
//! parameters. A well-formed but older state is not in that class: it loads
//! as if current, which is the rollback boundary above.

use std::fs;
#[cfg(unix)]
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::hash::Hash;
use crate::hashkes::HashKesState;

/// What a forger persists (issue #233): signing state bound to the public
/// identity of every KES key it has held. `held_keys` is in adoption
/// order and never empty in a valid record; its last key is the current
/// one, the only key `state`, `counter`, and `start_period` describe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckpointRecord {
    pub state: HashKesState,
    pub held_keys: Vec<Hash>,
    pub counter: u64,
    pub start_period: u32,
}

/// Record encoding: magic, the 13-byte state, counter, start period, key
/// count, then each 32-byte public key. Distinct from the bare 13-byte
/// state encoding, which carries no identity and which a forger refuses.
const RECORD_MAGIC: &[u8; 4] = b"TCK2";
const RECORD_HEADER: usize = 4 + HashKesState::ENCODED_LEN + 8 + 4 + 4;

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

    /// Refuse a state this store's own loader would reject (issue #337):
    /// a period the key does not have, or an offset outside the period.
    /// Checked through the decoder itself, so the write boundary can
    /// never drift from the read one. Without it, an out-of-range save
    /// reported success and atomically replaced a valid live checkpoint
    /// with one every restart rejected as corrupt.
    fn check_state(&self, state: &HashKesState) -> io::Result<()> {
        HashKesState::decode(&state.encode(), self.max_periods, self.slots_per_period)
            .map(|_| ())
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "checkpoint state is outside the key's periods or slots",
                )
            })
    }

    /// Persist `state` atomically: write and flush a temporary file next to
    /// the live checkpoint, then rename it into place. A crash at any point
    /// leaves either the old checkpoint or the new one as the live file,
    /// never a half-written one. An out-of-range state is refused before
    /// the file is touched, leaving the previous checkpoint intact.
    pub fn save(&self, state: &HashKesState) -> io::Result<()> {
        self.check_state(state)?;
        self.write_atomically(&state.encode())
    }

    /// Persist a forger's whole record with the same atomicity as
    /// [`CheckpointStore::save`]: state and key history move together, so
    /// a crash can never leave a fresh state beside a history that does
    /// not know the key it belongs to (issue #233).
    pub fn save_record(&self, record: &CheckpointRecord) -> io::Result<()> {
        self.check_state(&record.state)?;
        if record.held_keys.is_empty()
            || record
                .held_keys
                .iter()
                .enumerate()
                .any(|(i, k)| record.held_keys[..i].contains(k))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "checkpoint record key history is empty or repeats a key",
            ));
        }
        let mut bytes = Vec::with_capacity(RECORD_HEADER + 32 * record.held_keys.len());
        bytes.extend_from_slice(RECORD_MAGIC);
        bytes.extend_from_slice(&record.state.encode());
        bytes.extend_from_slice(&record.counter.to_be_bytes());
        bytes.extend_from_slice(&record.start_period.to_be_bytes());
        // Checked, not cast (#310): a history past the 4-byte count is
        // refused rather than written with a truncated count.
        let held = u32::try_from(record.held_keys.len()).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "checkpoint record key history past its 4-byte count",
            )
        })?;
        bytes.extend_from_slice(&held.to_be_bytes());
        for k in &record.held_keys {
            bytes.extend_from_slice(k);
        }
        self.write_atomically(&bytes)
    }

    fn write_atomically(&self, bytes: &[u8]) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                // Which ancestors are missing has to be read before
                // `create_dir_all` makes them (issue #401). Syncing each
                // created directory into its own parent happens right
                // after the creation and before the temp write, so a sync
                // failure here is reported with the live checkpoint still
                // untouched; only the rename's own directory sync, below,
                // necessarily comes after the live file has moved. A
                // directory another process creates between the check and
                // `create_dir_all` is synced anyway, which is harmless.
                #[cfg(unix)]
                let missing = missing_directories(parent);
                fs::create_dir_all(parent)?;
                #[cfg(unix)]
                for dir in &missing {
                    sync_directory(directory_to_sync(dir))?;
                }
            }
        }
        // A temp name no other writer shares, created exclusively so a
        // leftover from a reused pid is skipped rather than truncated.
        static NEXT_TMP: AtomicU64 = AtomicU64::new(0);
        let (tmp, mut f) = loop {
            let n = NEXT_TMP.fetch_add(1, Ordering::Relaxed);
            let tmp = self.tmp_path(n);
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)
            {
                Ok(f) => break (tmp, f),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        };
        let write = f.write_all(bytes).and_then(|()| f.sync_all());
        drop(f);
        if let Err(e) = write.and_then(|()| fs::rename(&tmp, &self.path)) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        // The file was synced before the rename; sync the directory so
        // the rename survives a crash too, whatever spelling named it —
        // a bare relative filename's parent is the empty path, and
        // filtering that out left its rename unsynced (issue #401). A
        // failure here still returns `Err` though the live file has
        // moved: the caller must not release a signature behind a
        // checkpoint whose rename may not be durable. Directory handles
        // are a Unix notion here, so other platforms keep the file sync
        // only.
        #[cfg(unix)]
        sync_directory(directory_to_sync(&self.path))?;
        Ok(())
    }

    /// The stored signing state, whether the file holds a bare state or a
    /// forger record: `Ok(None)` when no file exists yet, an `InvalidData`
    /// error when the file exists but cannot describe a key with these
    /// parameters (corrupt, truncated, or out of range).
    pub fn load(&self) -> io::Result<Option<HashKesState>> {
        let Some(bytes) = self.read()? else {
            return Ok(None);
        };
        // Length before magic (issue #459): the bare encoding starts
        // with the period in little endian, so one period spells the
        // record magic, and dispatching on the magic first sent that
        // successfully saved state to the record decoder to be rejected
        // as corrupt. Valid lengths are disjoint — a bare state is
        // exactly `ENCODED_LEN` bytes, a record header alone is longer.
        if bytes.len() != HashKesState::ENCODED_LEN && bytes.starts_with(RECORD_MAGIC) {
            return self.decode_record(&bytes).map(|r| Some(r.state));
        }
        HashKesState::decode(&bytes, self.max_periods, self.slots_per_period)
            .map(Some)
            .ok_or_else(|| self.corrupt())
    }

    /// The stored forger record (issue #233). A bare 13-byte state is
    /// refused here, not upgraded by guessing: it carries no key identity,
    /// so nothing can say which key, or which held-key history, it bounds.
    pub fn load_record(&self) -> io::Result<Option<CheckpointRecord>> {
        let Some(bytes) = self.read()? else {
            return Ok(None);
        };
        self.decode_record(&bytes).map(Some)
    }

    fn read(&self) -> io::Result<Option<Vec<u8>>> {
        match fs::read(&self.path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn corrupt(&self) -> io::Error {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("corrupt hash KES checkpoint at {}", self.path.display()),
        )
    }

    fn decode_record(&self, bytes: &[u8]) -> io::Result<CheckpointRecord> {
        let bad = || self.corrupt();
        if bytes.len() < RECORD_HEADER || !bytes.starts_with(RECORD_MAGIC) {
            return Err(bad());
        }
        let at = |from: usize, n: usize| &bytes[from..from + n];
        let state = HashKesState::decode(
            at(4, HashKesState::ENCODED_LEN),
            self.max_periods,
            self.slots_per_period,
        )
        .ok_or_else(bad)?;
        let o = 4 + HashKesState::ENCODED_LEN;
        let counter = u64::from_be_bytes(at(o, 8).try_into().unwrap());
        let start_period = u32::from_be_bytes(at(o + 8, 4).try_into().unwrap());
        let count = u32::from_be_bytes(at(o + 12, 4).try_into().unwrap()) as usize;
        // Exact length from the count: no truncation, no trailing bytes,
        // and no empty history.
        if count == 0
            || RECORD_HEADER
                .checked_add(count.checked_mul(32).ok_or_else(bad)?)
                .ok_or_else(bad)?
                != bytes.len()
        {
            return Err(bad());
        }
        let held_keys: Vec<Hash> = (0..count)
            .map(|i| at(RECORD_HEADER + 32 * i, 32).try_into().unwrap())
            .collect();
        if held_keys
            .iter()
            .enumerate()
            .any(|(i, k)| held_keys[..i].contains(k))
        {
            return Err(bad());
        }
        Ok(CheckpointRecord {
            state,
            held_keys,
            counter,
            start_period,
        })
    }

    fn tmp_path(&self, n: u64) -> PathBuf {
        let mut s = self.path.as_os_str().to_os_string();
        s.push(format!(".tmp-{}-{n}", std::process::id()));
        PathBuf::from(s)
    }
}

/// The directory holding `path`'s entry, the one a sync makes that entry
/// durable in (issue #401). Rust spells a bare relative name's parent as
/// the empty path and gives the root and the empty path no parent at all;
/// an empty or missing parent means the current directory. That fallback
/// never rescues a save to the root or the empty path: both fail at the
/// temp creation or the rename, before any sync is reached, and the root
/// is never a directory this store creates.
#[cfg(unix)]
fn directory_to_sync(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

/// The ancestors of `dir` that do not exist yet, `dir` included, shallow
/// first — the directories `create_dir_all` is about to make, each of
/// which then has to be synced into its own parent (issue #401). The walk
/// stops at the first existing ancestor, at the empty parent a bare
/// relative name carries, or where there is no parent.
///
/// `exists` follows symlinks and answers `false` on any error, so a
/// dangling symlink or an unreadable ancestor can read as missing here,
/// and a chain through a file stops at the file. None of that is masked:
/// the caller runs `create_dir_all` next, which surfaces each of those
/// as its own error, and syncs only after it succeeds. Paths are not normalized, so a
/// `..` component can put an extra, harmless sync in the list.
#[cfg(unix)]
fn missing_directories(dir: &Path) -> Vec<PathBuf> {
    let mut missing = Vec::new();
    let mut current = Some(dir);
    while let Some(path) = current {
        if path.as_os_str().is_empty() || path.exists() {
            break;
        }
        missing.push(path.to_path_buf());
        current = path.parent();
    }
    missing.reverse();
    missing
}

#[cfg(unix)]
fn sync_directory(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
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
        assert!(
            fs::read_dir(store.path().parent().unwrap())
                .unwrap()
                .count()
                == 1,
            "the temp file is renamed away, leaving only the live file"
        );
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

    #[test]
    fn record_binds_state_to_key_history_and_refuses_identity_less_or_corrupt_files() {
        let store = tmp_store("record", 4, 10);
        let record = CheckpointRecord {
            state: HashKesState {
                period: 1,
                last_signed: Some(2),
            },
            held_keys: vec![[1; 32], [2; 32]],
            counter: 1,
            start_period: 3,
        };
        assert_eq!(store.load_record().unwrap(), None);
        store.save_record(&record).unwrap();
        assert_eq!(store.load_record().unwrap(), Some(record.clone()));
        assert_eq!(store.load().unwrap(), Some(record.state));
        // Empty and repeated histories are refused at write time.
        for held_keys in [vec![], vec![[1; 32], [1; 32]]] {
            assert!(store
                .save_record(&CheckpointRecord {
                    held_keys,
                    ..record.clone()
                })
                .is_err());
        }
        assert_eq!(store.load_record().unwrap(), Some(record.clone()));
        // A bare identity-less state loads as a state, never as a record.
        store.save(&record.state).unwrap();
        assert_eq!(store.load().unwrap(), Some(record.state));
        assert!(store.load_record().is_err());
        // Truncation, trailing bytes, a repeated key, and an out-of-range
        // state inside a record all fail closed.
        store.save_record(&record).unwrap();
        let good = fs::read(store.path()).unwrap();
        for mut bad in [
            good[..good.len() - 1].to_vec(),
            [good.clone(), vec![0]].concat(),
        ] {
            fs::write(store.path(), &bad).unwrap();
            assert!(store.load_record().is_err());
            bad.clear();
        }
        let mut repeated = good.clone();
        repeated[RECORD_HEADER + 32..].copy_from_slice(&[1; 32]);
        fs::write(store.path(), repeated).unwrap();
        assert!(store.load_record().is_err());
        let mut out_of_range = good;
        out_of_range[4..4 + HashKesState::ENCODED_LEN].copy_from_slice(
            &HashKesState {
                period: 9,
                last_signed: None,
            }
            .encode(),
        );
        fs::write(store.path(), out_of_range).unwrap();
        assert!(store.load_record().is_err());
    }

    #[test]
    fn concurrent_saves_to_one_store_stay_intact() {
        // Regression: every writer used the same "<path>.tmp", so
        // concurrent saves truncated/renamed each other's temp file —
        // the failing-first probe saw failed saves and corrupt live
        // checkpoints. Each save must now land whole or not at all, and
        // the live file must always be one writer's exact record. Which
        // concurrent writer lands last is deliberately not asserted:
        // ordering two live signers is the anchor's job, not the store's.
        use std::sync::{Arc, Barrier};
        let store = tmp_store("concurrent", 4, 1000);
        for round in 0..25u64 {
            let records: Vec<CheckpointRecord> = (0..8u8)
                .map(|i| CheckpointRecord {
                    state: HashKesState {
                        period: 1,
                        last_signed: Some(round),
                    },
                    // Different history lengths make a spliced file visible.
                    held_keys: (0..=i).map(|k| [k + 1; 32]).collect(),
                    counter: i as u64,
                    start_period: 0,
                })
                .collect();
            let barrier = Arc::new(Barrier::new(records.len()));
            let handles: Vec<_> = records
                .iter()
                .cloned()
                .map(|r| {
                    let (s, b) = (store.clone(), barrier.clone());
                    std::thread::spawn(move || {
                        b.wait();
                        s.save_record(&r)
                    })
                })
                .collect();
            for h in handles {
                h.join().unwrap().unwrap();
            }
            let live = store.load_record().unwrap().unwrap();
            assert!(
                records.contains(&live),
                "live record is one writer's whole record"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn directory_sync_covers_every_path_spelling() {
        // Issue #401: a bare relative filename synced no directory at
        // all, because its parent is the empty path. The fsync itself is
        // not portably unit-observable — there is no crash simulation
        // in-tree — so this pins the resolution the sync goes through,
        // for the checkpoint and for a directory the store creates
        // alike; the syscall trace is the observed evidence either side
        // of the fix.
        for (path, dir) in [
            ("kes.ckpt", "."),
            ("./kes.ckpt", "."),
            ("sub/kes.ckpt", "sub"),
            ("/kes.ckpt", "/"),
            ("a/b/kes.ckpt", "a/b"),
            ("sub", "."),
            ("a/b", "a"),
        ] {
            assert_eq!(directory_to_sync(Path::new(path)), Path::new(dir), "{path}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn created_parents_are_computed_shallow_first_and_errors_stay_errors() {
        // Issue #401, second half: a parent the store creates was synced
        // after the rename, but the directory holding its entry never
        // was. As above, the fsync is not unit-observable; this pins the
        // created-ancestor computation the syncs are driven from, and
        // that a file or dangling-symlink parent still fails in
        // `create_dir_all` rather than being masked.
        let store = tmp_store("created-parents", 4, 10);
        let root = store.path().parent().unwrap().to_path_buf();
        fs::create_dir_all(&root).unwrap();
        assert_eq!(missing_directories(&root), Vec::<PathBuf>::new());
        assert_eq!(
            missing_directories(&root.join("a/b")),
            vec![root.join("a"), root.join("a/b")],
            "a missing chain, shallow first"
        );
        fs::create_dir_all(root.join("a")).unwrap();
        assert_eq!(
            missing_directories(&root.join("a/b")),
            vec![root.join("a/b")],
            "only the still-missing tail of a partly existing chain"
        );
        assert_eq!(missing_directories(&root.join("a")), Vec::<PathBuf>::new());
        // A first save two new directories deep lands and round-trips.
        let nested = CheckpointStore::new(root.join("c/d/kes.ckpt"), 4, 10);
        let state = HashKesState {
            period: 1,
            last_signed: Some(2),
        };
        nested.save(&state).unwrap();
        assert_eq!(nested.load().unwrap(), Some(state));
        // A parent that is a file, and a dangling symlink, are still the
        // errors they were before the missing-ancestor walk existed.
        fs::write(root.join("file"), b"x").unwrap();
        std::os::unix::fs::symlink(root.join("nowhere"), root.join("dangle")).unwrap();
        for parent in ["file", "dangle"] {
            let bad = CheckpointStore::new(root.join(parent).join("kes.ckpt"), 4, 10);
            assert!(bad.save(&state).is_err(), "{parent}");
        }
        let _ = fs::remove_dir_all(&root);
    }
}
