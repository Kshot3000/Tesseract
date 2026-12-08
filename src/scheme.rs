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

/// What a scheme id requires of a header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SchemeDef {
    pub id: u8,
    pub era: Era,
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
        classical: true,
        kes: None,
    },
    SchemeDef {
        id: 0x02,
        era: Era::Hybrid,
        classical: true,
        kes: Some(KesScheme::HashWots),
    },
    SchemeDef {
        id: 0x03,
        era: Era::PqOnly,
        classical: false,
        kes: Some(KesScheme::HashWots),
    },
    SchemeDef {
        id: 0x04,
        era: Era::Hybrid,
        classical: true,
        kes: Some(KesScheme::MlDsa44),
    },
    SchemeDef {
        id: 0x05,
        era: Era::PqOnly,
        classical: false,
        kes: Some(KesScheme::MlDsa44),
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

/// Era schedule: `(first slot, era)`, sorted by slot, starting at slot 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EraSchedule(pub Vec<(u64, Era)>);

impl EraSchedule {
    pub fn always(era: Era) -> Self {
        EraSchedule(vec![(0, era)])
    }

    pub fn era_at(&self, slot: u64) -> Era {
        self.0
            .iter()
            .rev()
            .find(|(start, _)| *start <= slot)
            .map(|(_, e)| *e)
            .expect("schedule starts at slot 0")
    }

    /// First slot of the PQ-only era, if scheduled.
    pub fn cutover_slot(&self) -> Option<u64> {
        self.0
            .iter()
            .find(|(_, e)| *e == Era::PqOnly)
            .map(|(s, _)| *s)
    }

    /// Commitment to the whole schedule, bound into the cutover checkpoint so
    /// that nodes that disagree about the schedule can't agree on the checkpoint.
    pub fn hash(&self) -> Hash {
        let mut b = Vec::new();
        for (s, e) in &self.0 {
            b.extend_from_slice(&s.to_le_bytes());
            b.push(*e as u8);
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
            for kes in [KesScheme::HashWots, KesScheme::MlDsa44] {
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
        let s = EraSchedule(vec![
            (0, Era::Classical),
            (100, Era::Hybrid),
            (500, Era::PqOnly),
        ]);
        assert_eq!(s.era_at(0), Era::Classical);
        assert_eq!(s.era_at(99), Era::Classical);
        assert_eq!(s.era_at(100), Era::Hybrid);
        assert_eq!(s.era_at(10_000), Era::PqOnly);
        assert_eq!(s.cutover_slot(), Some(500));
    }
}
