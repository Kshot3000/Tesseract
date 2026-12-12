//! Issue #310: envelope encoders refuse fixed-width fields they cannot
//! carry, as the Peras and justification encoders already did. On the
//! base, seat 65,536 encoded byte-identically to seat 0 (and the strict
//! decoder accepted it as seat 0), and an oversized genesis reported
//! success with truncated counts that did not round-trip.

use tesseract::block::Registration;
use tesseract::genesis::{Genesis, GenesisPool};
use tesseract::hashkes::HashKesSignature;
use tesseract::params::Params;
use tesseract::peras::{PerasTelescopeCert, Point};
use tesseract::vote::{Committee, TelescopeCert, TelescopeParams, Vote};
use tesseract::wire;
use tesseract::wots::LEN;

fn cert(chain: Vec<u32>) -> TelescopeCert {
    TelescopeCert {
        start: 0,
        chain,
        votes: vec![Vote {
            seat: 0,
            sig: HashKesSignature {
                period: 0,
                offset: 0,
                pub_seed: [0; 16],
                wots: vec![[0; 16]; LEN],
                bottom_path: vec![],
                top_wots: vec![[0; 16]; LEN],
                top_path: vec![],
            },
        }],
    }
}

#[test]
fn telescope_seat_past_two_bytes_is_refused() {
    let c = Committee {
        keys: vec![[1; 32]],
        max_periods: 1,
        rounds_per_period: 1,
        scheme_id: 0,
    };
    let p = TelescopeParams {
        n_p: 1,
        n_f: 0,
        u: 1,
        starts: 1,
        threshold: u64::MAX,
    };
    assert_eq!(wire::encode_telescope(&cert(vec![65_536])), None);
    assert_eq!(wire::encode_telescope(&cert(vec![u32::MAX])), None);
    // The boundary and the ordinary form still encode, byte-identically
    // to the old layout, and the ordinary one still round-trips.
    assert!(wire::encode_telescope(&cert(vec![65_535])).is_some());
    let bytes = wire::encode_telescope(&cert(vec![0])).unwrap();
    assert_eq!(wire::decode_telescope(&bytes, &p, &c).unwrap().chain, [0]);
    // The Peras envelope routes through the same refusal.
    let envelope = |chain| PerasTelescopeCert {
        round: 1,
        point: Point {
            slot: 2,
            hash: [3; 32],
        },
        cert: cert(chain),
    };
    assert_eq!(
        wire::encode_peras_telescope_cert(&envelope(vec![65_536])),
        None
    );
    assert!(wire::encode_peras_telescope_cert(&envelope(vec![0])).is_some());
}

fn genesis(pools: Vec<GenesisPool>) -> Genesis {
    Genesis {
        params: Params::small(),
        nonce: [2; 32],
        pools,
    }
}

fn pool(i: u64) -> GenesisPool {
    let mut v = [0u8; 32];
    v[..8].copy_from_slice(&i.to_le_bytes());
    GenesisPool {
        cold_vk: v.to_vec(),
        stake: 1,
        registrations: vec![],
    }
}

#[test]
fn genesis_counts_past_their_width_are_refused() {
    // The 1-byte era count is no longer reachable through the public
    // constructor: the 255/256-entry schedules this fixture used to
    // build were one id repeated, and issue #386 refuses a redundant
    // entry at construction (tests/era_schedule_canonical.rs, which
    // also enumerates that no valid schedule passes three entries
    // under today's registry). The encoder's count check stays as
    // defense; pools and registrations are still public fields, so
    // their counts stay the encoder's refusal.

    assert!(genesis((0..65_535).map(pool).collect()).encode().is_some());
    assert_eq!(genesis((0..65_536).map(pool).collect()).encode(), None);

    let regs = |n: u64| {
        let mut p = pool(0);
        p.registrations = (0..n)
            .map(|epoch| Registration::Commitment {
                pool: [0; 32],
                epoch,
                commitment: [0; 32],
            })
            .collect();
        genesis(vec![p])
    };
    assert!(regs(65_535).encode().is_some());
    assert_eq!(regs(65_536).encode(), None);
}

#[test]
fn genesis_wrong_length_cold_key_is_refused() {
    for len in [0, 31, 33] {
        let mut p = pool(0);
        p.cold_vk = vec![7; len];
        assert_eq!(genesis(vec![p]).encode(), None, "cold_vk {len}");
    }
    // Ordinary genesis still round-trips through the strict decoder.
    let bytes = genesis(vec![pool(0), pool(1)]).encode().unwrap();
    assert_eq!(
        wire::decode_genesis(&bytes).unwrap().encode().unwrap(),
        bytes
    );
}
