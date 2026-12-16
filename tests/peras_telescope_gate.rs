//! Issue #410: the Peras Telescope provers take the committee and
//! params, so they must refuse the committee/params predicates their
//! own verifiers deterministically refuse on — malformed weights,
//! unequal weights, and `n_p` past the seat count — instead of doing
//! the search and emitting a certificate that can never verify under
//! the exact committee and params handed to the prover. The primary
//! case is honest state: an unequal-weight committee is legitimate
//! Peras (plain certificates are stake-weighted, `cast_vote` accepts
//! it), so honest votes proved `Some` and verified `BadTelescope`.
//! Vote validity stays the caller's duty; this pins only the gate.

use tesseract::hashkes::HashKesSecret;
use tesseract::peras::{cast_vote, PerasCommittee, PerasError, PerasTelescopeCert, Point};
use tesseract::profile::demo_chain;
use tesseract::vote::{anchor_for, AnchorBook, Committee, ShortVote, TelescopeParams, Vote};

const POINT: Point = Point {
    slot: 4200,
    hash: [5; 32],
};
const ROUND: u64 = 1;

fn params(n_p: usize) -> TelescopeParams {
    // One-seat chain, permissive filter, many starts: the search is
    // not the thing measured.
    TelescopeParams {
        n_p,
        n_f: 0,
        u: 1,
        starts: 256,
        threshold: u64::MAX,
    }
}

/// Two seats, honest votes cast through `cast_vote` under the unequal
/// committee itself, anchors registered. The closure reweights the
/// same seats, so the votes stay valid under every committee below.
fn fixture() -> (
    impl Fn(Vec<u64>) -> PerasCommittee,
    AnchorBook,
    Vec<Vote>,
    Vec<ShortVote>,
) {
    let chain = demo_chain("cardano");
    let mut keys: Vec<HashKesSecret> = (0..2)
        .map(|i| HashKesSecret::generate(&[i as u8 + 1; 32], 2, 8))
        .collect();
    let committee = Committee {
        keys: keys.iter().map(|k| k.public_key()).collect(),
        max_periods: 2,
        rounds_per_period: 8,
        scheme_id: 3,
    };
    let mk = move |weights: Vec<u64>| PerasCommittee {
        chain,
        committee: committee.clone(),
        weights,
    };
    let unequal = mk(vec![1, 2]);
    let mut book = AnchorBook::default();
    for (i, k) in keys.iter_mut().enumerate() {
        let a = anchor_for(k, &unequal.committee, ROUND).unwrap();
        book.register(&unequal.committee, i as u32, a).unwrap();
    }
    let votes: Vec<Vote> = (0..2)
        .map(|i| cast_vote(&mut keys[i], &unequal, i as u32, ROUND, &POINT).unwrap())
        .collect();
    let shorts: Vec<ShortVote> = votes.iter().map(ShortVote::from).collect();
    (mk, book, votes, shorts)
}

#[test]
fn provers_refuse_what_the_verifiers_refuse() {
    let (mk, _book, votes, shorts) = fixture();
    let p = params(1);
    // Unequal (honest stake-weighted Peras) and every malformed shape:
    // truncated, extra, empty, zero total, overflowing total.
    for weights in [
        vec![1, 2],
        vec![1],
        vec![1, 1, 1],
        vec![],
        vec![0, 0],
        vec![u64::MAX, 2],
    ] {
        let pc = mk(weights.clone());
        assert!(
            PerasTelescopeCert::prove(&pc, &p, ROUND, POINT, &votes).is_none(),
            "prove must refuse weights {weights:?}"
        );
        assert!(
            PerasTelescopeCert::prove_short(&pc, &p, ROUND, POINT, &shorts).is_none(),
            "prove_short must refuse weights {weights:?}"
        );
    }
    // n_p one past the seat count, equal weights.
    let equal = mk(vec![1, 1]);
    let wide = params(3);
    assert!(PerasTelescopeCert::prove(&equal, &wide, ROUND, POINT, &votes).is_none());
    assert!(PerasTelescopeCert::prove_short(&equal, &wide, ROUND, POINT, &shorts).is_none());
}

#[test]
fn equal_weights_and_the_n_p_boundary_still_prove() {
    let (mk, book, votes, shorts) = fixture();
    // Equal need not mean one, and n_p = seats is inside the gate.
    let equal = mk(vec![7, 7]);
    for p in [params(1), params(2)] {
        let c = PerasTelescopeCert::prove(&equal, &p, ROUND, POINT, &votes).expect("proves");
        assert_eq!(c.verify(&equal, &p), Ok(()));
        let cs =
            PerasTelescopeCert::prove_short(&equal, &p, ROUND, POINT, &shorts).expect("proves");
        assert_eq!(cs.verify_short(&equal, &book, &p), Ok(()));
    }
}

#[test]
fn verifier_refusals_are_unchanged_for_a_hand_held_certificate() {
    let (mk, book, votes, shorts) = fixture();
    let p = params(1);
    let equal = mk(vec![1, 1]);
    let c = PerasTelescopeCert::prove(&equal, &p, ROUND, POINT, &votes).unwrap();
    let cs = PerasTelescopeCert::prove_short(&equal, &p, ROUND, POINT, &shorts).unwrap();
    // The BadCommittee / BadTelescope distinction is preserved.
    let unequal = mk(vec![1, 2]);
    assert_eq!(c.verify(&unequal, &p), Err(PerasError::BadTelescope));
    assert_eq!(
        cs.verify_short(&unequal, &book, &p),
        Err(PerasError::BadTelescope)
    );
    let malformed = mk(vec![1]);
    assert_eq!(c.verify(&malformed, &p), Err(PerasError::BadCommittee));
    assert_eq!(
        cs.verify_short(&malformed, &book, &p),
        Err(PerasError::BadCommittee)
    );
    assert_eq!(c.verify(&equal, &params(3)), Err(PerasError::BadTelescope));
    assert_eq!(
        cs.verify_short(&equal, &book, &params(3)),
        Err(PerasError::BadTelescope)
    );
}
