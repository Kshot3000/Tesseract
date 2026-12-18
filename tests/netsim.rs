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

/// The report with the conditional fanout rule line removed, for
/// comparing two selection modes whose reports differ only there.
fn strip_fanout_line(s: &str) -> Vec<&str> {
    s.lines()
        .filter(|l| !l.contains("gossip fanout:"))
        .collect()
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
fn lookahead_aware_withholding_beats_its_stake_at_30_percent() {
    // Threat model A7 / issue #65: the LAM adversary plans withholding
    // segments from its own epoch schedule (weighted interval
    // scheduling) and publishes honestly outside them. At 30% stake in
    // this scenario it must actually plan segments, finish above its
    // stake share, and — at these parameters — not break common prefix
    // at depth 20. Observed on seed 0: 24 segments executed, 22
    // released on plan, share 37.3% (76 of 204), CP held, 133 honest
    // rollbacks. The full 5/20/30% matrix is in
    // bench/results/lam-withholding.md; at 5% the same adversary is
    // within noise of its stake, so no such pin is made there.
    let out = run(&["epochs=2", "adv=0.3", "mode=lam", "seed=0"]);
    assert!(out.contains("common prefix at depth 20: held"), "{out}");
    let line = out
        .lines()
        .find(|l| l.contains("adversary plan:"))
        .expect("LAM report line");
    let segments: u64 = line
        .split("adversary plan: ")
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(segments > 0, "the LAM adversary must plan segments: {out}");
    let share: f64 = line
        .split('(')
        .nth(1)
        .unwrap()
        .split('%')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        share > 30.0,
        "LAM share {share} must beat its 30% stake in this scenario: {out}"
    );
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
        out.contains("missing one of the pool's registrations (invalid, never published)"),
        "pool 1's epoch-2 blocks must be counted invalid: {out}"
    );
    assert!(out.contains("common prefix at depth 20: held"), "{out}");
}

#[test]
fn commitment_resubmitted_after_window_closes_is_still_lost() {
    // SPEC §12 (forks): a commitment whose carrying block rolls back
    // only after rule 7.1's window has closed is re-submitted by the
    // mempool but still lost — the pool does not lead in that epoch.
    // Pool 1 submits its epoch-2 commitment 10 slots before the
    // deadline (last on-time landing slot 1200 at these parameters);
    // the withholder adversary's block carries it on its private fork
    // at slot 1192, the fork is abandoned, and the block rolls back at
    // slot 1398 — after the window closed. The mempool re-broadcasts
    // the commitment, the carrying filter never carries it again, and
    // every block pool 1 forges in epoch 2 is invalid against the
    // parent state (no commitment on the branch) and never published,
    // while the surviving pools forge normally.
    let out = run(&["pools=3", "epochs=3", "late=1:2", "adv=0.3", "seed=0"]);
    let line = out
        .lines()
        .find(|l| l.contains("late re-submission: pool 1"))
        .expect("late-re-submission report line");
    let parse = |marker: &str| -> usize {
        line.split(marker)
            .nth(1)
            .unwrap()
            .split([';', ',', ' '])
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    let landed = parse("landed at slot ");
    assert!(
        landed <= 1200,
        "the commitment must first land inside the window: {out}"
    );
    let rolled = parse("rolled back at slot ");
    assert!(
        rolled > 1200,
        "the carrying block must roll back after the window closed: {out}"
    );
    assert!(
        line.contains("re-submitted by the mempool: true"),
        "the rollback must re-queue the commitment: {out}"
    );
    // Issue #76, per-node mempools: the carrying block was withheld on
    // pool 0's private fork and never released, so only node 0's chain
    // ever contained it — only node 0's mempool may re-broadcast the
    // commitment. Nodes 1 and 2 never saw the block and must not
    // appear as re-broadcasters.
    assert!(
        line.contains("re-broadcast by nodes: [0]"),
        "only the node that held the carrying block re-broadcasts: {out}"
    );
    assert!(
        out.contains("registrations re-submitted after rollbacks: 1"),
        "exactly one genuine re-queue happens in this scenario: {out}"
    );
    assert!(
        parse("invalid for want of the commitment: ") > 0,
        "pool 1 must lead epoch-2 slots and have its blocks rejected: {out}"
    );
    assert_eq!(
        parse("on the honest chain: pool 1 "),
        0,
        "pool 1 must forge nothing in epoch 2: {out}"
    );
    assert!(
        parse("all other pools ") > 0,
        "the surviving pools must forge in epoch 2: {out}"
    );
    assert!(out.contains("common prefix at depth 20: held"), "{out}");
}

#[test]
fn submitting_pools_own_node_recovers_its_registration() {
    // Issue #76, per-node mempools: in this scenario rollback re-queues
    // actually fire (18 re-submissions), and some of them land in the
    // mempool of the node belonging to the pool that submitted the
    // registration — that node observed its own carrying block roll
    // back and recovered its pool's commitment itself, rather than
    // relying on another node's re-broadcast. Observed on seed 1:
    // 18 re-submissions, 2 recovered by the submitting pool's own
    // node, common prefix at depth 20 held. (Seed 0 of the same
    // scenario exercises no re-queue at all — the path is
    // configuration-sensitive, like every other adversary result here.)
    let out = run(&[
        "epochs=3",
        "adv=0.3",
        "mode=equivocate",
        "delay=6",
        "seed=1",
    ]);
    assert!(out.contains("common prefix at depth 20: held"), "{out}");
    let line = out
        .lines()
        .find(|l| l.contains("recovered by the submitting pool's own node: "))
        .expect("own-recovery report line");
    let own: u64 = line
        .split("own node: ")
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        own > 0,
        "the submitting pool's own node must recover a registration: {out}"
    );
}

#[test]
fn eclipsed_pool_recovers_only_through_its_own_node() {
    // Issue #79, gossip-layer eclipse: in the equivocate recovery
    // scenario (delay=6, seed=1 — the seed where rollback re-queues
    // fire), cutting pool 1's node off from registration gossip in
    // both directions does not stop its recovery, but reverses who
    // performs it. In the control run (bench/results/gossip-eclipse.md)
    // pool 1's 2 re-queues both came from peers and its registrations
    // were delivered to peers 45 times; eclipsed, both re-queues are
    // by pool 1's own node, peers re-queue none of its registrations,
    // and its re-queues demonstrably reach nobody (0 gossip
    // deliveries) — while it still forges in every epoch.
    let out = run(&[
        "epochs=3",
        "adv=0.3",
        "mode=equivocate",
        "delay=6",
        "seed=1",
        "eclipse=1",
    ]);
    assert!(out.contains("common prefix at depth 20: held"), "{out}");
    let line = out
        .lines()
        .find(|l| l.contains("gossip eclipse: pool 1"))
        .expect("eclipse report line");
    assert!(
        line.contains("registration gossip cut in both directions"),
        "{out}"
    );
    let parse = |marker: &str| -> u64 {
        line.split(marker)
            .nth(1)
            .unwrap()
            .split([',', ';', ' '])
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    assert_eq!(
        parse("registrations to peers: "),
        0,
        "an eclipsed pool's registrations must reach no peer by gossip: {out}"
    );
    assert!(
        parse("after rollbacks: ") > 0,
        "the eclipsed pool's own node must still re-queue its registrations: {out}"
    );
    assert_eq!(
        parse("by its own node, "),
        0,
        "peers must re-queue none of the eclipsed pool's registrations: {out}"
    );
    // Recovery worked: pool 1 forges on the honest chain in every epoch.
    let epochs_line = line.split("by epoch: [").nth(1).unwrap();
    let per_epoch: Vec<u64> = epochs_line
        .split(']')
        .next()
        .unwrap()
        .split(", ")
        .map(|v| v.parse().unwrap())
        .collect();
    assert!(
        per_epoch.iter().all(|&c| c > 0),
        "pool 1 must forge in every epoch under eclipse: {out}"
    );
}

#[test]
fn eclipsed_late_commitment_never_leaves_the_pools_node() {
    // Issue #79 + SPEC §12 (forks): the `late=` scenario's timely
    // carrier was another pool's block — the withholder's private
    // block carried pool 1's commitment because gossip had delivered
    // it there. Eclipsing pool 1's node removes that channel: the
    // commitment sits only in pool 1's own mempool, pool 1 leads no
    // slot in the 10 slots before rule 7.1's deadline, and the
    // commitment never lands at all — nothing carries it and nothing
    // can re-queue it (0 re-submissions in the run). Pool 1's epoch-2
    // blocks are then invalid against the parent state (no commitment
    // on the branch) and never published: the `miss=` starvation
    // outcome, reached through the gossip layer. A node that never
    // receives a commitment treats the pool's blocks exactly as it
    // treats a never-registered pool's.
    let out = run(&[
        "pools=3",
        "epochs=3",
        "late=1:2",
        "adv=0.3",
        "seed=0",
        "eclipse=1",
    ]);
    assert!(out.contains("common prefix at depth 20: held"), "{out}");
    assert!(
        out.contains("did not complete the scripted path"),
        "the late path must not complete under eclipse: {out}"
    );
    assert!(
        out.contains("registrations re-submitted after rollbacks: 0"),
        "nothing was ever in flight, so nothing can be re-queued: {out}"
    );
    let line = out
        .lines()
        .find(|l| l.contains("gossip eclipse: pool 1"))
        .expect("eclipse report line");
    let parse = |marker: &str| -> u64 {
        line.split(marker)
            .nth(1)
            .unwrap()
            .split([',', ';', ' '])
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    assert_eq!(parse("registrations to peers: "), 0, "{out}");
    assert!(
        parse("never published): ") > 0,
        "pool 1's epoch-2 blocks must be counted invalid: {out}"
    );
    let epochs_line = line.split("by epoch: [").nth(1).unwrap();
    let per_epoch: Vec<u64> = epochs_line
        .split(']')
        .next()
        .unwrap()
        .split(", ")
        .map(|v| v.parse().unwrap())
        .collect();
    assert!(
        per_epoch[0] > 0 && per_epoch[1] > 0,
        "pool 1 forges normally before epoch 2: {out}"
    );
    assert_eq!(
        per_epoch[2], 0,
        "pool 1 must forge nothing in epoch 2: {out}"
    );
}

#[test]
fn anchor_relay_control_matches_the_global_anchor_model() {
    // Issue #87 control direction: `anchors=relay` (per-node anchor
    // delivery through the registration gossip path) must reproduce the
    // default global known-anchor model's chain exactly. Observed
    // byte-identical on the honest baseline
    // (bench/results/anchor-eclipse.md): 361 blocks forged, 323 on the
    // honest chain, 75 rollbacks (deepest 1), common prefix held,
    // settlement 303/323 mean 450.2, pool 1 [9, 18, 10] per epoch. In
    // the equivocate and late scenarios the chain outcomes still match
    // while intermediate counters differ (the delayed per-node delivery
    // changes which blocks carry which anchors) — only the honest
    // baseline's exact equality is pinned here.
    let global = run(&["pools=10", "epochs=3", "kes=anchored", "watch=1"]);
    let relay = run(&[
        "pools=10",
        "epochs=3",
        "kes=anchored",
        "anchors=relay",
        "watch=1",
    ]);
    assert!(
        global.contains("common prefix at depth 20: held"),
        "{global}"
    );
    assert!(relay.contains("common prefix at depth 20: held"), "{relay}");
    // Every line except the two mode-attribution lines must be identical.
    fn chain_lines(out: &str) -> Vec<&str> {
        out.lines()
            .filter(|l| !l.starts_with("gossip eclipse:") && !l.starts_with("anchor relay"))
            .collect()
    }
    assert_eq!(
        chain_lines(&global),
        chain_lines(&relay),
        "the relay control must reproduce the global model's chain: {global}\n{relay}"
    );
    assert!(
        relay.contains("pool 1 blocks on the honest chain by epoch: [9, 18, 10]"),
        "{relay}"
    );
    // The relay model must actually move anchors: the control run
    // gossips the watched pool's period anchors to peers (216
    // deliveries observed).
    let line = relay
        .lines()
        .find(|l| l.contains("anchor relay (relay)"))
        .expect("anchor report line");
    assert!(
        line.contains("gossip deliveries of pool 1 period anchors to peers: 216"),
        "the relay control must gossip the watched pool's anchors: {relay}"
    );
}

#[test]
fn anchor_eclipse_no_longer_starves_the_pool_it_cuts() {
    // Issue #87 eclipse direction: `aeclipse=1` cuts pool 1's period
    // anchors from leaving its own node. Before self-anchoring headers
    // (bench/results/anchor-eclipse.md) this starved pool 1 to [2, 0, 0]
    // honest-chain blocks per epoch with 36 invalid forgeries: a header
    // is validated against the state before its block's registrations
    // apply, so once the only carriers of the pool's anchor stranded on
    // a rollback no block could ever carry it again. SPEC §7b now lets a
    // header whose anchor is not on its branch carry the full signature
    // and register the anchor itself (bench/results/anchor-eclipse-fix.md):
    // the eclipsed pool keeps its control output, no forgery is invalid,
    // and only a handful of headers pay for the full form.
    let out = run(&["pools=10", "epochs=3", "kes=anchored", "aeclipse=1"]);
    assert!(out.contains("common prefix at depth 20: held"), "{out}");
    let line = out
        .lines()
        .find(|l| l.contains("anchor relay (relay)"))
        .expect("anchor report line");
    assert!(
        line.contains("period anchors never leave its own node via gossip"),
        "{out}"
    );
    assert!(
        line.contains("gossip deliveries of pool 1 period anchors to peers: 0;"),
        "an eclipsed pool's anchors must reach no peer by gossip: {out}"
    );
    assert!(
        line.contains("pool 1 blocks on the honest chain by epoch: [9, 18, 10]"),
        "the eclipsed pool must keep its control output: {out}"
    );
    assert!(
        !out.contains("(invalid, never published)"),
        "no forgery may be invalid for want of its own anchor: {out}"
    );
    assert!(
        out.contains(
            "self-anchoring headers (full signature, anchor not yet on the branch): 3 of 361"
        ),
        "the recovery must come from self-anchoring headers, and few of them: {out}"
    );
    assert!(out.contains("honest chain length: 323 blocks"), "{out}");

    // The control run (anchors gossiped) never needs the full form.
    let control = run(&["pools=10", "epochs=3", "kes=anchored", "anchors=relay"]);
    assert!(
        control.contains(
            "self-anchoring headers (full signature, anchor not yet on the branch): 0 of 361"
        ),
        "{control}"
    );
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
fn peras_outcomes_unchanged_by_settled_state_pruning() {
    // Issue #208: `peras=1` and `prune=<slots>` compose, and in the
    // honest cell pruning must not change any Peras outcome — stripping
    // the two prune-gated report lines leaves the control output
    // byte-identical, peras line included. The pin also asserts the
    // cell is not vacuous on the pruning side (states were actually
    // dropped) and records, as observed behaviour, that certification
    // itself fired while the certification-time `adopt_heaviest`
    // switch count stayed 0 (the certified block sits on each
    // certifying node's own tip chain, so there is nothing to switch
    // to — see bench/results/settled-pruning.md, issue #208 section).
    let control = run(&["epochs=1", "peras=1"]);
    let pruned = run(&["epochs=1", "peras=1", "prune=300"]);
    assert!(
        !control.contains("certificates recorded by honest nodes: 0;"),
        "control must certify blocks: {control}"
    );
    assert!(
        pruned.contains("tip switches by weight at certification: 0"),
        "observed switch count must be reported, not hidden: {pruned}"
    );
    let stripped: Vec<&str> = pruned
        .lines()
        .filter(|l| !l.contains("settled-state pruning") && !l.contains("pruning refusals"))
        .collect();
    assert_eq!(stripped, control.lines().collect::<Vec<_>>());
    let prune_line = pruned
        .lines()
        .find(|l| l.contains("settled-state pruning"))
        .expect("prune line");
    assert!(
        !prune_line.contains("prune=300 slots; 0 states dropped"),
        "pruning must actually drop states in this cell: {prune_line}"
    );
    assert!(
        pruned.contains("pruning refusals: 0 blocks rejected"),
        "{pruned}"
    );
}

#[test]
fn even_split_finality_edge_at_one_third() {
    // Issue #196: with pools=11 the adversary (pool 0) leaves the ten
    // honest pools split 5/5 by node-index parity, so each half's branch
    // support is (1 + a)/2 of stake and the finality edge is the GRANDPA
    // bound a > 1/3, not the uneven pools=10 split's 40% (SPEC §8b).
    // Observed on this tree at epochs=1, seed 0 before pinning: alpha
    // 0.33 held with both halves stalled at the same height (finalized
    // 32/32 against a 91-block longest chain); alpha 0.34 VIOLATED with
    // both halves finalizing deep (83/87 against 89). The full epochs=3
    // matrix, including the violation at exactly alpha = 1/3 from
    // honest-stake truncation, is in bench/results/even-split-edge-196.md.
    let finalized_min_max = |out: &str| -> (u64, u64) {
        let line = out
            .lines()
            .find(|l| l.contains("finalized height over honest nodes:"))
            .expect("finalized height line");
        let mut it = line.split("min ").nth(1).expect("min").split(' ');
        let min: u64 = it.next().unwrap().parse().unwrap();
        let max: u64 = it.nth(1).expect("max").parse().unwrap();
        (min, max)
    };
    let cell = |adv: &str| {
        run(&[
            "pools=11",
            "epochs=1",
            "delay=2",
            "k=20",
            "settle=20",
            "round=20",
            "vdepth=2",
            "fin=1",
            "mode=coordinate",
            adv,
            "seed=0",
        ])
    };
    let below = cell("adv=0.33");
    assert!(below.contains("finality safety: held"), "{below}");
    let (min, max) = finalized_min_max(&below);
    assert_eq!(
        min, max,
        "below the edge both halves stall at the same height: {below}"
    );
    let above = cell("adv=0.34");
    assert!(above.contains("finality safety: VIOLATED"), "{above}");
    let (min, _) = finalized_min_max(&above);
    assert!(
        min > 50,
        "above the edge both halves finalize deep, min was {min}: {above}"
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
fn honest_network_finalizes_via_telescope_certificate() {
    // fincert=1: finalization must rest on verified Telescope
    // certificates, not the raw tally — and in the honest regime it
    // must actually finalize, settling blocks before depth does, with
    // the same latency shape as the tally path. If the wiring starves
    // (bad parameters, a broken prove/verify call), finalizations drop
    // to zero and this fails instead of silently reverting to tally
    // behaviour.
    let out = run(&["epochs=1", "fin=1", "fincert=1"]);
    assert!(out.contains("finality safety: held"), "{out}");
    assert!(
        out.contains("finality evidence: telescope certificate"),
        "{out}"
    );
    assert!(!out.contains("finalizations 0,"), "{out}");
    assert!(
        !out.contains("finalized height over honest nodes: min 0 "),
        "honest nodes must finalize via certificate: {out}"
    );
    assert!(
        !out.contains("finalized before depth-20 settlement: 0"),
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
    let fin_mean = parse_mean("finality latency");
    assert!(
        fin_mean < depth_mean,
        "certificate finality mean {fin_mean} must beat depth-only mean {depth_mean}: {out}"
    );
}

#[test]
fn certificate_finality_stalls_safely_under_partition() {
    // 30% coordinating equivocator: each half's branch draws only its
    // own half's exact-target votes — too few for the Telescope
    // lottery, whose parameters assume the honest committee — so the
    // certificate path finalizes only the pre-split prefix (the tally
    // path, which counts descendant votes toward ancestors, finalizes
    // one half's branch in this same scenario). What must not happen
    // is a safety break: no two honest nodes finalize conflicting
    // blocks. Observed at epochs=1: min finalized height 2, 510 of
    // 533 proof attempts failed.
    let out = run(&[
        "epochs=1",
        "fin=1",
        "fincert=1",
        "adv=0.3",
        "mode=coordinate",
    ]);
    assert!(!out.contains("equivocating votes seen 0"), "{out}");
    assert!(out.contains("finality safety: held"), "{out}");
    let line = out
        .lines()
        .find(|l| l.contains("finalized height over honest nodes: min "))
        .expect("finalized-height line");
    let min_h: u64 = line
        .split("min ")
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        min_h < 20,
        "certificate finality must stall at the pre-split prefix, got min {min_h}: {out}"
    );
}

#[test]
fn honest_network_finalizes_via_short_vote_certificate() {
    // finsv=1: same as the fincert pin, but the certificate is built
    // from ShortVotes checked against registered period anchors. If
    // anchor registration or the short-vote verify path starves,
    // finalizations drop to zero and this fails.
    let out = run(&["epochs=1", "fin=1", "finsv=1"]);
    assert!(out.contains("finality safety: held"), "{out}");
    assert!(
        out.contains("finality evidence: telescope certificate (short votes)"),
        "{out}"
    );
    assert!(!out.contains("finalizations 0,"), "{out}");
    assert!(
        !out.contains("finalized height over honest nodes: min 0 "),
        "honest nodes must finalize via short-vote certificate: {out}"
    );
    assert!(
        !out.contains("finalized before depth-20 settlement: 0"),
        "short-vote certificates must settle some blocks early: {out}"
    );
}

#[test]
fn short_vote_certificate_finality_stalls_safely_under_partition() {
    // The PR #64 partition stall must hold for short votes too: each
    // half's exact-target short votes are too few for the lottery, so
    // finalization stays at the pre-split prefix and safety holds.
    let out = run(&["epochs=1", "fin=1", "finsv=1", "adv=0.3", "mode=coordinate"]);
    assert!(!out.contains("equivocating votes seen 0"), "{out}");
    assert!(out.contains("finality safety: held"), "{out}");
    let line = out
        .lines()
        .find(|l| l.contains("finalized height over honest nodes: min "))
        .expect("finalized-height line");
    let min_h: u64 = line
        .split("min ")
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        min_h < 20,
        "short-vote certificate finality must stall at the pre-split prefix, got min {min_h}: {out}"
    );
}

fn finalized_line(out: &str) -> &str {
    out.lines()
        .find(|l| l.contains("finalized height over honest nodes: min "))
        .expect("finalized-height line")
}

/// Parses the justification report line: (mean headers, max headers,
/// certificate + justification bytes, all votes + justification bytes).
fn justification_figures(out: &str) -> (f64, usize, usize, usize) {
    let l = out
        .lines()
        .find(|l| l.starts_with("justification (headers shipped"))
        .expect("justification line");
    let after = |key: &str| -> &str {
        let i = l.find(key).unwrap_or_else(|| panic!("{key} in {l}")) + key.len();
        l[i..].split([' ', ')', ';']).next().unwrap()
    };
    (
        after("): mean ").parse().unwrap(),
        after("(max ").parse().unwrap(),
        after("certificate + justification mean ").parse().unwrap(),
        after("all supporting votes + their justification mean ")
            .parse()
            .unwrap(),
    )
}

/// The certificate is verified against the shipped headers alone, and the
/// headers plus the certificate must stay smaller than shipping every
/// supporting vote.
fn assert_justification_is_compact(out: &str) {
    assert!(out.contains("verified without the local store"), "{out}");
    let (mean, max, cert, full) = justification_figures(out);
    assert!(mean >= 0.0 && (mean <= max as f64 || max == 0), "{out}");
    assert!(
        cert < full,
        "certificate + justification {cert} >= all votes {full}: {out}"
    );
}

#[test]
fn descendant_support_certificate_finalizes_what_the_tally_does_under_partition() {
    // findesc=1 with stake-proportional seats (seats=40): the certificate
    // counts a vote for a descendant toward its ancestors, as the tally
    // does, so under the 30% coordinating-equivocator partition it must
    // finalize exactly what the tally finalizes — not stall at the
    // pre-split prefix like the exact-target certificate — with every
    // proof verifying and finality safety held.
    let common = ["epochs=1", "fin=1", "adv=0.3", "mode=coordinate"];
    let tally = run(&common);
    let mut args = common.to_vec();
    args.extend(["seats=40", "fincert=1", "findesc=1"]);
    let desc = run(&args);
    assert!(desc.contains("committee seats 40"), "{desc}");
    assert!(
        desc.contains("finality evidence: telescope certificate (descendant support)"),
        "{desc}"
    );
    assert!(
        desc.contains(", failed 0;"),
        "every proof must verify: {desc}"
    );
    assert!(desc.contains("finality safety: held"), "{desc}");
    assert_eq!(
        finalized_line(&tally),
        finalized_line(&desc),
        "same finalized heights as the tally\n{tally}\n{desc}"
    );
    assert_justification_is_compact(&desc);
}

#[test]
fn descendant_support_certificate_finalizes_an_honest_network() {
    // Default one seat per pool, short votes: the descendant path must
    // finalize and settle blocks early, like the other certificate paths.
    let out = run(&["epochs=1", "fin=1", "finsv=1", "findesc=1"]);
    assert!(
        out.contains("telescope certificate (short votes) (descendant support)"),
        "{out}"
    );
    assert!(out.contains(", failed 0;"), "{out}");
    assert!(!out.contains("finalizations 0,"), "{out}");
    assert!(
        !out.contains("finalized before depth-20 settlement: 0"),
        "{out}"
    );
    assert_justification_is_compact(&out);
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

#[test]
fn anchored_kes_runs_the_same_chain_with_smaller_headers() {
    // SPEC §7b: with period anchors carried in blocks (offered on every
    // branch that lacks them), no block is lost to a missing anchor, and
    // the run is the same as with full hash-KES signatures except for the
    // header size.
    let plain = run(&["delay=2", "adv=0.3", "mode=equivocate"]);
    let anchored = run(&["delay=2", "adv=0.3", "mode=equivocate", "kes=anchored"]);
    assert!(!anchored.contains("invalid, never published"), "{anchored}");
    let strip = |o: &str| -> Vec<String> {
        o.lines()
            .filter(|l| !l.contains("KES:") && !l.contains("self-anchoring headers"))
            .map(String::from)
            .collect()
    };
    assert_eq!(strip(&plain), strip(&anchored));
    let mean = |o: &str| -> usize {
        o.split("mean header ")
            .nth(1)
            .unwrap()
            .split(' ')
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    assert!(mean(&anchored) + 600 < mean(&plain), "{anchored}");
}

#[test]
fn fanout_at_or_above_peer_count_reproduces_unbounded_gossip() {
    // Issue #90: `fanout=<f>` with f at least the peer count must take
    // the unbounded path — the whole report is identical to the same
    // run without `fanout`, apart from the fanout report line itself,
    // which is printed only when the flag is set.
    let plain = run(&["pools=10", "epochs=2", "watch=1"]);
    let wide = run(&["pools=10", "epochs=2", "watch=1", "fanout=99"]);
    let stripped: Vec<&str> = wide
        .lines()
        .filter(|l| !l.contains("gossip fanout:"))
        .collect();
    assert_eq!(plain.lines().collect::<Vec<_>>(), stripped, "{wide}");
    assert!(
        wide.contains("gossip fanout: at most 99 peers per registration-gossip send"),
        "{wide}"
    );
}

#[test]
fn bounded_fanout_keeps_the_honest_outcome_with_fewer_deliveries() {
    // Issue #90, honest baseline (bench/results/partial-gossip.md):
    // at fanout=2 pool 1's registrations reach peers 8 times instead
    // of 27, yet every outcome figure is the unbounded one — chain
    // 323, 75 rollbacks, pool 1 forging [9, 18, 10] across the
    // epochs, common prefix held. What changes is recovery traffic:
    // one of pool 1's registrations is re-queued by a peer under
    // fanout where unbounded gossip produced none, because fewer
    // nodes held it when its carrying block rolled back.
    let out = run(&["pools=10", "epochs=3", "watch=1", "fanout=2"]);
    assert!(out.contains("common prefix at depth 20: held"), "{out}");
    assert!(out.contains("honest chain length: 323 blocks"), "{out}");
    let line = out
        .lines()
        .find(|l| l.contains("gossip eclipse: pool 1"))
        .expect("watch report line");
    assert!(
        line.contains("gossip deliveries of pool 1 registrations to peers: 8;"),
        "{out}"
    );
    assert!(line.contains("by epoch: [9, 18, 10]"), "{out}");
    assert!(
        out.contains("registration gossip deliveries scheduled: 74"),
        "{out}"
    );
}

#[test]
fn hops_absent_or_one_or_large_reproduces_the_single_hop_model() {
    // Issue #95: with `hops` absent the run is today's single-hop
    // model; with hops=1 no re-send ever fires; with hops large enough
    // to cover the network every relay copy is a duplicate the mempool
    // dedupes — the full report is identical apart from the two
    // conditional lines (the relay line and the issue #102 suppression
    // counters), which are printed only when the flag is set.
    let plain = run(&["pools=10", "epochs=2"]);
    let one = run(&["pools=10", "epochs=2", "hops=1"]);
    let wide = run(&["pools=10", "epochs=2", "hops=99"]);
    let plain_lines: Vec<&str> = plain.lines().collect();
    let conditional =
        |l: &&str| !l.contains("gossip relay:") && !l.starts_with("relay suppression counters");
    let one_stripped: Vec<&str> = one.lines().filter(&conditional).collect();
    let wide_stripped: Vec<&str> = wide.lines().filter(&conditional).collect();
    assert_eq!(one_stripped, plain_lines, "{one}");
    assert_eq!(wide_stripped, plain_lines, "{wide}");
    assert!(one.contains("gossip relay: at most 1 send events"), "{one}");
    assert!(
        wide.contains("gossip relay: at most 99 send events"),
        "{wide}"
    );
}

#[test]
fn bounded_fanout_keeps_the_equivocate_recovery_outcome() {
    // Issue #90, equivocate recovery scenario (delay=6, seed=1 — the
    // seed where rollback re-queues fire): at fanout=2 the chain
    // outcome is the unbounded one (294 blocks, common prefix held,
    // adversary 98 of 294), pool 1's deliveries fall 45 -> 8, and the
    // total re-submission count moves 18 -> 22 — bounded fanout
    // changes how much re-queue traffic a rollback causes, not
    // whether recovery happens.
    let out = run(&[
        "epochs=3",
        "adv=0.3",
        "mode=equivocate",
        "delay=6",
        "seed=1",
        "watch=1",
        "fanout=2",
    ]);
    assert!(out.contains("common prefix at depth 20: held"), "{out}");
    assert!(out.contains("honest chain length: 294 blocks"), "{out}");
    assert!(
        out.contains("registrations re-submitted after rollbacks: 22"),
        "{out}"
    );
    let line = out
        .lines()
        .find(|l| l.contains("gossip eclipse: pool 1"))
        .expect("watch report line");
    assert!(
        line.contains("gossip deliveries of pool 1 registrations to peers: 8;"),
        "{out}"
    );
    assert!(line.contains("by epoch: [6, 9, 6]"), "{out}");
}

#[test]
fn fanoutadv_at_or_above_peer_count_reproduces_unbounded_gossip() {
    // Issue #113: `fanoutadv=<f>` with f at least the peer count must
    // take the unbounded path — the whole report is identical to the
    // same run without the flag, apart from the fanout report line
    // itself (the same contract `fanout=<f>` has under issue #90).
    let plain = run(&["pools=10", "epochs=2", "watch=1"]);
    let wide = run(&["pools=10", "epochs=2", "watch=1", "fanoutadv=99"]);
    let stripped: Vec<&str> = wide
        .lines()
        .filter(|l| !l.contains("gossip fanout:"))
        .collect();
    assert_eq!(plain.lines().collect::<Vec<_>>(), stripped, "{wide}");
    assert!(
        wide.contains("gossip fanout: at most 99 peers per registration-gossip send"),
        "{wide}"
    );
}

#[test]
fn adversarial_fanout_keeps_the_honest_outcome_with_fewer_deliveries() {
    // Issue #113, honest baseline (bench/results/adversarial-fanout.md):
    // under adversarial selection at fanout=2 pool 1's registrations
    // reach peers 6 times (vs 8 uniform) and the run schedules 66
    // deliveries (vs 74) — the drop is exactly Δre-submissions × f —
    // yet every outcome figure is the uniform control's: chain 323,
    // 75 rollbacks, pool 1 forging [9, 18, 10] across the epochs,
    // common prefix held. The adversary concentrates gossip on
    // holders, so fewer nodes hold pool 1's registrations when its
    // carrying blocks roll back and no peer re-queue fires at all.
    let out = run(&["pools=10", "epochs=3", "watch=1", "fanoutadv=2"]);
    assert!(out.contains("common prefix at depth 20: held"), "{out}");
    assert!(out.contains("honest chain length: 323 blocks"), "{out}");
    let line = out
        .lines()
        .find(|l| l.contains("gossip eclipse: pool 1"))
        .expect("watch report line");
    assert!(
        line.contains("gossip deliveries of pool 1 registrations to peers: 6;"),
        "{out}"
    );
    assert!(line.contains("0 by its own node, 0 by peers"), "{out}");
    assert!(line.contains("by epoch: [9, 18, 10]"), "{out}");
    assert!(
        out.contains("registration gossip deliveries scheduled: 66"),
        "{out}"
    );
}

#[test]
fn adversarial_fanout_keeps_the_equivocate_recovery_outcome() {
    // Issue #113, equivocate recovery scenario (delay=6, seed=1 — the
    // seed where rollback re-queues fire): at fanoutadv=2 the chain
    // outcome is the uniform control's (294 blocks, common prefix
    // held, adversary 98 of 294), but the recovery traffic moves UP:
    // pool 1's deliveries 8 -> 14, pool 1's peer re-queues 1 -> 4 and
    // total re-submissions 22 -> 27 — adversarial selection changes
    // WHO holds a registration when its carrying block rolls back,
    // not whether recovery happens.
    let out = run(&[
        "epochs=3",
        "adv=0.3",
        "mode=equivocate",
        "delay=6",
        "seed=1",
        "watch=1",
        "fanoutadv=2",
    ]);
    assert!(out.contains("common prefix at depth 20: held"), "{out}");
    assert!(out.contains("honest chain length: 294 blocks"), "{out}");
    assert!(
        out.contains("registrations re-submitted after rollbacks: 27"),
        "{out}"
    );
    let line = out
        .lines()
        .find(|l| l.contains("gossip eclipse: pool 1"))
        .expect("watch report line");
    assert!(
        line.contains("gossip deliveries of pool 1 registrations to peers: 14;"),
        "{out}"
    );
    assert!(line.contains("by epoch: [6, 9, 6]"), "{out}");
    assert!(
        out.contains("registration gossip deliveries scheduled: 114"),
        "{out}"
    );
}

#[test]
fn fanoutknow_at_or_above_peer_count_reproduces_unbounded_gossip() {
    // Issue #124: `fanoutknow=<f>` with f at least the peer count must
    // take the unbounded path — the whole report is identical to the
    // same run without the flag, apart from the fanout report line
    // itself (the same contract `fanout=`/`fanoutadv=` have).
    let plain = run(&["pools=10", "epochs=2", "watch=1"]);
    let wide = run(&["pools=10", "epochs=2", "watch=1", "fanoutknow=99"]);
    let stripped: Vec<&str> = wide
        .lines()
        .filter(|l| !l.contains("gossip fanout:"))
        .collect();
    assert_eq!(plain.lines().collect::<Vec<_>>(), stripped, "{wide}");
    assert!(
        wide.contains("adversarial selection with full local knowledge"),
        "{wide}"
    );
}

#[test]
fn knowledge_fanout_matches_pending_only_adversary_in_the_honest_run() {
    // Issue #124, honest baseline (bench/results/
    // adversarial-fanout-knowledge.md): giving the adversary in-flight
    // and settled knowledge on top of pending-set membership changes
    // no figure at all — the full report at fanoutknow=2 is the
    // fanoutadv=2 report apart from the fanout rule line (66 scheduled
    // deliveries, 3 re-submissions, pool 1 [9, 18, 10], chain 323,
    // common prefix held).
    let adv = run(&["pools=10", "epochs=3", "watch=1", "fanoutadv=2"]);
    let know = run(&["pools=10", "epochs=3", "watch=1", "fanoutknow=2"]);
    let strip = strip_fanout_line;
    assert_eq!(strip(&adv), strip(&know), "{know}");
    assert!(know.contains("common prefix at depth 20: held"), "{know}");
    assert!(know.contains("honest chain length: 323 blocks"), "{know}");
    assert!(
        know.contains("registration gossip deliveries scheduled: 66"),
        "{know}"
    );
}

#[test]
fn knowledge_fanout_matches_pending_only_adversary_in_equivocate_recovery() {
    // Issue #124, equivocate recovery scenario (delay=6, seed=1): the
    // full-knowledge report at fanoutknow=2 is again the fanoutadv=2
    // report apart from the rule line — 114 scheduled deliveries, 27
    // re-submissions, pool 1 [6, 9, 6], chain 294, common prefix held.
    let adv = run(&[
        "epochs=3",
        "adv=0.3",
        "mode=equivocate",
        "delay=6",
        "seed=1",
        "watch=1",
        "fanoutadv=2",
    ]);
    let know = run(&[
        "epochs=3",
        "adv=0.3",
        "mode=equivocate",
        "delay=6",
        "seed=1",
        "watch=1",
        "fanoutknow=2",
    ]);
    let strip = strip_fanout_line;
    assert_eq!(strip(&adv), strip(&know), "{know}");
    assert!(know.contains("common prefix at depth 20: held"), "{know}");
    assert!(know.contains("honest chain length: 294 blocks"), "{know}");
    assert!(
        know.contains("registration gossip deliveries scheduled: 114"),
        "{know}"
    );
}

#[test]
fn knowledge_fanout_matches_pending_only_adversary_under_relay() {
    // Issue #124, equivocate recovery with relay gossip (hops=3) —
    // the configuration where the settled and in-flight classes
    // actually fire (an instrumented build counted 13 settled and 186
    // in-flight peer rankings at fanoutknow=2): even there the
    // full-knowledge report is the fanoutadv=2 report apart from the
    // rule line — 384 scheduled deliveries, 18 re-submissions, chain
    // 294, common prefix held.
    let adv = run(&[
        "epochs=3",
        "adv=0.3",
        "mode=equivocate",
        "delay=6",
        "seed=1",
        "watch=1",
        "hops=3",
        "fanoutadv=2",
    ]);
    let know = run(&[
        "epochs=3",
        "adv=0.3",
        "mode=equivocate",
        "delay=6",
        "seed=1",
        "watch=1",
        "hops=3",
        "fanoutknow=2",
    ]);
    let strip = strip_fanout_line;
    assert_eq!(strip(&adv), strip(&know), "{know}");
    assert!(know.contains("common prefix at depth 20: held"), "{know}");
    assert!(
        know.contains("registration gossip deliveries scheduled: 384"),
        "{know}"
    );
}

#[test]
fn pending_flag_absent_or_at_default_reproduces_the_default_report() {
    // Issue #93: `pending=<n>` must not perturb the default report.
    // With the flag absent the pressure line is not printed at all;
    // with n at or above MAX_PENDING the bound clamps to the default,
    // so the report is byte-identical to the default run except for
    // the one conditional line.
    let plain = run(&["epochs=2", "settle=6"]);
    assert!(!plain.contains("pending-set pressure"), "{plain}");
    let at_default = run(&["epochs=2", "settle=6", "pending=1024"]);
    assert!(at_default.contains("pending-set pressure"), "{at_default}");
    let strip = |o: &str| -> Vec<String> {
        o.lines()
            .filter(|l| !l.contains("pending-set pressure"))
            .map(String::from)
            .collect()
    };
    assert_eq!(strip(&plain), strip(&at_default));
    let over_default = run(&["epochs=2", "settle=6", "pending=4096"]);
    assert_eq!(strip(&plain), strip(&over_default));
}

#[test]
fn pending_pressure_line_reports_the_bound_and_splits_evictions() {
    // A small bound bites: the pressure line reports the bound and the
    // eviction split. In the honest run every eviction under pressure is
    // an unprotected fresh submission — the protected re-broadcast
    // fallback is not reached, and nothing is refused.
    let out = run(&["epochs=2", "settle=6", "pending=2"]);
    let line = out
        .lines()
        .find(|l| l.contains("pending-set pressure"))
        .unwrap_or_else(|| panic!("no pressure line in {out}"));
    assert!(line.contains("bound 2"), "{line}");
    assert!(line.contains("unprotected fresh"), "{line}");
    let evictions: u64 = line
        .split("evictions ")
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(evictions > 0, "a bound of 2 must evict in this run: {line}");
    assert!(
        line.contains("protected re-broadcast 0;"),
        "honest run: no re-broadcast evicted: {line}"
    );
    assert!(
        line.contains("refused (pending set full of re-broadcasts): 0"),
        "{line}"
    );
}

#[test]
fn two_pool_eclipse_recovers_both_pools_through_their_own_nodes() {
    // Issue #100: with pools 1 AND 2 cut off from registration gossip
    // at once, the equivocate recovery scenario's chain outcome is
    // unchanged from the single-pool eclipse (chain 294, CP held),
    // pool 1's figures are exactly its single-pool figures ([6, 9, 6],
    // 2 own-node re-queues, 0 deliveries), and pool 2 also recovers
    // through its own node only ([4, 4, 6], 1 own-node re-queue,
    // 0 deliveries, 0 peer re-queues). Neither pool is starved.
    let out = run(&[
        "epochs=3",
        "adv=0.3",
        "mode=equivocate",
        "delay=6",
        "seed=1",
        "eclipse=1,2",
    ]);
    assert!(out.contains("common prefix at depth 20: held"), "{out}");
    assert!(out.contains("honest chain length: 294 blocks"), "{out}");
    for (pool, requeues, per_epoch) in [
        (1, "2 by its own node", "[6, 9, 6]"),
        (2, "1 by its own node", "[4, 4, 6]"),
    ] {
        let line = out
            .lines()
            .find(|l| l.contains(&format!("gossip eclipse: pool {pool}")))
            .expect("eclipse report line");
        assert!(
            line.contains("registrations to peers: 0"),
            "pool {pool} registrations must reach no peer: {out}"
        );
        assert!(
            line.contains(&format!("after rollbacks: {requeues}, 0 by peers")),
            "pool {pool} must recover through its own node only: {out}"
        );
        assert!(
            line.contains(&format!("by epoch: {per_epoch}")),
            "pool {pool} must forge in every epoch: {out}"
        );
    }
}

// ---- Issue #122: gossip candidate peer sets (topo=) ----

/// The mesh topology must reproduce the pre-#122 default model
/// byte-for-byte: adjacency lists are built in index order, so the
/// recipient sets, the fanout draw consumption and the report are all
/// unchanged. This is the control gate every topology pin rests on.
#[test]
fn topo_mesh_reproduces_the_default_model_byte_for_byte() {
    let plain = run(&["pools=10", "epochs=2", "watch=1"]);
    let mesh = run(&["pools=10", "epochs=2", "watch=1", "topo=mesh"]);
    assert!(
        mesh.contains("gossip topology: mesh"),
        "topo=mesh must state the model: {}",
        mesh
    );
    // Everything but the conditional topology line must be identical.
    let stripped: Vec<&str> = mesh
        .lines()
        .filter(|l| !l.starts_with("gossip topology:"))
        .collect();
    assert_eq!(plain.lines().collect::<Vec<_>>(), stripped);
}

/// A ring topology bounds registration gossip to topological
/// neighbours — on a 10-cycle pool 1's three submissions reach exactly
/// 2 neighbours each (6 deliveries, down from 27 on the mesh) — while
/// the honest chain outcome is unchanged: same chain length, rollbacks,
/// common-prefix depth and per-epoch blocks as the mesh control. The
/// re-submission count rises (0 -> 8): under the mesh, peer gossip
/// pre-delivers registrations into a rolling-back node's pending set
/// and suppresses the rollback re-queue (#102's mechanism); on the
/// ring fewer peers hold them, so more re-queues slip through.
#[test]
fn ring_topology_bounds_gossip_and_keeps_the_honest_outcome() {
    let out = run(&["pools=10", "epochs=3", "watch=1", "topo=ring:1"]);
    assert!(out.contains("common prefix at depth 20: held"), "{out}");
    assert!(out.contains("honest chain length: 323 blocks"), "{out}");
    assert!(
        out.contains("honest rollbacks: 75 total, deepest 1"),
        "{out}"
    );
    assert!(
        out.contains("registrations re-submitted after rollbacks: 8"),
        "the ring's suppressed re-queues must surface: {out}"
    );
    let topo_line = out
        .lines()
        .find(|l| l.starts_with("gossip topology:"))
        .expect("topology report line");
    assert!(
        topo_line.contains("ring k=1")
            && topo_line.contains("10 links, mean degree 2.00")
            && topo_line.contains("largest connected component 10 of 10 nodes, isolated: 0"),
        "topology line must state the realised graph: {topo_line}"
    );
    let gossip_line = out
        .lines()
        .find(|l| l.contains("gossip deliveries of pool 1 registrations"))
        .expect("gossip report line");
    assert!(
        gossip_line.contains("deliveries of pool 1 registrations to peers: 6"),
        "pool 1's 3 submissions x 2 ring neighbours = 6 deliveries: {out}"
    );
    assert!(
        gossip_line.contains("by epoch: [9, 18, 10]"),
        "pool 1 must forge in every epoch as on the mesh: {out}"
    );
}

/// The random topology is a pure function of (seed, config): the same
/// seed realises the same graph byte-identically, different seeds
/// realise different graphs — and every realised graph here is
/// connected, so chain outcomes match their own-seed controls.
#[test]
fn rand_topology_is_deterministic_and_seed_dependent() {
    let a = run(&["pools=10", "epochs=3", "watch=1", "topo=rand:3", "seed=0"]);
    let b = run(&["pools=10", "epochs=3", "watch=1", "topo=rand:3", "seed=0"]);
    assert_eq!(a, b, "the same seed must realise the same run");
    assert!(a.contains("common prefix at depth 20: held"), "{a}");
    assert!(a.contains("honest chain length: 323 blocks"), "{a}");
    let line0 = a
        .lines()
        .find(|l| l.starts_with("gossip topology:"))
        .expect("topology report line");
    assert!(
        line0.contains("14 links, mean degree 2.80")
            && line0.contains("largest connected component 10 of 10 nodes, isolated: 0"),
        "seed=0 must realise the pinned graph: {line0}"
    );
    // seed=1 realises a different graph and a different chain outcome
    // (its own control's): 357 blocks, [6, 14, 18] per epoch.
    let c = run(&["pools=10", "epochs=3", "watch=1", "topo=rand:3", "seed=1"]);
    let line1 = c
        .lines()
        .find(|l| l.starts_with("gossip topology:"))
        .expect("topology report line");
    assert!(
        line1.contains("19 links, mean degree 3.80"),
        "seed=1 must realise a different graph: {line1}"
    );
    assert!(c.contains("honest chain length: 357 blocks"), "{c}");
    assert!(c.contains("common prefix at depth 20: held"), "{c}");
}

/// `topo=` composes with `eclipse=`: an eclipsed node's gossip is cut
/// structurally (0 deliveries) no matter what its candidate set is,
/// and the rest of the network runs on the topology. The per-pool
/// figures match the mesh-eclipse run exactly ([9, 18, 10], 1 own-node
/// re-queue); the all-pool re-submission count reflects the ring (9).
#[test]
fn eclipse_and_topology_compose_the_cut_is_structural() {
    let out = run(&[
        "pools=10",
        "epochs=3",
        "watch=1",
        "eclipse=1",
        "topo=ring:1",
    ]);
    assert!(out.contains("common prefix at depth 20: held"), "{out}");
    assert!(out.contains("honest chain length: 323 blocks"), "{out}");
    let gossip_line = out
        .lines()
        .find(|l| l.contains("gossip eclipse: pool 1"))
        .expect("eclipse report line");
    assert!(
        gossip_line.contains("deliveries of pool 1 registrations to peers: 0"),
        "the eclipse cut is structural, topology adds nothing on top: {out}"
    );
    assert!(
        gossip_line.contains("after rollbacks: 1 by its own node, 0 by peers"),
        "pool 1 recovers through its own node only: {out}"
    );
    assert!(
        gossip_line.contains("by epoch: [9, 18, 10]"),
        "pool 1 must forge in every epoch: {out}"
    );
    assert!(
        out.contains("registrations re-submitted after rollbacks: 9"),
        "the ring's suppressed re-queues must surface: {out}"
    );
}

// ---- Issue #162: topology-bound honest block propagation (blocktopo=) ----

/// `blocktopo=mesh` must reproduce the default model byte-for-byte: the
/// mesh is the default block channel (direct delivery to every other
/// node, no relay), so the report gains no line at all. This is the
/// control gate every blocktopo pin rests on.
#[test]
fn blocktopo_mesh_reproduces_the_default_model_byte_for_byte() {
    let plain = run(&["pools=10", "epochs=2", "watch=1"]);
    let mesh = run(&["pools=10", "epochs=2", "watch=1", "blocktopo=mesh"]);
    assert_eq!(plain, mesh);
}

/// Under `blocktopo=ring:1` the honest block channel is the ring: the
/// leader's block goes to its two topological neighbours only, and each
/// recipient relays it once on first genuine acceptance (arriving `delay`
/// slots later). Observed at seed 0, pools=10 epochs=3 watch=1 (the
/// gossip-topology.md settings): 742 first-hop and 3339 relayed
/// deliveries; the honest chain shortens (323 -> 296) and rollback
/// pressure rises (75 -> 259, deepest 3) because blocks arrive on stale
/// tips more often — yet the common prefix at depth 20 holds.
/// Registration gossip is untouched: pool 1's 27 mesh deliveries match
/// the control run.
#[test]
fn blocktopo_ring_bounds_the_block_channel() {
    let out = run(&["pools=10", "epochs=3", "watch=1", "blocktopo=ring:1"]);
    assert!(out.contains("common prefix at depth 20: held"), "{out}");
    assert!(out.contains("honest chain length: 296 blocks"), "{out}");
    assert!(
        out.contains("honest rollbacks: 259 total, deepest 3"),
        "{out}"
    );
    let bt = out
        .lines()
        .find(|l| l.starts_with("block topology:"))
        .expect("block topology report line");
    assert!(
        bt.contains("ring k=1")
            && bt.contains("10 links, mean degree 2.00")
            && bt.contains("largest connected component 10 of 10 nodes, isolated: 0")
            && bt.contains("first-hop deliveries 742, relayed deliveries 3339"),
        "the block channel must state the realised graph and counts: {bt}"
    );
    let gossip_line = out
        .lines()
        .find(|l| l.contains("gossip deliveries of pool 1 registrations"))
        .expect("gossip report line");
    assert!(
        gossip_line.contains("deliveries of pool 1 registrations to peers: 27"),
        "registration gossip stays on the default mesh: {out}"
    );
}

/// The block graph is a pure function of (seed, config): `rand:3`
/// realises exactly the registration-topology baseline's graph for the
/// same run nonce — seed 0: 14 links, mean degree 2.80; seed 1: 19
/// links, mean degree 3.80 — while the block channel's counters track
/// the realised graph (bench/results/block-topology.md).
#[test]
fn blocktopo_rand_graph_is_a_pure_function_of_seed_and_config() {
    let s0 = run(&["pools=10", "epochs=3", "watch=1", "blocktopo=rand:3"]);
    assert!(
        s0.contains("rand deg=3")
            && s0.contains("14 links, mean degree 2.80")
            && s0.contains("first-hop deliveries 987, relayed deliveries 5606"),
        "seed 0 block graph: {s0}"
    );
    assert!(s0.contains("honest chain length: 296 blocks"), "{s0}");
    assert!(
        s0.contains("honest rollbacks: 124 total, deepest 2"),
        "{s0}"
    );
    let s1 = run(&[
        "pools=10",
        "epochs=3",
        "watch=1",
        "seed=1",
        "blocktopo=rand:3",
    ]);
    assert!(
        s1.contains("19 links, mean degree 3.80")
            && s1.contains("first-hop deliveries 1487, relayed deliveries 9755"),
        "seed 1 block graph: {s1}"
    );
    assert!(s1.contains("honest chain length: 336 blocks"), "{s1}");
    assert!(
        s1.contains("honest rollbacks: 115 total, deepest 2"),
        "{s1}"
    );
}

/// `blocktopo=` covers the honest block-delivery path only; combined
/// with an adversary it exits 2 with a clear message rather than
/// silently claiming coverage it does not have (the adversary modes
/// publish and release blocks on their own paths).
#[test]
fn blocktopo_rejects_adversary_modes() {
    let out = Command::new(env!("CARGO_BIN_EXE_netsim"))
        .args(["pools=10", "epochs=1", "adv=0.3", "blocktopo=ring:1"])
        .output()
        .expect("run netsim");
    assert_eq!(out.status.code(), Some(2));
    let msg = String::from_utf8(out.stderr).unwrap();
    assert!(
        msg.contains("covers the honest block-delivery path only"),
        "the rejection must state why: {msg}"
    );
}

/// `blocktopo=mesh` is the default model, so unlike ring/rand it stays
/// allowed with an adversary and reproduces the absent-flag report;
/// and a malformed blocktopo value is refused under its own flag name,
/// not `topo=`'s (the adjacency builder is shared).
#[test]
fn blocktopo_mesh_with_adversary_is_the_default_and_errors_name_the_flag() {
    let plain = run(&["pools=10", "epochs=1", "adv=0.3"]);
    let mesh = run(&["pools=10", "epochs=1", "adv=0.3", "blocktopo=mesh"]);
    assert_eq!(plain, mesh);
    let out = Command::new(env!("CARGO_BIN_EXE_netsim"))
        .args(["pools=10", "epochs=1", "blocktopo=ring:0"])
        .output()
        .expect("run netsim");
    assert_eq!(out.status.code(), Some(2));
    let msg = String::from_utf8(out.stderr).unwrap();
    assert!(
        msg.contains("blocktopo=ring:0 needs"),
        "the error must name blocktopo: {msg}"
    );
}

/// Issue #210: a malformed command line must exit 2 naming the
/// argument, never silently run the default (or a truncated, clamped
/// or shadowed) scenario whose numbers could then be published. One
/// representative per defect class; every case is refused before any
/// simulation work, so this stays fast.
#[test]
fn malformed_arguments_exit_2_instead_of_running_another_scenario() {
    let cases: &[(&[&str], &str)] = &[
        // Malformed numerics used to fall back to the default.
        (&["adv=0.3x"], "adv=0.3x"),
        (&["pools=abc"], "pools=abc"),
        (&["fin=yes"], "fin=yes"),
        // Unknown, duplicate, shapeless and empty tokens were dropped.
        (&["adversary=0.3"], "unknown argument adversary=0.3"),
        (&["pools=10", "pools=11"], "duplicate pools="),
        (&["pools"], "expected key=value"),
        (&["pools="], "non-empty"),
        // Integers were read as f64 and cast.
        (&["pools=10.9"], "pools=10.9"),
        (&["delay=-1"], "delay=-1"),
        (&["seed=NaN"], "seed=NaN"),
        (&["epochs=inf"], "epochs=inf"),
        (
            &["seed=99999999999999999999999"],
            "seed=99999999999999999999999",
        ),
        (&["fin=0.5"], "fin=0.5"),
        // adv is a stake share: non-finite and out of [0, 1] refuse.
        (&["adv=NaN"], "adv=NaN"),
        (&["adv=inf"], "adv=inf"),
        (&["adv=-0.3"], "adv=-0.3"),
        (&["adv=1.5"], "adv=1.5"),
        // Malformed flags must not hide behind gating or shadowing.
        (&["fincert=abc"], "fincert=abc"),
        (&["eclipse=1", "watch=abc"], "watch=abc"),
        // Former panic-parsers now exit 2 in the same style.
        (&["miss=1"], "miss=1"),
        (&["late=x:2"], "late=x"),
        (&["pending=abc"], "pending=abc"),
        (&["fanout=2", "fanoutadv=2"], "mutually exclusive"),
        (&["seats=abc"], "seats=abc"),
        (&["seats=3"], "seats=3"),
        (&["eclipse=1,,2"], "eclipse="),
        // Silent clamps and pool indices naming no pool in the run.
        (&["round=0"], "round=0"),
        (&["hops=0"], "hops=0"),
        (&["eclipse=99"], "eclipse names pool 99"),
        (&["miss=99:2"], "miss names pool 99"),
        (&["watch=99"], "watch names pool 99"),
        // Degenerate sizes panicked (pools=0, adv with no honest pool)
        // or reported a run that never simulated a slot.
        (&["pools=0"], "pools=0"),
        (&["epochs=0"], "epochs=0"),
        (&["pools=1", "adv=0.3"], "at least 1 honest pool"),
        // miss/late epochs naming no submission in this run were inert
        // (late=<p>:0/:1 also underflowed the deadline arithmetic).
        (&["late=1:1"], "late=1:1"),
        (&["miss=1:99"], "miss=1:99"),
    ];
    for (args, needle) in cases {
        let out = Command::new(env!("CARGO_BIN_EXE_netsim"))
            .args(*args)
            .output()
            .expect("run netsim");
        assert_eq!(out.status.code(), Some(2), "{args:?} must exit 2");
        let msg = String::from_utf8(out.stderr).unwrap();
        assert!(
            msg.contains(needle),
            "{args:?}: expected {needle:?} in {msg:?}"
        );
        assert!(out.stdout.is_empty(), "{args:?} must print no report");
    }
}

/// Issue #210 control: valid commands are unchanged, and a
/// set-but-inert flag (`fincert=1`/`findesc=1` without `fin=1`) stays
/// allowed — bench scripts compose flags conditionally, and the
/// command is stated and reproducible either way. Only malformed
/// values refuse.
#[test]
fn valid_and_set_but_inert_arguments_still_run() {
    let plain = run(&["pools=3", "epochs=1"]);
    assert!(plain.contains("3 pools, 1 epochs"), "{plain}");
    let inert = run(&["pools=3", "epochs=1", "fincert=1", "findesc=1"]);
    assert_eq!(plain, inert);
}

/// Issue #210: `sim` positionals are strict — a malformed one used to
/// be dropped, shifting the rest (`sim abc 6` ran 6 pools), and extras
/// were ignored.
#[test]
fn sim_malformed_positionals_exit_2() {
    for args in [
        &["abc", "6"][..],
        &["8", "6.5"],
        &["-1"],
        &["8", "6", "5"],
        &["0"],
        &["3", "0"],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_sim"))
            .args(args)
            .output()
            .expect("run sim");
        assert_eq!(out.status.code(), Some(2), "{args:?} must exit 2");
        assert!(out.stdout.is_empty(), "{args:?} must print no report");
    }
}

#[test]
fn pending_zero_exits_2_instead_of_running_without_a_queue() {
    // Issue #347: pending=0 is degenerate like pools=0/hops=0 — a
    // pressure measurement with no queue measures nothing, and the
    // pressure line's labels would be false.
    let out = Command::new(env!("CARGO_BIN_EXE_netsim"))
        .args(["epochs=2", "pending=0"])
        .output()
        .expect("run netsim");
    assert_eq!(out.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("pending=0"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
