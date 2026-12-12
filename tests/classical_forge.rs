//! Issue #323: SPEC rule 8 applies the KES start/lifetime restriction
//! only to hybrid and PQ-only schemes, and the ledger checks a KES
//! period only when a KES signature is present. `Forger::forge` used
//! to compute the period and evolve the KES key before looking up the
//! scheduled scheme, so an honest pool could not produce a valid
//! classical-only header when the unused KES key was past its
//! lifetime, before its start period, or already evolved past the
//! slot. Liveness only: no invalid header was ever accepted.

use tesseract::forge::Forger;
use tesseract::ledger::Ledger;
use tesseract::params::{Era, EraSchedule, KesScheme, Params};

const S: u64 = 2_400; // slots per epoch in Params::small()
const P: u64 = 300; // slots per KES period in Params::small()

fn setup(era: Era, max_kes_periods: u32) -> (Ledger, Forger) {
    let mut params = Params::small().with_eras(EraSchedule::always(era, KesScheme::HashWots));
    params.max_kes_periods = max_kes_periods;
    let mut ledger = Ledger::new(params.clone(), [3; 32]);
    let mut pool = Forger::new(&[77; 32], &params);
    pool.register(&mut ledger, 100).unwrap();
    pool.commit(&mut ledger, 0, None).unwrap();
    (ledger, pool)
}

fn leader_in(ledger: &mut Ledger, pool: &Forger, from: u64, to: u64) -> u64 {
    (from..to)
        .find(|&s| pool.check_leader(ledger, s).is_some())
        .expect("a single pool leads some slot in the range")
}

#[test]
fn classical_header_past_the_unused_kes_lifetime() {
    let (mut ledger, mut pool) = setup(Era::Classical, 1);
    let slot = leader_in(&mut ledger, &pool, P, S);
    let header = pool
        .forge(&mut ledger, slot, b"txs")
        .expect("a classical header needs no KES key");
    assert_eq!(header.body.scheme_id, 0x01);
    assert!(header.kes_sig.is_none() && header.classical_sig.is_some());
    ledger.apply(&header).unwrap();
}

#[test]
fn classical_header_before_the_kes_start_period() {
    let (mut ledger, mut pool) = setup(Era::Classical, 64);
    pool.rotate_kes(&mut ledger, &[78; 32], 2, None).unwrap();
    let slot = leader_in(&mut ledger, &pool, 0, 2 * P);
    let header = pool
        .forge(&mut ledger, slot, b"txs")
        .expect("a classical header precedes no KES start");
    assert!(header.kes_sig.is_none());
    ledger.apply(&header).unwrap();
}

#[test]
fn classical_forging_does_not_evolve_the_kes_key() {
    let (mut ledger, mut pool) = setup(Era::Classical, 64);
    let later = leader_in(&mut ledger, &pool, 4 * P, S);
    let earlier = leader_in(&mut ledger, &pool, 0, P);
    // A later classical slot against one view must not spend the KES
    // key's forward-only evolution for an earlier slot on another.
    let mut other = ledger.clone();
    pool.forge(&mut other, later, b"txs").unwrap();
    let header = pool
        .forge(&mut ledger, earlier, b"txs")
        .expect("classical forging leaves the KES key where it was");
    ledger.apply(&header).unwrap();
}

#[test]
fn pq_only_header_past_the_kes_lifetime_is_still_refused() {
    let (mut ledger, mut pool) = setup(Era::PqOnly, 1);
    let slot = leader_in(&mut ledger, &pool, P, S);
    assert!(pool.forge(&mut ledger, slot, b"txs").is_none());
}

#[test]
fn preverify_caches_a_classical_header_past_the_kes_lifetime() {
    // A forger whose own key is long-lived, on a ledger whose KES
    // lifetime is one period: the header is valid classical, and the
    // parallel pre-check must not demand an in-range KES period for it.
    let mut params =
        Params::small().with_eras(EraSchedule::always(Era::Classical, KesScheme::HashWots));
    let mut pool = Forger::new(&[77; 32], &params);
    params.max_kes_periods = 1;
    let mut ledger = Ledger::new(params, [3; 32]);
    pool.register(&mut ledger, 100).unwrap();
    pool.commit(&mut ledger, 0, None).unwrap();
    let slot = leader_in(&mut ledger, &pool, P, S);
    let header = pool.forge(&mut ledger, slot, b"txs").unwrap();
    let cache = ledger.preverify(&[&header], 2);
    assert_eq!(ledger.apply_with(&header, &cache), Ok(true));
}
