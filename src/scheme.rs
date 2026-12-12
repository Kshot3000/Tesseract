//! Header scheme registry and the era schedule: crypto agility without
//! negotiation.
//!
//! Following the crypto-agility rule from Kyle's UMBRA project
//! (`Kshot3000/UMBRA`, docs/ARCHITECTURE_CRITIQUE.md §6):
//!
//! * Every header carries a one-byte **scheme id**, first in its signed bytes.
//! * Each id names one immutable combination of credentials. An existing id's
//!   meaning is never changed; a new combination gets a new id. An unknown id
//!   is rejected outright.
//! * The id a header must carry comes only from the chain's **era schedule**
//!   for that slot. It never comes from the header or a peer, so there's nothing
//!   to downgrade.

use crate::hash::{h, Hash};
use crate::kes::KesScheme;

/// Migration stage. See `docs/SPEC.md` §11.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Era {
    /// Classical credentials only (today's Cardano, modelled with Ed25519).
    Classical,
    /// Classical AND post-quantum credentials; both must verify.
    Hybrid,
    /// Post-quantum credentials only, after a checkpointed cutover.
    PqOnly,
}

impl Era {
    /// Position in the migration order. Explicit, so reordering the enum can't
    /// change it.
    pub fn rank(self) -> u8 {
        match self {
            Era::Classical => 0,
            Era::Hybrid => 1,
            Era::PqOnly => 2,
        }
    }
}

/// Signature scheme of the pool cold key that signs operational certificates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColdScheme {
    /// SLH-DSA-SHA2-128s (FIPS 205).
    SlhDsaSha2_128s,
}

/// What a scheme id requires of a header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SchemeDef {
    pub id: u8,
    pub era: Era,
    /// Cold-key scheme that must have signed the operational certificate.
    pub cold: ColdScheme,
    /// Ed25519 signature over the header required.
    pub classical: bool,
    /// Post-quantum KES signature required, of this construction.
    pub kes: Option<KesScheme>,
}

/// The registry. Append only: never edit or reuse an entry.
pub const REGISTRY: &[SchemeDef] = &[
    SchemeDef {
        id: 0x01,
        era: Era::Classical,
        cold: ColdScheme::SlhDsaSha2_128s,
        classical: true,
        kes: None,
    },
    SchemeDef {
        id: 0x02,
        era: Era::Hybrid,
        cold: ColdScheme::SlhDsaSha2_128s,
        classical: true,
        kes: Some(KesScheme::HashWots),
    },
    SchemeDef {
        id: 0x03,
        era: Era::PqOnly,
        cold: ColdScheme::SlhDsaSha2_128s,
        classical: false,
        kes: Some(KesScheme::HashWots),
    },
    SchemeDef {
        id: 0x04,
        era: Era::Hybrid,
        cold: ColdScheme::SlhDsaSha2_128s,
        classical: true,
        kes: Some(KesScheme::MlDsa44),
    },
    SchemeDef {
        id: 0x05,
        era: Era::PqOnly,
        cold: ColdScheme::SlhDsaSha2_128s,
        classical: false,
        kes: Some(KesScheme::MlDsa44),
    },
    SchemeDef {
        id: 0x06,
        era: Era::Hybrid,
        cold: ColdScheme::SlhDsaSha2_128s,
        classical: true,
        kes: Some(KesScheme::HashAnchored),
    },
    SchemeDef {
        id: 0x07,
        era: Era::PqOnly,
        cold: ColdScheme::SlhDsaSha2_128s,
        classical: false,
        kes: Some(KesScheme::HashAnchored),
    },
];

pub fn lookup(id: u8) -> Option<SchemeDef> {
    REGISTRY.iter().copied().find(|d| d.id == id)
}

/// The registered id for `era` with KES construction `kes`.
pub fn id_for(era: Era, kes: KesScheme) -> u8 {
    REGISTRY
        .iter()
        .find(|d| d.era == era && (d.kes.is_none() || d.kes == Some(kes)))
        .map(|d| d.id)
        .expect("registry covers every era and KES scheme")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScheduleError {
    Empty,
    DoesNotStartAtZero,
    NotStrictlyIncreasing,
    UnknownScheme(u8),
    /// An era follows a later one (e.g. PQ-only back to hybrid).
    EraGoesBackwards,
    /// Entries name different KES constructions (one key per pool for now).
    MixedKes,
    /// An entry repeats the scheme id already in force (issue #386).
    RedundantEntry,
}

/// Era schedule: `(first slot, scheme id)`, validated on construction. The
/// header scheme id every slot requires is a pure lookup here: nothing comes
/// from node-local configuration, and `hash()` commits to every id. An entry
/// that repeats the id already in force is refused (issue #386), whole and
/// never silently dropped: it would change no slot's scheme while changing
/// the hash, the checkpoint value bound to it and the genesis encoding, so
/// one schedule would have several identities — and a long enough redundant
/// schedule was accepted here and refused by the genesis encoder's 1-byte
/// era count. SPEC §11 makes an invalid schedule an error, and `entries()`
/// stays what the caller passed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EraSchedule(Vec<(u64, u8)>);

impl EraSchedule {
    pub fn new(entries: Vec<(u64, u8)>) -> Result<Self, ScheduleError> {
        let first = entries.first().ok_or(ScheduleError::Empty)?;
        if first.0 != 0 {
            return Err(ScheduleError::DoesNotStartAtZero);
        }
        let mut kes = None;
        for (i, &(slot, id)) in entries.iter().enumerate() {
            let def = lookup(id).ok_or(ScheduleError::UnknownScheme(id))?;
            if let Some(k) = def.kes {
                if kes.is_some_and(|prev| prev != k) {
                    return Err(ScheduleError::MixedKes);
                }
                kes = Some(k);
            }
            if i > 0 {
                let (prev_slot, prev_id) = entries[i - 1];
                if slot <= prev_slot {
                    return Err(ScheduleError::NotStrictlyIncreasing);
                }
                if id == prev_id {
                    return Err(ScheduleError::RedundantEntry);
                }
                if def.era.rank() < lookup(prev_id).unwrap().era.rank() {
                    return Err(ScheduleError::EraGoesBackwards);
                }
            }
        }
        Ok(EraSchedule(entries))
    }

    /// Build from eras, using KES construction `kes` for every era that has one.
    pub fn from_eras(eras: &[(u64, Era)], kes: KesScheme) -> Result<Self, ScheduleError> {
        Self::new(eras.iter().map(|&(s, e)| (s, id_for(e, kes))).collect())
    }

    /// The validated `(first slot, scheme id)` entries, in order.
    pub fn entries(&self) -> &[(u64, u8)] {
        &self.0
    }

    pub fn always(era: Era, kes: KesScheme) -> Self {
        Self::from_eras(&[(0, era)], kes).expect("single-era schedule is valid")
    }

    /// Same eras and slots, with KES construction `kes`.
    pub fn with_kes(&self, kes: KesScheme) -> Self {
        let eras: Vec<(u64, Era)> = self
            .0
            .iter()
            .map(|&(s, id)| (s, lookup(id).unwrap().era))
            .collect();
        Self::from_eras(&eras, kes).expect("remapping keeps a valid schedule valid")
    }

    pub fn id_at(&self, slot: u64) -> u8 {
        self.0
            .iter()
            .rev()
            .find(|(start, _)| *start <= slot)
            .map(|(_, id)| *id)
            .expect("validated schedule starts at slot 0")
    }

    pub fn era_at(&self, slot: u64) -> Era {
        lookup(self.id_at(slot)).unwrap().era
    }

    /// Every scheme id the schedule uses.
    pub fn ids(&self) -> impl Iterator<Item = u8> + '_ {
        self.0.iter().map(|(_, id)| *id)
    }

    /// The KES construction the schedule uses (hash WOTS+ if it has none).
    pub fn kes(&self) -> KesScheme {
        self.ids()
            .find_map(|id| lookup(id).unwrap().kes)
            .unwrap_or(KesScheme::HashWots)
    }

    /// First slot of the PQ-only era, if scheduled.
    pub fn cutover_slot(&self) -> Option<u64> {
        self.0
            .iter()
            .find(|(_, id)| lookup(*id).unwrap().era == Era::PqOnly)
            .map(|(s, _)| *s)
    }

    /// Commitment to the whole schedule (slots and scheme ids), bound into the
    /// cutover checkpoint so that nodes that disagree about any part of it,
    /// KES construction included, can't agree on the checkpoint.
    pub fn hash(&self) -> Hash {
        let mut b = Vec::new();
        for (s, id) in &self.0 {
            b.extend_from_slice(&s.to_le_bytes());
            b.push(*id);
        }
        h("tesseract/era-schedule", &[&b])
    }
}

/// Domain string that starts every header's signed bytes.
pub const HEADER_DOMAIN: &[u8] = b"tesseract-header-v1";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_ids_are_unique_and_complete() {
        for (i, a) in REGISTRY.iter().enumerate() {
            for b in &REGISTRY[i + 1..] {
                assert_ne!(a.id, b.id);
            }
        }
        for era in [Era::Classical, Era::Hybrid, Era::PqOnly] {
            for kes in [
                KesScheme::HashWots,
                KesScheme::MlDsa44,
                KesScheme::HashAnchored,
            ] {
                let d = lookup(id_for(era, kes)).unwrap();
                assert_eq!(d.era, era);
                assert_eq!(d.classical, era != Era::PqOnly);
                assert_eq!(d.kes.is_some(), era != Era::Classical);
            }
        }
        assert!(lookup(0x00).is_none() && lookup(0xff).is_none());
    }

    #[test]
    fn schedule_lookup() {
        let s = EraSchedule::from_eras(
            &[(0, Era::Classical), (100, Era::Hybrid), (500, Era::PqOnly)],
            KesScheme::HashWots,
        )
        .unwrap();
        assert_eq!(s.era_at(0), Era::Classical);
        assert_eq!(s.era_at(99), Era::Classical);
        assert_eq!(s.era_at(100), Era::Hybrid);
        assert_eq!(s.era_at(10_000), Era::PqOnly);
        assert_eq!(s.cutover_slot(), Some(500));
        assert_eq!(s.id_at(100), 0x02);
    }

    #[test]
    fn schedule_hash_commits_to_kes_choice() {
        let eras = [(0, Era::Classical), (100, Era::Hybrid), (500, Era::PqOnly)];
        let a = EraSchedule::from_eras(&eras, KesScheme::HashWots).unwrap();
        let b = EraSchedule::from_eras(&eras, KesScheme::MlDsa44).unwrap();
        assert_ne!(a.hash(), b.hash());
        assert_eq!(a.with_kes(KesScheme::MlDsa44), b);
    }

    #[test]
    fn invalid_schedules_are_rejected() {
        use ScheduleError::*;
        assert_eq!(EraSchedule::new(vec![]), Err(Empty));
        assert_eq!(EraSchedule::new(vec![(5, 0x01)]), Err(DoesNotStartAtZero));
        assert_eq!(
            EraSchedule::new(vec![(0, 0x01), (0, 0x02)]),
            Err(NotStrictlyIncreasing)
        );
        assert_eq!(
            EraSchedule::new(vec![(0, 0x01), (9, 0x77)]),
            Err(UnknownScheme(0x77))
        );
        assert_eq!(
            EraSchedule::new(vec![(0, 0x03), (9, 0x02)]),
            Err(EraGoesBackwards)
        );
        assert_eq!(EraSchedule::new(vec![(0, 0x02), (9, 0x05)]), Err(MixedKes));
        assert_eq!(
            EraSchedule::new(vec![(0, 0x01), (9, 0x01)]),
            Err(RedundantEntry)
        );
    }
}
