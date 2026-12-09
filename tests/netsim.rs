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
fn pool_that_misses_epoch_registration_forges_nothing_that_epoch() {
    // SPEC §12 (key storage): a pool that never registers its iVRF
    // commitment for an epoch produces no blocks in that epoch — its
    // forged blocks are invalid against the parent state (no commitment
    // on the branch) and are never published — while a pool that did
    // register forges normally. Two pools, equal stake; pool 1's
    // epoch-2 registration is never submitted.
    let out = run(&["pools=2", "epochs=3", "miss=1:2"]);
    let line = out
        .lines()
        .find(|l| l.contains("missed registration: pool 1"))
        .expect("missed-registration report line");
    let parse = |marker: &str| -> usize {
        line.split(marker)
            .nth(1)
            .unwrap()
            .split([',', ' '])
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    assert_eq!(
        parse("on the honest chain: pool 1 "),
        0,
        "pool 1 must forge nothing: {out}"
    );
    assert!(
        parse("all other pools ") > 0,
        "pool 0 must forge in epoch 2: {out}"
    );
    // Pool 1 does lead slots in epoch 2 — it has its key locally — so
    // its blocks must show up as forged-but-invalid, not as silence.
    assert!(
        out.contains("missing the pool's epoch commitment (invalid, never published)"),
        "pool 1's epoch-2 blocks must be counted invalid: {out}"
    );
    assert!(out.contains("common prefix at depth 20: held"), "{out}");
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
fn peras_certificates_settle_blocks_before_depth() {
    // Peras's claimed regime is an honest (or near-honest) network: the
    // certificate path must actually settle final-chain blocks before
    // they are `settle` deep, and the reported cert-settled mean latency
    // must beat the depth-only mean in the same run. If a refactor
    // starves certification again, this fails instead of the fast path
    // silently reverting to plain Praos timing.
    let out = run(&["epochs=1", "peras=1"]);
    assert!(out.contains("common prefix at depth 20: held"), "{out}");
    assert!(
        !out.contains("settled by certificate before depth: 0"),
        "certificates must settle some blocks early: {out}"
    );
    let parse_mean = |marker: &str| -> f64 {
        let line = out.lines().find(|l| l.contains(marker)).expect("line");
        line.split("mean ")
            .nth(1)
            .unwrap()
            .split(' ')
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    let depth_mean = parse_mean("settlement latency at depth 20:");
    let cert_mean = parse_mean("peras settlement latency");
    assert!(
        cert_mean < depth_mean,
        "cert-settled mean {cert_mean} must beat depth-only mean {depth_mean}: {out}"
    );
}

#[test]
fn finality_settles_blocks_before_depth() {
    // The gadget's claimed regime is the same converging network as
    // Peras's: finalization must actually settle final-chain blocks
    // before they are `settle` deep, and the reported finality mean
    // latency must beat the depth-only mean in the same run. If a
    // refactor stalls finalization, this fails instead of the gadget
    // silently reverting to plain Praos timing.
    let out = run(&["epochs=1", "fin=1"]);
    assert!(out.contains("finality safety: held"), "{out}");
    assert!(
        !out.contains("finalized before depth-20 settlement: 0"),
        "finalization must settle some blocks early: {out}"
    );
    let parse_mean = |marker: &str| -> f64 {
        let line = out.lines().find(|l| l.contains(marker)).expect("line");
        line.split("mean ")
            .nth(1)
            .unwrap()
            .split(' ')
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    let depth_mean = parse_mean("settlement latency at depth 20:");
    let fin_mean = parse_mean("finality latency");
    assert!(
        fin_mean < depth_mean,
        "finality mean {fin_mean} must beat depth-only mean {depth_mean}: {out}"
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
