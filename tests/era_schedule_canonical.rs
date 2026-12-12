//! Issue #386: an era schedule has one spelling. `EraSchedule::new`
//! used to accept a consecutive repeat of the same scheme id, so
//! `[(0, 0x01), (500, 0x02), (900, 0x03)]` and the same schedule with
//! redundant `(100, 0x01)` / `(700, 0x02)` entries answered `id_at`
//! identically at every slot while their schedule hashes, checkpoint
//! values and genesis encodings all differed — and a 256-entry
//! redundant schedule was accepted by the constructor and refused by
//! its own encoder (#310). Refused whole at construction now, never
//! silently deduped: SPEC §11 makes an invalid schedule an error, and
//! `entries()` must stay what the caller passed.

use tesseract::genesis::Genesis;
use tesseract::kes::KesScheme;
use tesseract::ledger::checkpoint_value;
use tesseract::params::Params;
use tesseract::scheme::{Era, EraSchedule, ScheduleError, REGISTRY};
use tesseract::wire::{self, WireError};

fn genesis(schedule: EraSchedule) -> Genesis {
    let mut params = Params::small();
    params.era_schedule = schedule;
    Genesis {
        params,
        nonce: [2; 32],
        pools: vec![],
    }
}

#[test]
fn consecutive_duplicate_ids_are_refused() {
    use ScheduleError::RedundantEntry;
    // A repeat in each era, at the start, in the middle and at the end.
    for entries in [
        vec![(0, 0x01), (100, 0x01)],
        vec![(0, 0x01), (100, 0x01), (500, 0x02), (900, 0x03)],
        vec![(0, 0x01), (500, 0x02), (700, 0x02), (900, 0x03)],
        vec![(0, 0x01), (500, 0x02), (900, 0x03), (1_000, 0x03)],
        vec![(0, 0x03), (1, 0x03)],
        vec![(0, 0x04), (10, 0x04), (20, 0x05)],
        vec![(0, 0x06), (10, 0x07), (20, 0x07)],
    ] {
        assert_eq!(
            EraSchedule::new(entries.clone()),
            Err(RedundantEntry),
            "{entries:?}"
        );
    }
    // The era-spelled constructor routes through the same check.
    assert_eq!(
        EraSchedule::from_eras(
            &[
                (0, Era::Classical),
                (100, Era::Classical),
                (500, Era::PqOnly)
            ],
            KesScheme::HashWots,
        ),
        Err(RedundantEntry)
    );
    // The schedules the #310 fixture built are the constructor's
    // refusal now, at and past the genesis 1-byte era count alike.
    for n in [2u64, 255, 256, 1_000] {
        assert_eq!(
            EraSchedule::new((0..n).map(|i| (i, 0x03)).collect()),
            Err(RedundantEntry),
            "n {n}"
        );
    }
    // Order of the older checks is unchanged: a repeat at the same
    // slot is still the slot error, an unknown id still unknown.
    assert_eq!(
        EraSchedule::new(vec![(0, 0x01), (0, 0x01)]),
        Err(ScheduleError::NotStrictlyIncreasing)
    );
    assert_eq!(
        EraSchedule::new(vec![(0, 0x01), (9, 0x77)]),
        Err(ScheduleError::UnknownScheme(0x77))
    );
}

#[test]
fn non_consecutive_repeats_stay_refused_as_before() {
    // No id can return later either, and for the reasons it never
    // could: eras never go backwards, and one KES construction serves
    // the whole schedule. Pinned so the new check is not read as
    // opening a non-consecutive spelling.
    assert_eq!(
        EraSchedule::new(vec![(0, 0x01), (10, 0x02), (20, 0x01)]),
        Err(ScheduleError::EraGoesBackwards)
    );
    assert_eq!(
        EraSchedule::new(vec![(0, 0x02), (10, 0x03), (20, 0x02)]),
        Err(ScheduleError::EraGoesBackwards)
    );
    assert_eq!(
        EraSchedule::new(vec![(0, 0x01), (10, 0x02), (20, 0x04)]),
        Err(ScheduleError::MixedKes)
    );
    assert_eq!(
        EraSchedule::new(vec![(0, 0x02), (10, 0x04)]),
        Err(ScheduleError::MixedKes)
    );
}

#[test]
fn valid_schedules_keep_their_identity() {
    // The plain schedule from the failing-first probe keeps the exact
    // hash, checkpoint value and genesis length it had on the base:
    // only the redundant spelling goes away.
    let plain = EraSchedule::new(vec![(0, 0x01), (500, 0x02), (900, 0x03)]).unwrap();
    assert_eq!(
        plain.hash(),
        [
            0x04, 0xa2, 0xb6, 0x5b, 0x45, 0x15, 0xa2, 0x05, 0x0a, 0xa7, 0x53, 0x47, 0xa5, 0xb4,
            0xe7, 0x0a, 0xd3, 0xdd, 0x76, 0xec, 0x95, 0x9d, 0x43, 0x43, 0xf8, 0xd4, 0x3f, 0x0f,
            0x8a, 0x80, 0x8c, 0xd7,
        ]
    );
    assert_eq!(
        checkpoint_value(&[7; 32], &plain),
        [
            0xd9, 0xc0, 0xbb, 0x1b, 0xea, 0x43, 0x89, 0x09, 0xb2, 0xe0, 0x6a, 0x7c, 0xe4, 0x2c,
            0xe4, 0x71, 0xea, 0x5f, 0x21, 0x00, 0x1e, 0xb5, 0x0b, 0x7d, 0xfc, 0xa8, 0x98, 0x53,
            0x82, 0x1d, 0x94, 0x4f,
        ]
    );
    let bytes = genesis(plain).encode().unwrap();
    assert_eq!(bytes.len(), 136);
    assert_eq!(
        wire::decode_genesis(&bytes).unwrap().encode().unwrap(),
        bytes
    );

    // Every KES construction's full migration still builds, remaps
    // and round-trips.
    for kes in [
        KesScheme::HashWots,
        KesScheme::MlDsa44,
        KesScheme::HashAnchored,
    ] {
        let s = EraSchedule::from_eras(
            &[(0, Era::Classical), (100, Era::Hybrid), (500, Era::PqOnly)],
            kes,
        )
        .unwrap();
        assert_eq!(s.entries().len(), 3);
        assert_eq!(s.with_kes(kes), s);
        let bytes = genesis(s).encode().unwrap();
        assert_eq!(
            wire::decode_genesis(&bytes).unwrap().encode().unwrap(),
            bytes
        );
    }
    for era in [Era::Classical, Era::Hybrid, Era::PqOnly] {
        assert_eq!(
            EraSchedule::always(era, KesScheme::HashWots)
                .entries()
                .len(),
            1
        );
    }
}

#[test]
fn no_valid_schedule_reaches_the_era_count() {
    // With today's registry a valid schedule has at most three
    // entries — one classical id, then the hybrid and PQ-only ids of
    // the one KES construction — so the genesis 1-byte era count
    // cannot be reached through the constructor. Enumerated over
    // every four-id sequence, not sampled; a registry that grows a
    // fourth reachable entry must revisit this test and the count.
    let ids: Vec<u8> = REGISTRY.iter().map(|d| d.id).collect();
    let mut three = 0;
    for &a in &ids {
        for &b in &ids {
            for &c in &ids {
                if EraSchedule::new(vec![(0, a), (10, b), (20, c)]).is_ok() {
                    three += 1;
                }
                for &d in &ids {
                    assert!(
                        EraSchedule::new(vec![(0, a), (10, b), (20, c), (30, d)]).is_err(),
                        "{a:#x} {b:#x} {c:#x} {d:#x}"
                    );
                }
            }
        }
    }
    assert!(three > 0, "three-entry schedules exist");
}

#[test]
fn decoder_refuses_a_redundant_genesis() {
    // Hand-assembled bytes, since the constructor will no longer make
    // the value: the WASM light client reaches the schedule only
    // through this decoder, so this is its refusal too.
    let plain = EraSchedule::new(vec![(0, 0x01), (500, 0x02), (900, 0x03)]).unwrap();
    let bytes = genesis(plain).encode().unwrap();
    // Magic 4 + version 1 + four u64 + one u32 + four u64 = 73, then
    // the 1-byte era count and 9 bytes per entry.
    assert_eq!(bytes[73], 3);
    let mut redundant = bytes[..73].to_vec();
    redundant.push(4);
    redundant.extend_from_slice(&bytes[74..74 + 9]); // (0, 0x01)
    redundant.extend_from_slice(&100u64.to_le_bytes());
    redundant.push(0x01);
    redundant.extend_from_slice(&bytes[74 + 9..]);
    assert_eq!(
        wire::decode_genesis(&redundant).err(),
        Some(WireError::OutOfRange("era schedule"))
    );
    // The unmodified genesis still decodes.
    assert!(wire::decode_genesis(&bytes).is_ok());
}
