//! Genesis density rule: measured bootstrap scenarios (issue #174).
//!
//! Deterministic comparison of the online longest-chain rule
//! (`ChainStore::add`) against the bootstrap density rule
//! (`ChainStore::adopt_genesis`) on real forged headers and real ledger
//! states, under two independent leader schedules (ledger nonces
//! `[42; 32]` and `[7; 32]`). The recorded table lives in
//! `bench/results/genesis-density.md`; reproduce it with:
//!
//! ```text
//! cargo test --release --test genesis_density -- --nocapture --test-threads=1
//! ```
//!
//! Scope: selection among chains a node already holds. Not candidate-chain
//! discovery, not the bootstrapping protocol, not a security proof. The
//! online rule and all defaults are untouched (no `src/` changes).

use tesseract::block::Header;
use tesseract::chain::{Added, ChainStore};
use tesseract::forge::Forger;
use tesseract::hash::Hash;
use tesseract::ledger::Ledger;
use tesseract::params::Params;

const SEEDS: [[u8; 32]; 2] = [[42; 32], [7; 32]];

fn setup(n: usize, seed: [u8; 32]) -> (Ledger, Vec<Forger>) {
    let params = Params::small();
    let mut ledger = Ledger::new(params.clone(), seed);
    let mut pools: Vec<Forger> = (0..n)
        .map(|i| Forger::new(&[i as u8 + 50; 32], &params))
        .collect();
    for p in pools.iter_mut() {
        p.register(&mut ledger, 100).unwrap();
        p.commit(&mut ledger, 0, None).unwrap();
        p.commit(&mut ledger, 1, None).unwrap();
    }
    (ledger, pools)
}

/// Pool `i` forges at its first leader slot after `from`, on top of `state`.
fn forge_on(state: &Ledger, pools: &mut [Forger], i: usize, from: u64) -> Header {
    let mut view = state.clone();
    let s = (from..)
        .find(|&s| pools[i].check_leader(&mut view, s).is_some())
        .unwrap();
    pools[i].forge(&mut view, s, b"txs").unwrap()
}

/// After applying `h` to `state`.
fn after(state: &Ledger, h: &Header) -> Ledger {
    let mut s = state.clone();
    s.apply(h).unwrap();
    s
}

fn genesis_hash() -> Hash {
    [0; 32]
}

/// One observed bootstrap decision (see the Step-1 model in
/// bench/results/genesis-density.md for what each field means).
#[derive(Debug)]
struct Obs {
    scenario: &'static str,
    seed: u64,
    k: u64,
    /// Density window `s` handed to `genesis_prefers`/`adopt_genesis`.
    s: u64,
    /// Online rule's tip after the fixed arrival order.
    online_tip: String,
    online_h: u64,
    /// Blocks of the online tip's chain inside the window.
    dens_tip: u64,
    /// Blocks of the candidate's chain inside the window.
    dens_cand: u64,
    /// What `genesis_prefers` decides for the candidate.
    prefers: bool,
    /// What `adopt_genesis` did (true = tip moved).
    adopted: bool,
    /// Blocks a switch to the candidate would abandon (computed from the
    /// stored chains; `rollback_depth` is private).
    rollback: u64,
    final_tip: String,
    final_h: u64,
    verdict: &'static str,
}

fn add_all(store: &mut ChainStore, hs: &[&Header]) -> Vec<Added> {
    hs.iter().map(|h| store.add(h).unwrap()).collect()
}

/// Blocks a switch to a chain with the given ancestry would abandon.
fn rollback_of(store: &ChainStore, cand_anc: &[Hash]) -> u64 {
    let chain = store.chain();
    let common = chain
        .iter()
        .zip(cand_anc)
        .take_while(|(x, y)| x == y)
        .count();
    (chain.len() - common) as u64
}

fn tip_label(store: &ChainStore, named: &[(&str, &Header)]) -> String {
    let t = store.tip_hash();
    for (n, h) in named {
        if h.hash() == t {
            return (*n).to_string();
        }
    }
    "?".to_string()
}

/// Scenarios 1 + 2: shorter-but-denser A (3 blocks, consecutive early
/// slots) vs longer-sparse B (4 blocks, all forged after A's tip slot —
/// the long-range shape the Genesis rule exists to reject). Arrival:
/// B then A, so the online rule ends on B. Window s = a3's slot.
fn denser_vs_sparse(seed: [u8; 32], k: u64, scenario: &'static str, verdict: &'static str) -> Obs {
    let (genesis, mut pools) = setup(2, seed);
    let mut store = ChainStore::new(genesis.clone(), k);

    let a1 = forge_on(&genesis, &mut pools, 0, 0);
    let sa = after(&genesis, &a1);
    let a2 = forge_on(&sa, &mut pools, 0, a1.body.slot + 1);
    let a3 = forge_on(&after(&sa, &a2), &mut pools, 0, a2.body.slot + 1);

    let b1 = forge_on(&genesis, &mut pools, 1, a3.body.slot + 1);
    let sb = after(&genesis, &b1);
    let b2 = forge_on(&sb, &mut pools, 1, b1.body.slot + 1);
    let sb = after(&sb, &b2);
    let b3 = forge_on(&sb, &mut pools, 1, b2.body.slot + 1);
    let b4 = forge_on(&after(&sb, &b3), &mut pools, 1, b3.body.slot + 1);

    let added = add_all(&mut store, &[&b1, &b2, &b3, &b4, &a1, &a2, &a3]);
    assert!(
        added.iter().all(|a| !matches!(a, Added::TooDeep)),
        "B chain must be addable online at k >= 1"
    );

    let s = a3.body.slot;
    let named = [("A3", &a3), ("B4", &b4)];
    let online_tip = tip_label(&store, &named);
    let online_h = store.height();
    assert_eq!(
        online_tip, "B4",
        "online rule follows the longer sparse chain"
    );
    assert_eq!(online_h, 4);

    let dens_tip = store
        .density_after(&store.tip_hash(), &genesis_hash(), s)
        .unwrap();
    let dens_cand = store.density_after(&a3.hash(), &genesis_hash(), s).unwrap();
    let prefers = store.genesis_prefers(&a3.hash(), s);
    let rollback = rollback_of(&store, &[a1.hash(), a2.hash(), a3.hash()]);
    let adopted = store.adopt_genesis(&a3.hash(), s);
    let final_tip = tip_label(&store, &[("A3", &a3), ("B4", &b4)]);
    let final_h = store.height();

    assert_eq!(
        (dens_tip, dens_cand),
        (0, 3),
        "window holds A's blocks only"
    );
    assert!(prefers, "density rule prefers the dense chain");
    if k >= rollback {
        assert!(adopted);
        assert_eq!(final_tip, "A3");
        assert_eq!(final_h, 3);
    } else {
        assert!(!adopted, "adoption refuses a rollback deeper than k");
        assert_eq!(final_tip, "B4");
        assert_eq!(final_h, 4);
    }
    Obs {
        scenario,
        seed: seed[0] as u64,
        k,
        s,
        online_tip,
        online_h,
        dens_tip,
        dens_cand,
        prefers,
        adopted,
        rollback,
        final_tip,
        final_h,
        verdict,
    }
}

/// Scenarios 3 + 4: density tie falls back to length. A = a1, a2 early;
/// B = b1, b2 early + b3 forged only after the window closes, so in the
/// window both chains hold density 2 and length must decide. Window
/// s = max(a2.slot, b2.slot). One run uses arrival A-then-B with k = 0 (the
/// online rule cannot hold B, so the comparison is the only path to it);
/// the other runs arrival B-then-A with k = 10 (B is already the online tip,
/// so the reverse comparison must NOT prefer A).
fn density_tie(seed: [u8; 32]) -> Vec<Obs> {
    let mut out = Vec::new();
    for (k, a_first) in [(0, true), (10, false)] {
        let (genesis, mut pools) = setup(2, seed);
        let mut store = ChainStore::new(genesis.clone(), k);

        let a1 = forge_on(&genesis, &mut pools, 0, 0);
        let a2 = forge_on(&after(&genesis, &a1), &mut pools, 0, a1.body.slot + 1);
        let b1 = forge_on(&genesis, &mut pools, 1, 0);
        let sb = after(&genesis, &b1);
        let b2 = forge_on(&sb, &mut pools, 1, b1.body.slot + 1);
        let small = a2.body.slot.max(b2.body.slot);
        let b3 = forge_on(&after(&sb, &b2), &mut pools, 1, small + 1);

        if a_first {
            add_all(&mut store, &[&a1, &a2, &b1, &b2, &b3]);
        } else {
            add_all(&mut store, &[&b1, &b2, &b3, &a1, &a2]);
        }

        // The candidate is the chain the online rule did NOT end on.
        let (cand, cand_anc) = if a_first {
            (&b3, vec![b1.hash(), b2.hash(), b3.hash()])
        } else {
            (&a2, vec![a1.hash(), a2.hash()])
        };
        let online_tip = tip_label(&store, &[("A2", &a2), ("B3", &b3)]);
        let online_h = store.height();

        let dens_tip = store
            .density_after(&store.tip_hash(), &genesis_hash(), small)
            .unwrap();
        let dens_cand = store
            .density_after(&cand.hash(), &genesis_hash(), small)
            .unwrap();
        let prefers = store.genesis_prefers(&cand.hash(), small);
        let rollback = rollback_of(&store, &cand_anc);
        let adopted = store.adopt_genesis(&cand.hash(), small);
        let final_tip = tip_label(&store, &[("A2", &a2), ("B3", &b3)]);
        let final_h = store.height();

        assert_eq!(
            (dens_tip, dens_cand),
            (2, 2),
            "window holds both chains equally"
        );
        if a_first {
            // k = 0: online stuck on A2 (B3 too deep); density ties and
            // B is longer, so the comparison prefers B3, but adoption
            // refuses the 2-block rollback at k = 0.
            assert_eq!(online_tip, "A2");
            assert_eq!(online_h, 2);
            assert!(prefers, "density tie falls back to length: B3 is longer");
            assert!(!adopted, "adoption still refuses rollback > k");
            assert_eq!(final_tip, "A2");
        } else {
            // k = 10: online already on B3; A ties on density but is
            // shorter, so neither the comparison nor adoption switches.
            assert_eq!(online_tip, "B3");
            assert_eq!(online_h, 3);
            assert!(
                !prefers,
                "from the longer tip the shorter chain is not preferred"
            );
            assert!(!adopted);
            assert_eq!(final_tip, "B3");
        }
        out.push(Obs {
            scenario: if a_first {
                "tie-length-k0"
            } else {
                "tie-length-k10"
            },
            seed: seed[0] as u64,
            k,
            s: small,
            online_tip,
            online_h,
            dens_tip,
            dens_cand,
            prefers,
            adopted,
            rollback,
            final_tip,
            final_h,
            verdict: if a_first {
                "tie -> length prefers longer; k refuses"
            } else {
                "tie -> length keeps longer"
            },
        });
    }
    out
}

/// Scenario 5: full tie (same length, same window density) keeps the
/// current chain, in both arrival orders.
fn full_tie(seed: [u8; 32]) -> Vec<Obs> {
    let mut out = Vec::new();
    for a_first in [true, false] {
        let (genesis, mut pools) = setup(2, seed);
        let mut store = ChainStore::new(genesis.clone(), 10);

        let a1 = forge_on(&genesis, &mut pools, 0, 0);
        let a2 = forge_on(&after(&genesis, &a1), &mut pools, 0, a1.body.slot + 1);
        let b1 = forge_on(&genesis, &mut pools, 1, 0);
        let b2 = forge_on(&after(&genesis, &b1), &mut pools, 1, b1.body.slot + 1);
        let s = a2.body.slot.max(b2.body.slot);

        if a_first {
            add_all(&mut store, &[&a1, &a2, &b1, &b2]);
        } else {
            add_all(&mut store, &[&b1, &b2, &a1, &a2]);
        }
        let online_tip = tip_label(&store, &[("A2", &a2), ("B2", &b2)]);
        let online_h = store.height();
        let (cand, cand_anc) = if a_first {
            (&b2, vec![b1.hash(), b2.hash()])
        } else {
            (&a2, vec![a1.hash(), a2.hash()])
        };
        let dens_tip = store
            .density_after(&store.tip_hash(), &genesis_hash(), s)
            .unwrap();
        let dens_cand = store
            .density_after(&cand.hash(), &genesis_hash(), s)
            .unwrap();
        let prefers = store.genesis_prefers(&cand.hash(), s);
        let rollback = rollback_of(&store, &cand_anc);
        let adopted = store.adopt_genesis(&cand.hash(), s);
        let final_tip = tip_label(&store, &[("A2", &a2), ("B2", &b2)]);

        assert_eq!((dens_tip, dens_cand), (2, 2), "equal density");
        assert!(!prefers, "full tie keeps the current chain");
        assert!(!adopted);
        assert_eq!(final_tip, online_tip);
        out.push(Obs {
            scenario: if a_first {
                "full-tie-a-first"
            } else {
                "full-tie-b-first"
            },
            seed: seed[0] as u64,
            k: 10,
            s,
            online_tip: online_tip.clone(),
            online_h,
            dens_tip,
            dens_cand,
            prefers,
            adopted,
            rollback,
            final_tip,
            final_h: store.height(),
            verdict: "full tie keeps current",
        });
    }
    out
}

/// Scenarios 6 + 7: the rollback boundary of adoption. A = a1 (dense,
/// window s = a1's slot); B = b1, b2 forged after a1's slot (density 0 in
/// the window), so the density rule always prefers a1. With k = 2 the
/// 2-block rollback equals k and adoption succeeds (the bootstrap can end
/// on a shorter tip); with k = 1 it is one deeper than k and adoption
/// refuses. Arrival: A, B, B.
fn rollback_boundary(seed: [u8; 32], k: u64) -> Obs {
    let (genesis, mut pools) = setup(2, seed);
    let mut store = ChainStore::new(genesis.clone(), k);

    let a1 = forge_on(&genesis, &mut pools, 0, 0);
    let b1 = forge_on(&genesis, &mut pools, 1, a1.body.slot + 1);
    let b2 = forge_on(&after(&genesis, &b1), &mut pools, 1, b1.body.slot + 1);

    add_all(&mut store, &[&a1, &b1, &b2]);
    let s = a1.body.slot;
    let online_h = store.height();
    let online_tip = tip_label(&store, &[("A1", &a1), ("B2", &b2)]);
    assert_eq!(online_tip, "B2", "online rule ends on the longer B chain");
    let dens_tip = store
        .density_after(&store.tip_hash(), &genesis_hash(), s)
        .unwrap();
    let dens_cand = store.density_after(&a1.hash(), &genesis_hash(), s).unwrap();
    let prefers = store.genesis_prefers(&a1.hash(), s);
    let rollback = rollback_of(&store, &[a1.hash()]);
    let adopted = store.adopt_genesis(&a1.hash(), s);
    let final_tip = tip_label(&store, &[("A1", &a1), ("B2", &b2)]);

    assert_eq!(online_h, 2, "online tip is the 2-block B chain");
    assert_eq!(
        tip_label(&store, &[("A1", &a1), ("B2", &b2)]),
        if k >= 2 { "A1" } else { "B2" }
    );
    assert_eq!((dens_tip, dens_cand), (0, 1));
    assert!(prefers);
    assert_eq!(rollback, 2);
    if k >= 2 {
        assert!(adopted, "rollback == k is allowed");
        assert_eq!(final_tip, "A1");
    } else {
        assert!(!adopted, "rollback == k + 1 is refused");
        assert_eq!(final_tip, "B2");
    }
    Obs {
        scenario: if k >= 2 {
            "boundary-rollback-eq-k"
        } else {
            "refusal-rollback-gt-k"
        },
        seed: seed[0] as u64,
        k,
        s,
        online_tip,
        online_h,
        dens_tip,
        dens_cand,
        prefers,
        adopted,
        rollback,
        final_tip,
        final_h: store.height(),
        verdict: if k >= 2 {
            "rollback == k adopted (shorter tip)"
        } else {
            "rollback > k refused"
        },
    }
}

/// Scenario 8: honest agreement. A = a1..a3 dense AND longest; B = b1, b2
/// forged after a3 (shorter and late). Arrival: B then A. The online rule
/// ends on A3. The candidate is B2, so the density comparison actually
/// runs (3 vs 0) and must keep A3; the candidate == tip no-op is asserted
/// separately, not used as the agreement evidence.
fn honest_agreement(seed: [u8; 32]) -> Obs {
    let (genesis, mut pools) = setup(2, seed);
    let mut store = ChainStore::new(genesis.clone(), 10);

    let a1 = forge_on(&genesis, &mut pools, 0, 0);
    let sa = after(&genesis, &a1);
    let a2 = forge_on(&sa, &mut pools, 0, a1.body.slot + 1);
    let a3 = forge_on(&after(&sa, &a2), &mut pools, 0, a2.body.slot + 1);
    let b1 = forge_on(&genesis, &mut pools, 1, a3.body.slot + 1);
    let b2 = forge_on(&after(&genesis, &b1), &mut pools, 1, b1.body.slot + 1);

    add_all(&mut store, &[&b1, &b2, &a1, &a2, &a3]);
    let s = a3.body.slot;
    let online_tip = tip_label(&store, &[("A3", &a3), ("B2", &b2)]);
    let online_h = store.height();
    assert_eq!(online_tip, "A3", "honest dense chain is also the longest");
    assert_eq!(online_h, 3);

    let dens_tip = store
        .density_after(&store.tip_hash(), &genesis_hash(), s)
        .unwrap();
    let dens_cand = store.density_after(&b2.hash(), &genesis_hash(), s).unwrap();
    let prefers = store.genesis_prefers(&b2.hash(), s);
    let rollback = rollback_of(&store, &[b1.hash(), b2.hash()]);
    assert!(
        !store.genesis_prefers(&a3.hash(), s),
        "candidate == tip is a no-op"
    );
    let adopted = store.adopt_genesis(&b2.hash(), s);
    let final_tip = tip_label(&store, &[("A3", &a3), ("B2", &b2)]);

    assert_eq!(
        (dens_tip, dens_cand),
        (3, 0),
        "online tip is also the dense chain"
    );
    assert!(
        !prefers,
        "density rule does not prefer the sparse candidate"
    );
    assert!(!adopted, "sparse candidate is not adopted");
    assert_eq!(final_tip, "A3");
    Obs {
        scenario: "honest-agreement",
        seed: seed[0] as u64,
        k: 10,
        s,
        online_tip,
        online_h,
        dens_tip,
        dens_cand,
        prefers,
        adopted,
        rollback,
        final_tip,
        final_h: store.height(),
        verdict: "online and density agree",
    }
}

fn all_rows(seed: [u8; 32]) -> Vec<Obs> {
    let mut rows = vec![
        denser_vs_sparse(seed, 10, "denser-vs-sparse-k10", "denser-shorter adopted"),
        denser_vs_sparse(
            seed,
            1,
            "denser-vs-sparse-k1",
            "denser preferred, k refuses",
        ),
        honest_agreement(seed),
    ];
    rows.extend(density_tie(seed));
    rows.extend(full_tie(seed));
    rows.push(rollback_boundary(seed, 2));
    rows.push(rollback_boundary(seed, 1));
    rows
}

#[test]
fn genesis_density_bootstrap_scenarios() {
    let mut rows = Vec::new();
    for &seed in &SEEDS {
        rows.extend(all_rows(seed));
    }

    // Cross-seed consistency: the qualitative decision (online tip,
    // preference, adoption, final tip) must be identical under both
    // leader schedules; only slots/windows differ.
    let mut by_scenario: std::collections::BTreeMap<&str, Vec<&Obs>> = Default::default();
    for r in &rows {
        by_scenario.entry(r.scenario).or_default().push(r);
    }
    for (name, group) in &by_scenario {
        let first = group[0];
        for r in &group[1..] {
            assert_eq!(
                (&r.online_tip, r.prefers, r.adopted, &r.final_tip, r.verdict),
                (
                    &first.online_tip,
                    first.prefers,
                    first.adopted,
                    &first.final_tip,
                    first.verdict
                ),
                "scenario {name} diverges across seeds"
            );
        }
    }

    // Frozen predictions (bench/results/genesis-density.md Step 1),
    // checked per row.
    let expect = |name: &str, k: u64| -> Vec<&Obs> {
        let got: Vec<&Obs> = rows
            .iter()
            .filter(|r| r.scenario == name && r.k == k)
            .collect();
        assert_eq!(got.len(), SEEDS.len(), "rows for {name} k={k}");
        got
    };
    for r in expect("denser-vs-sparse-k10", 10) {
        assert_eq!(
            (
                r.online_tip.as_str(),
                r.online_h,
                r.dens_tip,
                r.dens_cand,
                r.prefers,
                r.adopted,
                r.rollback,
                r.final_tip.as_str(),
                r.final_h
            ),
            ("B4", 4, 0, 3, true, true, 4, "A3", 3)
        );
    }
    for r in expect("denser-vs-sparse-k1", 1) {
        assert_eq!(
            (
                r.online_tip.as_str(),
                r.online_h,
                r.dens_tip,
                r.dens_cand,
                r.prefers,
                r.adopted,
                r.rollback,
                r.final_tip.as_str(),
                r.final_h
            ),
            ("B4", 4, 0, 3, true, false, 4, "B4", 4)
        );
    }
    for r in expect("tie-length-k0", 0) {
        assert_eq!(
            (
                r.online_tip.as_str(),
                r.online_h,
                r.dens_tip,
                r.dens_cand,
                r.prefers,
                r.adopted,
                r.rollback,
                r.final_tip.as_str()
            ),
            ("A2", 2, 2, 2, true, false, 2, "A2")
        );
    }
    for r in expect("tie-length-k10", 10) {
        assert_eq!(
            (
                r.online_tip.as_str(),
                r.online_h,
                r.dens_tip,
                r.dens_cand,
                r.prefers,
                r.adopted,
                r.rollback,
                r.final_tip.as_str()
            ),
            ("B3", 3, 2, 2, false, false, 3, "B3")
        );
    }
    for r in expect("full-tie-a-first", 10) {
        assert_eq!(
            (
                r.online_tip.as_str(),
                r.dens_tip,
                r.dens_cand,
                r.prefers,
                r.adopted,
                r.final_tip.as_str()
            ),
            ("A2", 2, 2, false, false, "A2")
        );
    }
    for r in expect("full-tie-b-first", 10) {
        assert_eq!(
            (
                r.online_tip.as_str(),
                r.dens_tip,
                r.dens_cand,
                r.prefers,
                r.adopted,
                r.final_tip.as_str()
            ),
            ("B2", 2, 2, false, false, "B2")
        );
    }
    for r in expect("boundary-rollback-eq-k", 2) {
        assert_eq!(
            (
                r.dens_tip,
                r.dens_cand,
                r.prefers,
                r.adopted,
                r.rollback,
                r.final_tip.as_str()
            ),
            (0, 1, true, true, 2, "A1")
        );
    }
    for r in expect("refusal-rollback-gt-k", 1) {
        assert_eq!(
            (
                r.dens_tip,
                r.dens_cand,
                r.prefers,
                r.adopted,
                r.rollback,
                r.final_tip.as_str()
            ),
            (0, 1, true, false, 2, "B2")
        );
    }
    for r in expect("honest-agreement", 10) {
        assert_eq!(
            (
                r.online_tip.as_str(),
                r.dens_tip,
                r.dens_cand,
                r.prefers,
                r.adopted,
                r.final_tip.as_str()
            ),
            ("A3", 3, 0, false, false, "A3")
        );
    }

    // Recorded table (paste-verbatim source for bench/results/genesis-density.md).
    println!();
    println!("| seed | scenario | k | s | online tip | h | dens tip | dens cand | prefers | adopted | rollback | final tip | h | verdict |");
    println!("|------|----------|---|---|-----------|---|----------|-----------|---------|---------|----------|-----------|---|---------|");
    for r in &rows {
        println!(
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            r.seed,
            r.scenario,
            r.k,
            r.s,
            r.online_tip,
            r.online_h,
            r.dens_tip,
            r.dens_cand,
            r.prefers,
            r.adopted,
            r.rollback,
            r.final_tip,
            r.final_h,
            r.verdict
        );
    }
    println!();
}
