//! External monotonic anchor for hash-KES signing (SPEC §12, issue #219).
//!
//! A local checkpoint cannot distinguish a current state from an older
//! valid one restored with a backup or VM image. The anchor is the part
//! of the signing state that lives *outside* that restorable image: it
//! binds one hash-KES key identity (its public key) to the highest
//! `(period, offset)` ever reserved for it, where `period` is relative
//! to that key. A forger must reserve a position on the anchor before
//! it creates or releases the signature for it, and the anchor must
//! refuse every position at or below its high-water mark. Rolling the
//! node image back therefore cannot re-open a WOTS+ leaf: the restored
//! forger either fast-forwards to the anchor or fails closed.
//!
//! No central service is required. [`MonotonicAnchor`] is the whole
//! contract, and a deployment can implement it with a separate signer
//! process/machine, a TPM or HSM monotonic counter, or an append-only
//! witness, as long as `reserve` is atomic (compare-and-advance, so
//! two clones cannot both win one position) and durable before it
//! returns `Ok`.
//!
//! Limits, stated plainly: this trait and the in-memory reference
//! adapter below do not prove any production hardware or service
//! actually provides that atomicity, durability, or separation from
//! the restorable image — that is a property of the deployment's
//! adapter. And an anchor consulted by software cannot stop a
//! malicious holder of an exportable key from signing around it;
//! that threat needs non-exportable keys, or signing *through* the
//! anchor, neither of which this prototype implements.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use crate::hash::Hash;
use crate::hashkes::HashKesState;

/// One hash-KES signing position: a key-relative period and the slot
/// offset inside it. Ordered lexicographically, which is signing
/// order: every position of a later period is above every position of
/// an earlier one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct HighWater {
    pub period: u32,
    pub offset: u64,
}

/// Why an anchor refused. Every variant is fail-closed for the caller:
/// no signature may be released on the back of a refused reservation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorError {
    /// The anchor could not be reached or could not durably record the
    /// reservation. Signing stops rather than proceeding unanchored.
    Unavailable,
    /// The anchor is enrolled for a different key identity.
    WrongKey,
    /// The requested position is at or below the high-water mark: it
    /// was already reserved (or passed), so signing it could reuse a
    /// WOTS+ one-time leaf.
    NotAboveHighWater {
        requested: HighWater,
        high_water: HighWater,
    },
}

impl fmt::Display for AnchorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

impl std::error::Error for AnchorError {}

/// The external monotonic anchor contract (see the module docs).
///
/// Implementations must guarantee, for the enrolled key identity:
///
/// - `reserve` is atomic: of two concurrent reservations for the same
///   position, at most one returns `Ok`;
/// - a successful reservation is durable outside the signer's
///   restorable image before `reserve` returns `Ok`;
/// - the high-water mark never moves backwards, and a position at or
///   below it is always refused;
/// - any doubt (unreachable, corrupt, wrong key) is an `Err`, never a
///   guess.
pub trait MonotonicAnchor: Send + Sync {
    /// The highest position reserved for `key`, or `None` if the key
    /// is enrolled but has never reserved one.
    fn high_water(&self, key: &Hash) -> Result<Option<HighWater>, AnchorError>;

    /// Atomically advance the high-water mark to `requested`, refusing
    /// anything at or below the current mark. Write-ahead: the caller
    /// reserves before creating the signature, so a crash after a
    /// successful reservation burns the position rather than re-opening
    /// it.
    fn reserve(&self, key: &Hash, requested: HighWater) -> Result<(), AnchorError>;
}

/// Why a restarted hash-KES signer cannot resume under its anchor. Every
/// case fails closed: recovery is key rotation onto a newly enrolled
/// anchor, not a guess about which state to trust.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResumeError {
    /// The local checkpoint has signing history, but the anchor has never
    /// reserved a position: signatures may have been released unanchored.
    UnanchoredHistory { local: HashKesState },
    /// The anchor's high-water mark is a position this key cannot have.
    OutsideKey(HighWater),
    /// The local checkpoint is ahead of the anchor: signatures may have
    /// been released unanchored, so neither state bounds the other.
    LocalAhead {
        local: HashKesState,
        high_water: HighWater,
    },
}

impl fmt::Display for ResumeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ResumeError::UnanchoredHistory { .. } => {
                write!(
                    f,
                    "local checkpoint has signing history the anchor never reserved"
                )
            }
            ResumeError::OutsideKey(h) => write!(f, "anchor high-water {h:?} is outside this key"),
            ResumeError::LocalAhead { local, high_water } => write!(
                f,
                "local checkpoint {local:?} is ahead of anchor high-water {high_water:?}"
            ),
        }
    }
}

impl std::error::Error for ResumeError {}

/// The state a restarted hash-KES signer resumes from, given its local
/// checkpoint and the anchor's high-water mark (`None` if the anchor has
/// reserved nothing). These are the startup rules of
/// `Forger::restored_with_anchor`, shared with the C ABI in `ffi/`:
///
/// - no high-water mark: only a fresh key (period 0, nothing signed) may
///   start;
/// - a mark outside the key, or a local checkpoint ahead of the mark:
///   refused;
/// - the mark ahead of the local checkpoint (an image rollback, or a crash
///   between reservation and checkpoint): resume *at the mark*, so no
///   position at or below it can be signed again. The caller persists the
///   returned state.
pub fn resume_state(
    local: HashKesState,
    high: Option<HighWater>,
    max_periods: u32,
    slots_per_period: u64,
) -> Result<HashKesState, ResumeError> {
    let Some(h) = high else {
        if local.period != 0 || local.last_signed.is_some() {
            return Err(ResumeError::UnanchoredHistory { local });
        }
        return Ok(local);
    };
    if h.period >= max_periods || h.offset >= slots_per_period {
        return Err(ResumeError::OutsideKey(h));
    }
    let local_signed = local.last_signed.map(|offset| HighWater {
        period: local.period,
        offset,
    });
    if local.period > h.period || local_signed.is_some_and(|l| l > h) {
        return Err(ResumeError::LocalAhead {
            local,
            high_water: h,
        });
    }
    Ok(HashKesState {
        period: h.period,
        last_signed: Some(h.offset),
    })
}

/// Reference adapter: one enrolled key, a mutex making `reserve`
/// atomic within this process, and a switch to inject unavailability.
///
/// This is a model of the contract for tests, **not** an external
/// anchor: it lives in the signer's own memory, so it provides no
/// protection against an image rollback that restores the process
/// with it. A deployment adapter must put the same state somewhere
/// the rollback cannot reach.
pub struct InMemoryMonotonicAnchor {
    key: Hash,
    high_water: Mutex<Option<HighWater>>,
    available: AtomicBool,
}

impl InMemoryMonotonicAnchor {
    /// Enrol `key` (a hash-KES public key) with nothing reserved yet.
    pub fn new(key: Hash) -> Self {
        InMemoryMonotonicAnchor {
            key,
            high_water: Mutex::new(None),
            available: AtomicBool::new(true),
        }
    }

    /// Fault injection: while unavailable, every operation fails
    /// closed with [`AnchorError::Unavailable`] and records nothing.
    pub fn set_available(&self, available: bool) {
        self.available.store(available, Ordering::SeqCst);
    }

    fn state(
        &self,
        key: &Hash,
    ) -> Result<std::sync::MutexGuard<'_, Option<HighWater>>, AnchorError> {
        if !self.available.load(Ordering::SeqCst) {
            return Err(AnchorError::Unavailable);
        }
        if key != &self.key {
            return Err(AnchorError::WrongKey);
        }
        // A poisoned lock means a holder panicked mid-update: the mark
        // is in doubt, so fail closed.
        self.high_water.lock().map_err(|_| AnchorError::Unavailable)
    }
}

impl MonotonicAnchor for InMemoryMonotonicAnchor {
    fn high_water(&self, key: &Hash) -> Result<Option<HighWater>, AnchorError> {
        Ok(*self.state(key)?)
    }

    fn reserve(&self, key: &Hash, requested: HighWater) -> Result<(), AnchorError> {
        let mut state = self.state(key)?;
        if let Some(high_water) = *state {
            if requested <= high_water {
                return Err(AnchorError::NotAboveHighWater {
                    requested,
                    high_water,
                });
            }
        }
        *state = Some(requested);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier};

    fn at(period: u32, offset: u64) -> HighWater {
        HighWater { period, offset }
    }

    #[test]
    fn reserve_is_strictly_monotonic_and_key_bound() {
        let a = InMemoryMonotonicAnchor::new([1; 32]);
        assert_eq!(a.high_water(&[1; 32]), Ok(None));
        assert_eq!(a.high_water(&[2; 32]), Err(AnchorError::WrongKey));
        assert_eq!(a.reserve(&[2; 32], at(0, 0)), Err(AnchorError::WrongKey));
        a.reserve(&[1; 32], at(0, 5)).unwrap();
        // At, below, and in an earlier period: all refused.
        for bad in [at(0, 5), at(0, 4), at(0, 0)] {
            assert!(matches!(
                a.reserve(&[1; 32], bad),
                Err(AnchorError::NotAboveHighWater { .. })
            ));
        }
        a.reserve(&[1; 32], at(1, 0)).unwrap();
        assert!(a.reserve(&[1; 32], at(0, 999)).is_err());
        assert_eq!(a.high_water(&[1; 32]), Ok(Some(at(1, 0))));
    }

    #[test]
    fn unavailable_records_nothing() {
        let a = InMemoryMonotonicAnchor::new([1; 32]);
        a.reserve(&[1; 32], at(0, 5)).unwrap();
        a.set_available(false);
        assert_eq!(a.reserve(&[1; 32], at(0, 6)), Err(AnchorError::Unavailable));
        assert_eq!(a.high_water(&[1; 32]), Err(AnchorError::Unavailable));
        a.set_available(true);
        assert_eq!(a.high_water(&[1; 32]), Ok(Some(at(0, 5))));
        a.reserve(&[1; 32], at(0, 6)).unwrap();
    }

    #[test]
    fn concurrent_reservations_have_exactly_one_winner() {
        let a = Arc::new(InMemoryMonotonicAnchor::new([1; 32]));
        let barrier = Arc::new(Barrier::new(8));
        let wins: usize = std::thread::scope(|s| {
            let handles: Vec<_> = (0..8)
                .map(|_| {
                    let (a, b) = (a.clone(), barrier.clone());
                    s.spawn(move || {
                        b.wait();
                        a.reserve(&[1; 32], at(3, 7)).is_ok()
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap() as usize)
                .sum()
        });
        assert_eq!(wins, 1);
    }

    #[test]
    fn resume_state_follows_the_startup_rules() {
        let st = |period, last_signed| HashKesState {
            period,
            last_signed,
        };
        let (mp, spp) = (8, 100);
        // no mark: only a fresh key starts
        assert_eq!(resume_state(st(0, None), None, mp, spp), Ok(st(0, None)));
        assert!(matches!(
            resume_state(st(0, Some(0)), None, mp, spp),
            Err(ResumeError::UnanchoredHistory { .. })
        ));
        assert!(matches!(
            resume_state(st(1, None), None, mp, spp),
            Err(ResumeError::UnanchoredHistory { .. })
        ));
        // a mark the key cannot have
        assert_eq!(
            resume_state(st(0, None), Some(at(8, 0)), mp, spp),
            Err(ResumeError::OutsideKey(at(8, 0)))
        );
        assert_eq!(
            resume_state(st(0, None), Some(at(0, 100)), mp, spp),
            Err(ResumeError::OutsideKey(at(0, 100)))
        );
        // local ahead of the mark: refused
        for local in [st(3, Some(5)), st(4, None), st(3, Some(6))] {
            assert!(matches!(
                resume_state(local, Some(at(3, 4)), mp, spp),
                Err(ResumeError::LocalAhead { .. })
            ));
        }
        // equal: unchanged
        assert_eq!(
            resume_state(st(3, Some(4)), Some(at(3, 4)), mp, spp),
            Ok(st(3, Some(4)))
        );
        // mark ahead (image rollback): resume at the mark
        for local in [st(0, None), st(3, None), st(3, Some(2)), st(2, Some(99))] {
            assert_eq!(
                resume_state(local, Some(at(3, 4)), mp, spp),
                Ok(st(3, Some(4)))
            );
        }
    }
}
