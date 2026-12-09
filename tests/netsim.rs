//! The network simulator must be able to tell a secure run from an insecure
//! one: common prefix holds with no adversary, and a majority private-chain
//! adversary breaks it.

use std::process::Command;

fn run(args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_netsim"))
        .args(args)
        .output()
        .expect("run netsim");
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn honest_network_keeps_common_prefix() {
    let out = run(&["epochs=2", "settle=6"]);
    assert!(out.contains("common prefix at depth 6: held"), "{out}");
}

#[test]
fn majority_private_chain_breaks_common_prefix() {
    // Nodes accept rollbacks up to 40 blocks, so a violation of the
    // 6-block settlement assumption shows up instead of being refused.
    let out = run(&["epochs=2", "adv=0.6", "settle=6", "k=40"]);
    assert!(out.contains("common prefix at depth 6: VIOLATED"), "{out}");
}

#[test]
fn coordinating_equivocator_breaks_common_prefix_at_depth_20() {
    // With the default cross-release window (200 slots) the two network
    // halves keep building on their own twin branch and never re-converge
    // within the run: common prefix at depth 20 is violated even though
    // the deepest single rollback stays small — a persistent split, not a
    // deep reorg. Observed on seeds 0, 1 and 2 at 3 epochs as well.
    let out = run(&["epochs=2", "adv=0.3", "mode=coordinate"]);
    assert!(!out.contains("equivocations: 0;"), "{out}");
    assert!(out.contains("common prefix at depth 20: VIOLATED"), "{out}");
}

#[test]
fn equivocating_adversary_actually_equivocates() {
    // The rival block carries its own payload, so equivocation fires in
    // every slot the adversary leads — not only while a registration is
    // in flight (the pre-payload behaviour, which produced 0).
    let out = run(&["epochs=2", "adv=0.3", "mode=equivocate"]);
    assert!(!out.contains("equivocations: 0;"), "{out}");
    assert!(out.contains("common prefix"), "{out}");
}

#[test]
fn honest_network_finalizes_with_pq_votes() {
    let out = run(&["epochs=1", "fin=1"]);
    assert!(out.contains("finality safety: held"), "{out}");
    assert!(out.contains("invalid votes rejected 0"), "{out}");
    assert!(
        !out.contains("finalized height over honest nodes: min 0 "),
        "honest nodes must finalize something: {out}"
    );
}

#[test]
fn honest_network_certifies_blocks_with_peras() {
    // Peras's fast path must actually engage with no adversary: honest
    // nodes record certificates and the tip chain's weight exceeds its
    // length. (At 30% adversary the coordinating equivocator keeps
    // every branch under the 3/4 quorum — see SPEC §8a — so no such
    // pin is made there; that outcome is reported, not asserted.)
    let out = run(&["epochs=1", "peras=1"]);
    assert!(out.contains("common prefix at depth 20: held"), "{out}");
    assert!(
        !out.contains("certificates recorded by honest nodes: 0;"),
        "honest nodes must certify blocks: {out}"
    );
}

#[test]
fn equivocating_voter_below_the_bound_cannot_break_finality() {
    // 30% stake, equivocating both blocks and votes across the two halves.
    // The larger half plus the adversary passes 2/3 and finalizes; the
    // smaller half stalls (a liveness loss) but nobody finalizes a
    // conflicting block.
    let out = run(&["epochs=1", "fin=1", "adv=0.3", "mode=coordinate"]);
    assert!(!out.contains("equivocating votes seen 0"), "{out}");
    assert!(out.contains("finality safety: held"), "{out}");
}

#[test]
fn equivocating_voter_above_the_bound_breaks_finality() {
    // At 45% the smaller half (4 of 9 honest pools) plus the adversary
    // also passes 2/3, so both halves finalize their own branch. The
    // simulator must be able to see that.
    let out = run(&["epochs=1", "fin=1", "adv=0.45", "mode=coordinate"]);
    assert!(out.contains("finality safety: VIOLATED"), "{out}");
}
