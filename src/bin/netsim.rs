//! Network simulator: every pool runs its own node and chain selection,
//! blocks arrive after a network delay, and one pool may be an adversary.
//!
//!     cargo run --release --bin netsim -- pools=10 epochs=3 delay=2 adv=0.3 mode=withhold
//!
//! The simulators do not rotate block-KES keys, so a run is bounded by
//! one key's lifetime (issue #351): at `Params::small()` that is
//! 64 periods x 300 slots = 19,200 slots, exactly 8 epochs, and a
//! longer request is refused up front rather than simulated in part.
//!
//! `kes` picks the block-signing construction: `hash` (default),
//! `anchored`
//! (SPEC §7b: headers carry only the slot half of the hash-KES signature;
//! each pool offers next period's anchor at the start of every KES period,
//! and a forger carries every known anchor its own branch lacks — under
//! the default `anchors=global`; under `anchors=relay` a forger carries
//! only the anchors its own node holds, see below) or `mldsa`.
//!
//! `adv` is the adversary's stake fraction (0 disables it). `k` is every
//! node's rollback limit (default: the protocol's `security_param`, 20).
//! `settle` is the depth at which the simulator checks common prefix
//! (default `k`), on every slot of the run:
//!
//! * no honest node ever rolls back more than `settle` blocks, and
//! * for every pair of honest nodes, one's chain minus its last `settle`
//!   blocks is a prefix of the other's.
//!
//! `seed` varies the genesis nonce, so the leader schedule, for repeat runs.
//! `mode` picks the adversary's strategy:
//!
//! * `withhold` (default): the private-chain attack. Fork from the best tip
//!   it knows, extend a private chain while ignoring honest blocks, and
//!   release it all once it is longer than every honest node's chain and
//!   the honest chain has grown at least `target` blocks past the fork
//!   (default `min(settle + 1, k)`), so honest nodes must roll back that
//!   far to follow it. Released blocks arrive in one slot, faster than
//!   honest blocks. It restarts from the honest tip when it falls
//!   `give_up` blocks behind (default 3), or when the honest chain is more
//!   than `k` blocks past the fork, since nodes would refuse that reorg.
//! * `equivocate`: forge two different blocks for every slot it leads and
//!   show each half of the network a different one. Gossip catches up a few
//!   slots later and shows everyone both, so chain selection has to resolve
//!   the fork. This needs a second copy of the adversary's keys (the `twin`
//!   below): the hash KES refuses to sign one slot twice, so a single key
//!   copy cannot equivocate — a real equivocator must clone its key state,
//!   which is exactly the forward-security failure KES is meant to punish.
//! * `coordinate`: the coordinating equivocator. It splits the network into
//!   two halves by node index and, for every slot it leads, forges one block
//!   on each half's own current tip, so each half keeps building on the
//!   adversary's branch for that half instead of converging on one twin.
//!   Its block reaches its own half after the normal delay and the other
//!   half only `cross` slots later (default 200): the adversary times the
//!   release of its own blocks, and honest blocks built on a twin are
//!   unusable by the other half until the twin itself arrives, so the fork
//!   persists for the whole cross window.
//! * `grind`: nonce grinding by selective publication. Before the nonce
//!   cutoff, the adversary prices each block it could publish: its iVRF key
//!   for next epoch is already committed (rule 7.1) and its stake is already
//!   snapshotted (rule 7.0), so the epoch nonce is the only lever left. It
//!   publishes only if including its nonce contribution does not cost it
//!   leader slots next epoch, and drops the block otherwise.
//! * `lam`: lookahead-aware withholding (Cai, ePrint 2025/1428; threat
//!   model A7). Once the epoch nonce is fixed, the adversary can enumerate
//!   *its own* leader slots for the epoch — nobody else's — so at each
//!   epoch boundary it plans the whole epoch from its fork-base state:
//!   every pair of its own slots is a candidate withholding segment
//!   (fork at the first, withhold every own block up to the second,
//!   release there), weighted by the honest blocks the release would be
//!   expected to displace — the window length times the expected honest
//!   block rate, itself derived from the adversary's own observed rate
//!   and the public stake split — and feasible only when its own blocks
//!   in the window strictly exceed that expectation. Weighted interval
//!   scheduling picks the max-weight non-overlapping set. Outside a
//!   planned segment the adversary publishes immediately, like an honest
//!   pool; inside one it withholds, releasing the whole segment at its
//!   planned end slot (arriving in one slot, the same network advantage
//!   the private-chain release gets) or abandoning it under the
//!   withholder's give-up rules. The plan is recomputed at each epoch
//!   boundary, after each segment ends, and whenever the branch prefix
//!   it was computed against has drifted (the epoch nonce is
//!   branch-local in this prototype, so a late previous-epoch block can
//!   change the schedule the plan was built on). The plan is
//!   expectation-based: it prices honest production at its mean rate,
//!   so a planned segment can still lose — that is measured, not hidden.
//!
//! A block reaches other nodes at the start of slot `s + 1 + delay`, so
//! `delay=0` means the next slot.
//!
//! `fin=1` adds a GRANDPA-style finality gadget with real post-quantum
//! votes (`tesseract::vote`, hash KES). Every `round` slots (default 20)
//! each pool votes for the block `vdepth` blocks behind its tip (default
//! 2); votes travel with the same delay as blocks and every recipient
//! verifies them. A node finalizes the highest block whose voters — a
//! vote for a descendant counts for every ancestor — hold more than 2/3
//! of stake, among the last three rounds' votes; its chain selection then
//! never leaves that block (`ChainStore::finalize`). The simulator reports
//! finality safety (no two honest nodes ever finalize conflicting blocks,
//! checked every slot) and the finality lag. Under `mode=coordinate` the
//! adversary also equivocates its votes: each network half gets a vote
//! for its own branch, the second signed by a cloned vote key, and the
//! other half sees it only after the `cross` window. Honest nodes count
//! a seat's first vote per round; a later verified vote for a different
//! block increments the equivocation counter, without retaining the pair
//! as portable evidence. With full votes rather than a compact
//! certificate: ALBA certificates need committees far larger than
//! `pools`, so this tests the voting rule, not certificate sizes.
//!
//! `fincert=1` (with `fin=1`) replaces that tally at the finality
//! decision only: a block finalizes only when a Telescope certificate
//! built from one round's votes *for that exact block* verifies
//! (`vote::prove_telescope` / `vote::verify_telescope`). The stake
//! trigger is unchanged — a certificate is attempted only for a block
//! whose exact-target votes in that round hold more than 2/3 of stake —
//! but descendant votes no longer count toward ancestors, so the
//! certificate path is strictly pickier about which block it can
//! finalize. Vote transport and casting are unchanged: every node
//! still receives every vote and builds the certificate from its own
//! collection; what changes is the finality *evidence* a decision
//! rests on (the report gives the mean evidence bytes per
//! finalization for both paths). The Telescope parameters are chosen
//! at startup for the actual committee — `n_f = (pools - 1) / 3`
//! adversarial seats, `n_p` the rest, the strongest soundness
//! `vote::choose_telescope` can satisfy at 20-bit model reliability —
//! and the achieved model soundness is printed in the report: at
//! `pools = 10` it is a toy figure, not the production target, and the
//! soundness argument remains the union bound labelled Gap in
//! `docs/SPEC.md` §12.
//!
//! `finsv=1` (with `fin=1`) is the ShortVote variant of `fincert=1`:
//! the certificate is built from `ShortVote`s (PR #41) and verified
//! against per-seat period anchors registered at startup from each
//! seat's vote key (`vote::AnchorBook`, first valid anchor wins —
//! here every seat's anchor is registered before slot 0, an
//! idealisation of the ledger registration a deployment would carry
//! in blocks). Vote casting and transport still carry full votes;
//! only the certificate's votes shrink. The report labels the
//! evidence line `telescope certificate (short votes)` so the two
//! certificate paths cannot be confused.
//!
//! `findesc=1` (with `fincert=1` or `finsv=1`) puts GRANDPA's ancestor
//! rule into the certificate: the node certifies the highest block whose
//! supporters — seats whose round vote is for it or for a descendant, in
//! the node's own block store — hold more than 2/3 of stake (the same
//! block the tally path picks), and the certificate's ballots are those
//! votes, each carried with the block it signs (`vote::Support`). The
//! verifier checks each signature on its own block and that the block
//! descends from the target; the Telescope hashes stay keyed by the
//! target, so a seat cannot grind its choice of descendant. Each seat
//! still has one vote per round (its one-time key), so a seat counts at
//! most once. The report labels the evidence `(descendant support)`.
//!
//! `peras=1` runs the same votes through Ouroboros Peras instead of
//! the finality gadget (the two are alternatives here; `fin` wins if
//! both are set). A block whose round votes reach a quorum — 3/4 of
//! stake, Peras's threshold, against the gadget's 2/3 — is *certified*
//! in the observing node's view: the node records a boost of `boost`
//! (default 15, the CIP-140 example value) for it, and chain selection
//! follows chain *weight* (length + boosts, `ChainStore::chain_weight`)
//! from then on. Unlike the gadget, certification never pins a block:
//! a heavier rival can still displace a certified block's chain,
//! subject to `k`. A round in which a node observes no quorum puts
//! that node into cooldown for `cooldown` rounds (default 3): it
//! neither votes nor certifies, Peras's fall-back to plain Praos while
//! the network is unsettled. Simplifications, stated plainly: every
//! pool votes every round (no committee sortition — with `pools`
//! this small the committee is everyone), support counts votes for
//! the exact target block only (Peras votes name one block; the
//! gadget's ancestor counting is not Peras), a round is evaluated at
//! the next round boundary (all its votes have long arrived at these
//! delays), and certificates are not carried in blocks — a node's
//! boost view is exactly the certificates its own delivered votes
//! formed. The adversary's vote equivocation under `mode=coordinate`
//! applies unchanged, so each half can be shown a different "quorum".
//!
//! Settlement latency is measured, not just common prefix: a block is
//! *settled* at the first slot where every honest node holds it in its
//! chain with at least `settle` blocks on top of it. Under `peras=1` a
//! block is also *cert-settled* at the first slot where every honest
//! node holds it and, in each node's own view, it is either settled as
//! above or carries a recorded certificate boost — Peras's claim is
//! exactly that certification settles a block long before it is
//! `settle` deep. Under `fin=1` a block is *fin-settled* at the first
//! slot where every honest node's finalized block is that block or one
//! of its descendants — the gadget's claim is the same shape: a 2/3
//! vote finalizes a block long before it is `settle` deep, and unlike
//! depth settlement or a Peras certificate, finalization is meant to
//! be irreversible. The report gives mean/median/max latency
//! (settlement slot minus the block's own slot) over the blocks of the
//! final honest chain, plus how many of them the fast path (certificate
//! or finalization) settled before depth did. Fin-settled is the
//! simulator's operational definition — every honest node has finalized
//! a descendant — not a proof that no conflicting finalization exists;
//! that is what the finality-safety check above is for.
//!
//! Registrations travel in block bodies, not out of band: at each epoch
//! boundary every pool's iVRF commitment for two epochs ahead is submitted
//! to its own node's mempool and gossiped to every peer, arriving after
//! `delay` slots. Each node has its own mempool (issue #76): a block
//! forged while a registration pending in the forger's own mempool can
//! still settle (rule 7.1: a stability window before the target's previous
//! epoch starts) carries that node's whole pending set. A node's mempool
//! records a block's registrations as in-flight when the block enters
//! that node's chain store — the forger at forge time, every other node
//! on delivery — so inclusion drains only the mempools of nodes that
//! have seen the block. A registration therefore lands only on branches
//! that include a carrying block, and if that block rolls back in a
//! node's chain, only that node's mempool re-broadcasts the registration
//! (see `tesseract::mempool`), re-gossiping it to peers — unless it also
//! landed on the chain that replaced the block. A registration
//! re-submitted after its settlement window has closed is lost, and the
//! pool does not lead in that epoch. The
//! equivocating adversary's rival block carries the same registrations in
//! reverse order plus a payload the original does not have, so the two
//! bodies differ in every slot it leads — with no registration in flight
//! the payload alone makes the rival a second, different block.
//!
//! `miss=<pool>:<epoch>` models the SPEC §12 key-storage failure: that
//! pool's commitment for that epoch is never submitted to the mempool
//! (the pool still prepares its iVRF key locally — what is lost is the
//! registration). The commitment therefore lands on no branch, every
//! block the pool forges in that epoch is invalid against its parent
//! state and never published, and the report counts the pool's blocks
//! in that epoch on the final honest chain (zero) against the other
//! pools' (nonzero).
//!
//! `late=<pool>:<epoch>` models the neighbouring SPEC §12 forks case:
//! the pool submits its commitment only shortly before rule 7.1's
//! window closes (10 slots before the last on-time landing slot), so
//! the carrying block lands in the window's last slots, while a fork
//! can still displace it after the window has closed — in the pinned
//! scenario the carrier is a block on the withholder adversary's
//! private fork, which is abandoned once the honest chain outgrows
//! it, rolling the carrying block back after the deadline. The mempool then
//! re-broadcasts the commitment for real (the rollback scan above),
//! but the carrying filter never carries it again — a block landing
//! after the deadline would be invalid — so the commitment is lost
//! and the pool leads no valid block in that epoch, exactly as if it
//! had never registered, except that the loss went through the
//! re-submission path. The report prints the landing slot, the
//! rollback slot and the deadline so the ordering is checkable.
//!
//! `eclipse=<pool>` (or `eclipse=<p1>,<p2>`, issue #100) models the
//! gossip-layer eclipse of SPEC §12: each named pool's node never
//! gossips its submissions or rollback re-queues to
//! peers, and drops all inbound registration gossip. Block propagation
//! is unaffected — a registration carried in a block body still reaches
//! every node with the block, and every node that saw a block roll back
//! re-queues its registrations independently (issue #76) — so the
//! eclipse cuts only the mempool-to-mempool path. The report counts
//! gossip deliveries of the eclipsed pool's registrations to peers
//! (zero under eclipse; the same run without `eclipse=` shows what was
//! cut), the re-queues of its registrations split by its own node vs
//! peers, its invalid blocks, and its blocks on the final honest chain
//! per epoch.
//!
//! `anchors=relay` (with `kes=anchored`) models KES period-anchor
//! delivery per node instead of through the global known-anchor list
//! (issue #87): at the start of each KES period every pool submits its
//! next-period anchor to its own node's mempool, and it gossips to
//! peers like any registration, arriving after `delay` slots; a forger
//! carries the anchors its own node holds (its mempool's pending set)
//! that its branch lacks. The default `anchors=global` reproduces the
//! original model exactly — one global list offered to every forger —
//! and is the control the relay model is measured against.
//!
//! `aeclipse=<pool>` (or `aeclipse=<p1>,<p2>`, issue #100; implies
//! `anchors=relay`) extends the gossip
//! eclipse to the anchor path: that pool's period anchors never leave
//! its own node through gossip — neither its period-boundary
//! submissions nor its rollback re-queues are gossiped out — while its
//! blocks still carry them and every other gossip path is untouched
//! (registration and block gossip unchanged). This is the cut SPEC
//! §12 'Forks' still idealised before issue #87. It bites structurally
//! where the registration eclipse did not: a header is validated
//! against the state *before* the carrying block's own registrations
//! apply (SPEC §7b, §12), so a pool's first header of a period can
//! only validate once an *earlier* block on the branch carried its
//! anchor — its own blocks in the previous period's post-boundary
//! window are the only carriers once its gossip is cut. A pool that
//! leads no slot in that window forgoes the whole next period: every
//! header it forges was invalid for want of its own anchor and was
//! never published. Self-anchoring headers (SPEC §7b) end that
//! lockout: a header whose anchor is not on its branch carries the
//! full signature and registers the anchor itself, and the report
//! counts those headers. The report counts gossip deliveries of the watched
//! pool's anchors (zero under eclipse except peer rollback re-queues),
//! the re-queues split by its own node vs peers, headers rejected for
//! a missing anchor on delivery (counted, not panicked on: a node
//! rejects a block its branch cannot validate), and the pool's blocks
//! on the final honest chain per epoch.
//!
//! `fanout=<f>` bounds peer selection (issue #90): each gossip send
//! event — an initial submission or a rollback re-gossip — delivers
//! the registration to at most `f` peers instead of every peer. The
//! recipients are picked deterministically from the run seed (a
//! splitmix64 stream, partial Fisher–Yates), so the same seed and
//! arguments always reach the same peers. Peers not reached by gossip
//! can still learn a registration from a block body that carries it.
//! Anchor gossip under `anchors=relay` takes the same path, so the
//! bound and `eclipse=` apply to it too. With `fanout` absent (or `f` at least the peer count) the send
//! reaches every peer in the original order and the run is unchanged.
//! The report prints the bound and the total number of registration
//! gossip deliveries scheduled, but only when `fanout` is set.
//!
//! `fanoutadv=<f>` keeps that bound but replaces the seeded recipient
//! choice with adversarial selection (issue #113): each send still
//! reaches `min(f, eligible)` peers, but the recipients are the ones
//! that minimise distinct new holders of the gossiped registration —
//! peers whose pending set already holds the registration's identity
//! come first (index order), remaining slots go to non-holders (index
//! order). The choice is a pure function of mempool state and consumes
//! no random draws, so runs stay reproducible from seed and config;
//! the uniform path above is untouched and its outputs byte-identical.
//! Mutually exclusive with `fanout`; the report line is printed only
//! when the flag is set.
//!
//! `fanoutknow=<f>` strengthens that adversary (issue #124): the same
//! bound, but the recipient preference ranks every eligible peer by
//! everything the sender's local view knows about the registration —
//! settled holders first (a block on the peer's own chain already
//! carries the registration), then peers with a copy already in
//! flight to them, then pending-set holders (the `fanoutadv=` class),
//! then fresh peers; index order inside each class, no random draws.
//! At the relay re-send decision point the in-flight set is the
//! snapshot of the gossip queue at the start of the slot's delivery
//! phase, so copies being delivered in the same slot count as in
//! flight (the adversary-favouring reading). Mutually exclusive with
//! both `fanout` and `fanoutadv`; with `f` at least the peer count
//! the send is unbounded and the run is unchanged, as with the other
//! two flags.
//!
//! `pending=<n>` puts every node's mempool under a non-default pending-set
//! bound (`Mempool::with_capacity`), so SPEC §12's eviction policy — an
//! implementation choice, not a security proof — can be measured at scale
//! instead of assumed (issue #93). The flag is absent by default
//! (MAX_PENDING = 1,024); n at or above the default clamps to it, so
//! such a run reproduces the default behaviour exactly. With the flag
//! set, the report adds one line with the run's eviction totals split by
//! kind (unprotected fresh submission vs the protected re-broadcast
//! fallback) and the fresh submissions the bound refused because every
//! pending entry was a re-broadcast. Gossip delivery is bounded only
//! when `fanout=<f>` is set (issue #90); with `fanout` absent it stays
//! unbounded, so any node's queue can still be pressured by any
//! submission: the pending bound is the only defence this simulator
//! models.
//!
//! `hops=<h>` replaces the single-hop registration gossip with a relay
//! model (issue #95): the originating send — an epoch-boundary
//! submission or a rollback re-gossip — is hop 1, reaching each
//! recipient `delay` slots after the send; a recipient of a hop-k
//! delivery with k < h re-sends the registration to its own peers,
//! arriving `delay` slots later (hop k+1), so a registration advances
//! one hop per delay step and dies after h send events. A node re-sends
//! a registration it did not originate at most once per propagation —
//! the first time it receives a copy in flight (keyed on the mempool's
//! registration identity) — and a rollback re-gossip starts a fresh
//! propagation with a fresh hop budget. Relay sends take the same
//! recipient rule as originating sends, so `fanout=<f>` bounds relay
//! sends too, and `eclipse=<pool>` still cuts both directions: the
//! eclipsed node is never a recipient and never relays. With `hops`
//! absent, or `h` = 1, no re-send ever fires and the run is unchanged
//! (pinned by a regression test); with `fanout` absent the fully
//! connected mesh already reaches every node from the originating send,
//! so relay copies are duplicates the mempool dedupes and chain
//! outcomes are unchanged at any h — what changes is the delivery
//! count (printed only when `hops` is set) and, under `fanout=<f>`,
//! the reachability of nodes the direct send missed, which now learn
//! by relay instead of waiting for a block body to carry them.
//!
//! `topo=<mode>` models the candidate peer set itself (issue #122;
//! SPEC §12 'Forks' — until now every gossip packet restricted who is
//! picked, when or how often a copy moves, but the eligible set was
//! always the full mesh): `topo=ring:<k>` makes node i's topological
//! neighbours i±1..i±k (mod n); `topo=rand:<deg>` makes each unordered
//! pair {i,j} a link with probability deg/(n−1), the draw being the
//! first 4 bytes of h("netsim/topo", [nonce, i, j]) read as u32 below
//! round(deg/(n−1)·2^32) — derived from the run nonce, never from the
//! splitmix64 stream, so fanout selection stays reproducible from
//! (seed, config) and the topology is a pure function of the run.
//! Every registration-gossip send — originating, relay hop, rollback
//! re-gossip — then reaches only `from`'s topological neighbours
//! (minus sender and eclipsed nodes); `fanout=`/`fanoutadv=` bound
//! selection within that set, `eclipse=`/`aeclipse=` cut on top of it.
//! Block propagation stays uniform and topology-free (the same scope
//! convention as `fanout=`/`eclipse=`/`hops=`). A disconnected
//! topology is a result, not an error: registrations cannot reach
//! nodes outside their component except through block bodies, and the
//! report (printed only when `topo` is set) states the largest
//! connected component and the isolated-node count. With `topo` absent
//! the run is the full mesh, byte-identical (pinned by a regression
//! test).
//!
//! `blocktopo=<mode>` (issue #162) makes the honest block channel
//! topology-bound with the same grammar and adjacency construction:
//! the leader's block reaches only its topological neighbours (hop 1,
//! `1 + delay` slots after forging), and a node that first genuinely
//! accepts a block relays it once to its neighbours excluding the
//! sender (`delay` slots after acceptance); blocks awaiting a parent,
//! duplicates and rejections are not relayed. `blocktopo=mesh` (or
//! absent) is the default direct-delivery model, byte-identical
//! (pinned by a regression test); the report line prints only under a
//! ring/rand graph. Adversary modes publish and release blocks on
//! their own paths and are not modelled: a ring/rand `blocktopo=` with `adv>0`
//! exits 2 (`blocktopo=mesh` is the default model and stays allowed) (bench/results/block-topology.md).

use std::collections::{HashMap, HashSet};

use tesseract::block::{Block, Registration};
use tesseract::chain::{Added, ChainStore, FinalizeError};
use tesseract::forge::Forger;
use tesseract::genesis::pool_seed;
use tesseract::hash::{h, Hash};
use tesseract::justification::Justification;
use tesseract::kes::KesSig;
use tesseract::ledger::{commitment_on_time, Ledger};
use tesseract::mempool::{self, Mempool, MAX_PENDING};
use tesseract::params::{KesScheme, Params};
use tesseract::vote::{self, Committee, ShortVote, Support, Vote};

const GENESIS: Hash = [0; 32];

struct VoteMsg {
    at: u64,
    to: usize,
    round: u64,
    vote: Vote,
    block: Hash,
}

/// One round's first votes as a node holds them: seat -> (voted block,
/// the vote itself). The certificate path builds from the votes, so
/// they are kept, not just their targets.
type RoundVotes = HashMap<u32, (Hash, Vote)>;

/// True if `a` is `b` or an ancestor of it, over every block forged in the
/// run (all nodes' blocks together).
fn global_ancestor(all: &HashMap<Hash, Block>, a: &Hash, b: &Hash) -> bool {
    let mut h = *b;
    loop {
        if &h == a {
            return true;
        }
        if h == GENESIS {
            return a == &GENESIS;
        }
        match all.get(&h) {
            Some(blk) => h = blk.header.body.prev,
            None => return false,
        }
    }
}

/// What a forger on `view` puts in its block: its own node's pending
/// set, plus every known KES period anchor that has not landed on this branch.
/// Anchors are tracked per branch, the way a node's mempool re-checks its
/// transactions against its own tip: a fork or partition that leaves an
/// anchor on one side only would otherwise stop the pool forging on the
/// other side for the whole period.
fn branch_regs(
    view: &Ledger,
    pending: &[Registration],
    anchors: &[Registration],
) -> Vec<Registration> {
    let mut out = pending.to_vec();
    out.extend(
        anchors
            .iter()
            .filter(|r| match r {
                Registration::Anchor { pool, anchor } => !view.has_anchor(pool, anchor),
                _ => false,
            })
            .cloned(),
    );
    out
}

/// What a forger on `view` puts in its block under `anchors=relay`
/// (issue #87): the node's own pending set — under the relay model the
/// mempools already hold the period anchors gossiped to this node —
/// minus the anchors this branch already carries. Unlike the global
/// known-anchor list, a forger can only carry anchors its own node
/// holds; under `aeclipse=<pool>` an eclipsed pool's anchors exist on
/// no other node's mempool, so only its own blocks can carry them.
fn relay_regs(view: &Ledger, pending: &[Registration]) -> Vec<Registration> {
    let mut out = pending.to_vec();
    out.retain(|r| {
        !matches!(
            r,
            Registration::Anchor { pool, anchor } if view.has_anchor(pool, anchor)
        )
    });
    out
}

/// The block a node votes for: `depth` blocks behind its tip.
fn vote_target(store: &ChainStore, depth: usize) -> Option<Hash> {
    let c = store.chain();
    (c.len() > depth).then(|| c[c.len() - 1 - depth])
}

/// The highest block, among those the node holds above its finalized
/// height, whose supporters hold more than 2/3 of `total` stake. A vote for
/// a block supports it and all its ancestors.
fn best_supported(
    store: &ChainStore,
    votes: &RoundVotes,
    stakes: &[u64],
    total: u64,
) -> Option<Hash> {
    let floor = store.finalized_height();
    let mut support: HashMap<Hash, u64> = HashMap::new();
    for (&seat, (target, _)) in votes {
        let mut h = *target;
        while h != GENESIS && store.height_of(&h).is_some_and(|ht| ht > floor) {
            *support.entry(h).or_default() += stakes[seat as usize];
            h = store.header(&h).unwrap().body.prev;
        }
    }
    support
        .into_iter()
        .filter(|(_, st)| 3 * *st > 2 * total)
        .max_by_key(|(h, _)| (store.height_of(h).unwrap(), std::cmp::Reverse(*h)))
        .map(|(h, _)| h)
}

struct Msg {
    at: u64,
    to: usize,
    /// The node the block was sent from (issue #162): the forger for an
    /// originating publish, the forwarding node for a relay copy. Under
    /// `blocktopo=` a first-receipt forward excludes the sender; the
    /// field is inert when the flag is absent.
    from: usize,
    /// Topological hop count of this copy (issue #177): 1 for a direct
    /// publish from the forger, one more than the hop of the copy a
    /// relaying node first accepted. Instruments the arrival-delay
    /// statistics only — it changes no delivery decision.
    hop: u32,
    block: Block,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Withhold,
    Equivocate,
    Grind,
    Coordinate,
    Lam,
}

/// The lookahead-aware adversary's plan for the rest of `epoch`, from
/// absolute slot `from`: weighted interval scheduling over its own
/// leader slots in that epoch, enumerated against `base` — the ledger
/// state at the fork base it would build on, which fixes the epoch
/// nonce and the rule-7.0 stake snapshot, hence its whole schedule.
/// An interval runs from one own slot to a later one (at least two own
/// blocks: a one-block "segment" displaces nothing); its weight is the
/// expected number of honest blocks in the window — window length in
/// slots times the expected honest block rate — and it is feasible
/// only when the adversary's own blocks in the window strictly exceed
/// that expectation, i.e. the private fork is expected to be longer
/// than the honest growth it must displace at release. The honest rate
/// is derived from the adversary's own observed rate for the epoch and
/// the public stake split, both inside its information set (issue #65,
/// step 1). Returns the chosen segments as `(first, last)` own slots,
/// in order.
fn lam_plan(
    forger: &Forger,
    base: &Ledger,
    epoch: u64,
    from: u64,
    params: &Params,
    alpha: f64,
) -> Vec<(u64, u64)> {
    let spe = params.slots_per_epoch;
    let start = epoch * spe;
    let mut view = base.clone();
    let mut own_all = 0u64;
    let mut own: Vec<u64> = Vec::new();
    for s in start..start + spe {
        if forger.check_leader(&mut view, s).is_some() {
            own_all += 1;
            if s >= from {
                own.push(s);
            }
        }
    }
    if own.len() < 2 || alpha <= 0.0 || alpha >= 1.0 {
        return Vec::new();
    }
    let honest_rate = (own_all as f64 / spe as f64) * (1.0 - alpha) / alpha;
    // Candidate intervals: (first own slot, last own slot, weight).
    let mut iv: Vec<(u64, u64, f64)> = Vec::new();
    for i in 0..own.len() {
        for j in i + 1..own.len() {
            let window = (own[j] - own[i] + 1) as f64;
            let expected_honest = window * honest_rate;
            if (j - i + 1) as f64 > expected_honest {
                iv.push((own[i], own[j], expected_honest));
            }
        }
    }
    if iv.is_empty() {
        return Vec::new();
    }
    iv.sort_by_key(|&(a, b, _)| (b, a));
    // p[k]: the last interval before k that does not overlap it.
    let p: Vec<Option<usize>> = (0..iv.len())
        .map(|k| (0..k).rev().find(|&m| iv[m].1 < iv[k].0))
        .collect();
    // best[k]: max total weight using intervals[0..=k].
    let mut best = vec![0.0f64; iv.len()];
    for k in 0..iv.len() {
        let with = iv[k].2 + p[k].map_or(0.0, |m| best[m]);
        let without = if k == 0 { 0.0 } else { best[k - 1] };
        best[k] = with.max(without);
    }
    let mut chosen = Vec::new();
    let mut k = iv.len() - 1;
    loop {
        let with = iv[k].2 + p[k].map_or(0.0, |m| best[m]);
        let without = if k == 0 { 0.0 } else { best[k - 1] };
        if with > without {
            chosen.push((iv[k].0, iv[k].1));
            match p[k] {
                Some(m) => k = m,
                None => break,
            }
        } else if k == 0 {
            break;
        } else {
            k -= 1;
        }
    }
    chosen.reverse();
    chosen
}

/// Every key the simulator accepts (issue #210). An unknown key is a
/// typo until proven otherwise — `adversary=0.3` must not quietly run
/// the honest scenario and publish its numbers.
const KNOWN_KEYS: &[&str] = &[
    "adv",
    "aeclipse",
    "anchors",
    "blocktopo",
    "boost",
    "cooldown",
    "cross",
    "delay",
    "eclipse",
    "epochs",
    "fanout",
    "fanoutadv",
    "fanoutknow",
    "fin",
    "fincert",
    "findesc",
    "finsv",
    "give_up",
    "hops",
    "k",
    "kes",
    "late",
    "miss",
    "mode",
    "pending",
    "peras",
    "pools",
    "prune",
    "round",
    "seats",
    "seed",
    "settle",
    "target",
    "topo",
    "vdepth",
    "watch",
];

/// Refuse a malformed command line in the style `topo=`/`prune=` already
/// used: a clear message naming the argument, exit 2. Issue #210: the
/// old `arg()` fell back to the default on any parse failure, so a
/// typo'd bench command could publish numbers for a scenario that
/// never ran.
fn bad_arg(msg: String) -> ! {
    eprintln!("{msg}");
    std::process::exit(2);
}

/// Issue #397: a well-formed count whose per-item `Vec` cannot exist
/// (a `Vec` holds at most `isize::MAX` bytes) used to panic with
/// capacity overflow, exit 101. Representability only, derived from
/// the element types the count sizes — no cap on merely large runs.
fn check_representable(name: &str, n: usize, elem: usize) {
    if elem > 0 && n > isize::MAX as usize / elem {
        bad_arg(format!(
            "{name}={n} — {n} items of {elem} bytes cannot fit a Vec"
        ));
    }
}

/// Issue #421: the exact integer stake split, computed once so
/// validation and registration cannot drift apart. Netsim divides a
/// fixed 1,000,000 units; a stated side that truncates to 0 used to
/// run anyway and publish a report for a different scenario (a tiny
/// positive `adv=` with a stakeless adversary, a near-one `adv=`
/// with stakeless honest pools, or more pools than units). Refuse
/// instead of redistributing remainders or rescaling the total,
/// either of which would quietly change measured scenarios. The
/// stated endpoints are not truncations: `adv=0` has no adversary
/// and `adv=1` is the caller's degenerate scenario. Returns
/// `(adversary stake, every other pool's stake)`; the adversary
/// stake is 0 when there is no adversary.
fn stake_split(n: usize, alpha: f64) -> (u64, u64) {
    const TOTAL: u64 = 1_000_000;
    if alpha == 0.0 {
        let per_pool = TOTAL / n as u64;
        if per_pool == 0 {
            bad_arg(format!(
                "pools={n} — per-pool stake truncates to 0 of {TOTAL} units"
            ));
        }
        return (0, per_pool);
    }
    let adversary = (alpha * TOTAL as f64) as u64;
    if adversary == 0 {
        bad_arg(format!(
            "adv={alpha} — adversary stake truncates to 0 of {TOTAL} units"
        ));
    }
    let honest = ((1.0 - alpha) * TOTAL as f64) as u64 / (n as u64 - 1);
    if alpha < 1.0 && honest == 0 {
        bad_arg(format!(
            "adv={alpha} at pools={n} — honest stake truncates to 0 units per pool of {TOTAL}"
        ));
    }
    (adversary, honest)
}

/// Collect `key=value` tokens strictly: a token without `=`, an empty
/// key or value, an unknown key, or a duplicate key all exit 2 rather
/// than being dropped or silently winning/losing in a `HashMap`.
fn parse_args() -> HashMap<String, String> {
    let mut args: HashMap<String, String> = HashMap::new();
    for a in tesseract::cli::args() {
        let Some((k, v)) = a.split_once('=') else {
            bad_arg(format!("argument {a:?} — expected key=value"));
        };
        if k.is_empty() || v.is_empty() {
            bad_arg(format!(
                "argument {a:?} — key and value must both be non-empty"
            ));
        }
        if !KNOWN_KEYS.contains(&k) {
            bad_arg(format!(
                "unknown argument {k}={v} (known keys: {})",
                KNOWN_KEYS.join(", ")
            ));
        }
        if let Some(prev) = args.insert(k.to_string(), v.to_string()) {
            bad_arg(format!("duplicate {k}= ({prev} and {v}) — give it once"));
        }
    }
    args
}

/// Parse an integer value strictly: fractions, negatives, `NaN`/`inf`,
/// trailing junk and overflow all exit 2. The old path read every
/// number as f64 and cast, truncating `pools=10.9`, saturating
/// `delay=-1` to 0 and turning `seed=NaN` into seed 0.
fn parse_int<T: std::str::FromStr>(key: &str, v: &str) -> T {
    v.parse()
        .unwrap_or_else(|_| bad_arg(format!("{key}={v} — expected a non-negative integer")))
}

fn arg_int<T: std::str::FromStr>(args: &HashMap<String, String>, key: &str, default: T) -> T {
    args.get(key).map_or(default, |v| parse_int(key, v))
}

fn opt_int<T: std::str::FromStr>(args: &HashMap<String, String>, key: &str) -> Option<T> {
    args.get(key).map(|v| parse_int(key, v))
}

/// A 0/1-style switch, parsed as a strict integer (`fin=yes` and
/// `fin=0.5` exit 2; any positive integer still means on). Callers
/// parse every switch eagerly, before gating: a set-but-inert flag
/// (`fincert=1` without `fin=1`) stays allowed, but a malformed one
/// must not hide behind a short-circuited `&&`.
fn arg_switch(args: &HashMap<String, String>, key: &str) -> bool {
    arg_int::<u64>(args, key, 0) > 0
}

/// A pool index must name a pool in this run: `eclipse=99` at
/// `pools=10` used to cut nothing and report the control as the
/// eclipse cell.
fn check_pool(key: &str, i: usize, n: usize) {
    if i >= n {
        bad_arg(format!("{key} names pool {i}, but pools={n}"));
    }
}

/// `miss=<pool>:<epoch>` / `late=<pool>:<epoch>`, strictly.
fn pool_epoch(
    args: &HashMap<String, String>,
    key: &str,
    n: usize,
    epochs: u64,
) -> Option<(usize, u64)> {
    args.get(key).map(|v| {
        let Some((p, e)) = v.split_once(':') else {
            bad_arg(format!(
                "{key}={v} — expected {key}=<pool>:<epoch>, e.g. {key}=1:2"
            ));
        };
        let pool: usize = parse_int(key, p);
        check_pool(key, pool, n);
        let epoch: u64 = parse_int(key, e);
        // Commitments enter the mempool two epochs ahead, so only
        // epochs 2..=epochs+1 are ever submitted in this run; anything
        // else named no submission and silently did nothing (and
        // `late=<p>:0`/`:1` underflowed the deadline arithmetic).
        if !(2..=epochs + 1).contains(&epoch) {
            bad_arg(format!(
                "{key}={v} — epoch must be 2..={} at epochs={epochs}",
                epochs + 1
            ));
        }
        (pool, epoch)
    })
}

/// The pool a registration belongs to, whichever kind it is.
fn reg_pool(reg: &Registration) -> Hash {
    match reg {
        Registration::Commitment { pool, .. }
        | Registration::OpCert { pool, .. }
        | Registration::Anchor { pool, .. } => *pool,
    }
}

/// The candidate peer set of registration gossip (issue #122): the
/// topological neighbours each node can gossip to, replacing the
/// implicit full mesh of SPEC §12. `mesh` (flag absent) is every other
/// node in index order — today's model, byte-identical.
struct Topo {
    /// The flag's mode, realised shape (links, mean degree) and
    /// connectivity (largest connected component — an isolated node
    /// counts as a component of one; a disconnected topology is a
    /// result, not an error, since registrations cannot reach nodes
    /// outside their component except through block bodies — and the
    /// isolated-node count), as stated in the report line.
    kind: String,
    /// adj[i] = node i's topological neighbours, index order.
    adj: Vec<Vec<usize>>,
    /// True for the full mesh (flag absent or `mesh`): every other node
    /// in index order — the default model, byte-identical.
    is_mesh: bool,
}

impl Topo {
    fn mesh(n: usize) -> Topo {
        let adj = (0..n)
            .map(|i| (0..n).filter(|&j| j != i).collect())
            .collect();
        Topo {
            kind: "mesh (every other node — the default model)".into(),
            adj,
            is_mesh: true,
        }
    }
}

/// Build the topology from the `topo=` flag (issue #122). Absent or
/// `mesh`: the full mesh, unchanged. `ring:<k>` (1 ≤ k < n): node i's
/// neighbours are i±1..i±k (mod n), undirected, duplicates collapsed
/// (k ≥ (n−1)/2 degenerates to the mesh). `rand:<deg>` (1 ≤ deg < n):
/// each unordered pair {i,j} is a link with probability deg/(n−1) —
/// the draw is the first 4 bytes of h("netsim/topo", [nonce, i, j])
/// read as u32, below round(deg/(n−1)·2^32) — derived from the run
/// nonce, never from the splitmix64 stream. Connectivity is computed
/// over the topology itself; the `eclipse=` cut applies on top at
/// registration send time only (it does not cut the block channel),
/// so it is not part of these figures. `label` names the flag in
/// error messages (`topo` or `blocktopo`).
fn build_topo(label: &str, flag: Option<&str>, n: usize, nonce: &Hash) -> Topo {
    enum Kind {
        Mesh,
        Ring(usize),
        Rand(usize),
    }
    let kind = match flag {
        None | Some("mesh") => Kind::Mesh,
        Some(v) => {
            let (name, arg) = v.split_once(':').unwrap_or_else(|| {
                eprintln!(
                    "{label}={v} — expected {label}=mesh, {label}=ring:<k> or {label}=rand:<deg>"
                );
                std::process::exit(2);
            });
            match name {
                "ring" => match arg.parse() {
                    Ok(k) => Kind::Ring(k),
                    Err(_) => {
                        eprintln!("{label}={v} — ring expects an integer k ({label}=ring:<k>)");
                        std::process::exit(2);
                    }
                },
                "rand" => match arg.parse() {
                    Ok(deg) => Kind::Rand(deg),
                    Err(_) => {
                        eprintln!("{label}={v} — rand expects an integer deg ({label}=rand:<deg>)");
                        std::process::exit(2);
                    }
                },
                other => {
                    eprintln!("unknown {label}={other} (mesh, ring:<k>, rand:<deg>)");
                    std::process::exit(2);
                }
            }
        }
    };
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut link = |i: usize, j: usize| {
        adj[i].push(j);
        adj[j].push(i);
    };
    let mut kind = match kind {
        Kind::Mesh => return Topo::mesh(n),
        Kind::Ring(k) => {
            if !(1..n).contains(&k) {
                eprintln!(
                    "{label}=ring:{k} needs 1 ≤ k < {n} (k ≥ (n−1)/2 degenerates to the mesh)"
                );
                std::process::exit(2);
            }
            let mut pairs: HashSet<(usize, usize)> = HashSet::new();
            for i in 0..n {
                for d in 1..=k {
                    let j = (i + d) % n;
                    pairs.insert((i.min(j), i.max(j)));
                }
            }
            for &(a, b) in &pairs {
                link(a, b);
            }
            format!(
                "ring k={k} — node i's topological neighbours are i±1..i±k (mod {n}), undirected"
            )
        }
        Kind::Rand(deg) => {
            if !(1..n).contains(&deg) {
                eprintln!("{label}=rand:{deg} needs 1 ≤ deg < {n} (deg = n−1 is the mesh)");
                std::process::exit(2);
            }
            // threshold = round(deg/(n−1) · 2^32), exact in u64
            let threshold = (deg as u64 * (1u64 << 32)) / (n as u64 - 1);
            for i in 0..n {
                for j in i + 1..n {
                    let dig = h(
                        "netsim/topo",
                        &[&nonce[..], &i.to_le_bytes(), &j.to_le_bytes()],
                    );
                    let v = u32::from_le_bytes(dig[..4].try_into().unwrap()) as u64;
                    if v < threshold {
                        link(i, j);
                    }
                }
            }
            format!(
                "rand deg={deg} — each unordered pair of the {n} nodes a link with probability {deg}/{}",
                n - 1
            )
        }
    };
    for row in adj.iter_mut() {
        row.sort_unstable();
    }
    let edges: usize = adj.iter().map(|a| a.len()).sum::<usize>() / 2;
    let isolated = adj.iter().filter(|a| a.is_empty()).count();
    // Largest connected component (an isolated node is a component of
    // one), by iterative DFS over the adjacency lists.
    let mut seen = vec![false; n];
    let mut largest = 0usize;
    for s in 0..n {
        if seen[s] {
            continue;
        }
        let mut comp = 0usize;
        let mut stack = vec![s];
        seen[s] = true;
        while let Some(v) = stack.pop() {
            comp += 1;
            for &w in &adj[v] {
                if !seen[w] {
                    seen[w] = true;
                    stack.push(w);
                }
            }
        }
        largest = largest.max(comp);
    }
    kind.push_str(&format!(
        " ({} links, mean degree {:.2}); largest connected component {} of {} nodes, isolated: {}",
        edges,
        2.0 * edges as f64 / n as f64,
        largest,
        n,
        isolated
    ));
    Topo {
        kind,
        adj,
        is_mesh: false,
    }
}

/// One draw from a splitmix64 stream — the deterministic source for
/// fanout peer selection (issue #90). Seeded once per run from the
/// run seed, so recipient sets are reproducible run over run.
fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The simulator state adversarial recipient selection reads: the
/// mempools (pending-set membership), the gossip copies not yet
/// delivered (in-flight knowledge), and every node's own chain plus
/// the block store (settled knowledge). Only built at a call site
/// when an adversarial flag is set.
struct SelectState<'a> {
    mempools: &'a [Mempool],
    id: mempool::Identity,
    /// (recipient, identity) of each gossip copy not yet delivered.
    inflight: &'a [(usize, mempool::Identity)],
    nodes: &'a [ChainStore],
    all_blocks: &'a HashMap<Hash, Block>,
}

/// How much node `to` already knows about the registration `st.id`,
/// as a preference class for the full-knowledge adversary (issue
/// #124): 0 settled (a block on its own chain carries it), 1 in
/// flight (an undelivered gossip copy is already addressed to it),
/// 2 pending (its mempool holds it — the issue #113 class),
/// 3 fresh. Lower is better for the adversary: the delivery adds
/// less new coverage.
fn knowledge_class(st: &SelectState, to: usize) -> u8 {
    let settled = st.nodes[to].chain().iter().any(|h| {
        st.all_blocks
            .get(h)
            .map(|b| {
                b.registrations
                    .iter()
                    .any(|r| mempool::identity(r) == st.id)
            })
            .unwrap_or(false)
    });
    if settled {
        return 0;
    }
    if st.inflight.iter().any(|&(t, id)| t == to && id == st.id) {
        return 1;
    }
    if st.mempools[to].holds(&st.id) {
        return 2;
    }
    3
}

/// The recipients of one gossip send from node `from`: `from`'s
/// topological neighbours (issue #122; the full mesh when `topo` is
/// absent) except the eclipsed nodes, in index order — or, with
/// `fanout=<f>` set and `f` below the candidate count, `f` of those.
/// The unbounded path consumes no draws and preserves the original
/// order exactly (the mesh adjacency lists are built in index order,
/// so `topo=mesh`/absent reproduces the pre-#122 recipient sets).
///
/// Uniform selection (issue #90, `fanout=<f>`): the `f` recipients are
/// picked by the seeded splitmix64 stream (partial Fisher–Yates).
/// Adversarial selection (issue #113, `fanoutadv=<f>`): the `f`
/// recipients are the ones that minimise distinct new holders of the
/// gossiped registration — the peers whose pending set already
/// contains the identity come first (index order), remaining slots
/// go to non-holders (index order). Full-knowledge selection (issue
/// #124, `fanoutknow=<f>`) ranks by `knowledge_class` instead — a
/// stable sort, so index order is preserved inside each class and
/// the pending-only rule is exactly classes 2-then-3 of it. The
/// adversarial paths consume no draws; the selection state is only
/// read when an adversarial flag is set, and every call site has the
/// mempools, the queue and the chains at hand.
fn gossip_recipients(
    topo: &Topo,
    from: usize,
    policy: GossipPolicy,
    holders: Option<SelectState>,
    rng: &mut u64,
) -> Vec<usize> {
    let mut peers: Vec<usize> = topo.adj[from]
        .iter()
        .copied()
        .filter(|&to| !mask_has(policy.eclipse, to))
        .collect();
    if let Some(f) = policy.fanout {
        if f < peers.len() {
            if policy.adversarial {
                let st = holders.expect("adversarial selection needs the holder state");
                if policy.knowledge {
                    let mut ranked: Vec<(u8, usize)> = peers
                        .iter()
                        .map(|&to| (knowledge_class(&st, to), to))
                        .collect();
                    ranked.sort_by_key(|&(class, _)| class);
                    peers = ranked.into_iter().map(|(_, to)| to).collect();
                } else {
                    let (mut held, mut fresh): (Vec<usize>, Vec<usize>) = peers
                        .into_iter()
                        .partition(|&to| st.mempools[to].holds(&st.id));
                    held.append(&mut fresh);
                    peers = held;
                }
                peers.truncate(f);
            } else {
                for i in 0..f {
                    let j = i + (splitmix64(rng) % (peers.len() - i) as u64) as usize;
                    peers.swap(i, j);
                }
                peers.truncate(f);
            }
        }
    }
    peers
}

/// Registration gossip in flight, plus the state its delivery rules
/// need: the seeded stream fanout selection draws from (issue #90),
/// the count of deliveries scheduled for the report, and — for the
/// relay model (issue #95) — the (forwarding node, identity,
/// propagation) triples already re-sent (a node forwards a
/// registration at most once per propagation) plus the propagation
/// counter that mints fresh ids. Queue events are (arrival slot,
/// recipient node, registration, hop number, propagation id); the
/// originating send is hop 1. `regoss_props` records the propagation
/// ids minted by rollback re-gossips, so the forward-once suppressions
/// inside them can be attributed (issue #102).
struct Gossip<'a> {
    queue: Vec<(u64, usize, Registration, u64, u64)>,
    rng: u64,
    deliveries: u64,
    forwarded: HashSet<(usize, mempool::Identity, u64)>,
    next_prop: u64,
    regoss_props: HashSet<u64>,
    /// The delivery rules every send through this queue follows.
    policy: GossipPolicy<'a>,
}

/// The delivery rules for registration gossip: the gossip-layer
/// eclipse (issue #79), the bounded fanout (issue #90) — under
/// `fanoutadv=<f>` — adversarial recipient selection (issue #113),
/// and the candidate peer set (issue #122, `topo=`).
#[derive(Clone, Copy)]
struct GossipPolicy<'a> {
    eclipse: u64,
    fanout: Option<usize>,
    /// Adversarial recipient selection (issue #113): `true` when the
    /// flag is `fanoutadv=<f>` — the bounded recipients are the ones
    /// that minimise distinct new holders of the gossiped registration
    /// (see `gossip_recipients`).
    adversarial: bool,
    /// Full-knowledge adversarial selection (issue #124): `true` when
    /// the flag is `fanoutknow=<f>` — the preference also sees
    /// in-flight and settled knowledge (see `knowledge_class`).
    /// Implies `adversarial`.
    knowledge: bool,
    /// The candidate peer set (issue #122): `topo.adj[from]` replaces
    /// the implicit full mesh. Mesh reproduces today's model exactly.
    topo: &'a Topo,
}

/// A set of pool indices as a bitmask (issue #100: an eclipse can
/// name two pools at once). Bit i set = pool i is in the set.
fn mask_has(mask: u64, i: usize) -> bool {
    i < 64 && mask & (1u64 << i) != 0
}

fn mask_list(mask: u64) -> Vec<usize> {
    (0..64).filter(|&i| mask_has(mask, i)).collect()
}

/// Parse `eclipse=<p>` or `eclipse=<p1>,<p2>` into a bitmask,
/// strictly (issue #210): a malformed, out-of-mask or out-of-run pool
/// index exits 2 naming the flag, instead of panicking or cutting
/// nothing.
fn parse_pool_mask(key: &str, v: &str, n: usize) -> u64 {
    let mut mask = 0u64;
    for part in v.split(',') {
        let i: usize = parse_int(key, part.trim());
        check_pool(key, i, n);
        if i >= 64 {
            bad_arg(format!(
                "{key}={v} — pool {i} is too large for the 64-bit mask"
            ));
        }
        mask |= 1u64 << i;
    }
    mask
}

/// Submit `reg` to node `from`'s own mempool at once and gossip it to
/// every peer, arriving after `delay` slots (block messages take
/// 1 + delay; registration gossip takes delay). Under `eclipse=<pool>`
/// that pool's node gossips nothing out and receives no gossip in —
/// the cut is applied here, at the send side, so an eclipsed node's
/// registrations can reach peers only inside block bodies. With
/// `fanout=<f>` the send reaches at most `f` peers (see
/// `gossip_recipients`).
fn submit_reg(
    mempools: &mut [Mempool],
    gossip: &mut Gossip<'_>,
    from: usize,
    reg: Registration,
    slot: u64,
    delay: u64,
    chains: Option<(&[ChainStore], &HashMap<Hash, Block>)>,
) {
    let policy = gossip.policy;
    mempools[from].submit(reg.clone());
    if mask_has(policy.eclipse, from) {
        return;
    }
    // One propagation id per originating send: relay re-sends (issue
    // #95) carry it so each node forwards this registration at most
    // once for this propagation, and a rollback re-gossip — which
    // calls this function again — starts a fresh propagation.
    let prop = gossip.next_prop;
    gossip.next_prop += 1;
    // Full-knowledge selection (issue #124) reads the in-flight set
    // off the queue as it stands before this send is queued.
    let inflight: Vec<(usize, mempool::Identity)> = if policy.knowledge {
        gossip
            .queue
            .iter()
            .map(|(_, to, r, _, _)| (*to, mempool::identity(r)))
            .collect()
    } else {
        Vec::new()
    };
    let recipients = gossip_recipients(
        policy.topo,
        from,
        policy,
        policy.adversarial.then(|| {
            let (nodes, all_blocks) = chains.expect("adversarial selection needs the chain state");
            SelectState {
                mempools: &*mempools,
                id: mempool::identity(&reg),
                inflight: &inflight,
                nodes,
                all_blocks,
            }
        }),
        &mut gossip.rng,
    );
    gossip.deliveries += recipients.len() as u64;
    for to in recipients {
        gossip.queue.push((slot + delay, to, reg.clone(), 1, prop));
    }
}

/// The pending registrations of one node's mempool that can still land
/// in a block forged at `slot`: a commitment only while rule 7.1's
/// settlement window is open for its epoch.
fn carrying_for(mp: &Mempool, slot: u64, params: &Params) -> Vec<Registration> {
    mp.pending()
        .iter()
        .filter(|r| match r {
            Registration::Commitment { epoch, .. } => commitment_on_time(params, slot, *epoch),
            Registration::OpCert { .. } | Registration::Anchor { .. } => true,
        })
        .cloned()
        .collect()
}

fn deliver(inbox: &mut Vec<Msg>, at: u64, to: usize, from: usize, block: &Block) {
    inbox.push(Msg {
        at,
        to,
        from,
        // Every `deliver` call site is a direct publish from the
        // forger's node (issue #162/#177); relayed copies are built
        // in the delivery loop with the accepted copy's hop + 1.
        hop: 1,
        block: block.clone(),
    });
}

/// Issue #177: recompute `add_validated`'s equal-weight slot tie-break
/// win from public store state, after the switch (the tip is `new`).
/// True exactly when the tip moved because `new` and the old tip sat at
/// equal weight on the same slot and parent and `new`'s leader output is
/// strictly smaller — the library's tie-break rule (src/chain.rs).
fn tie_break_switch(store: &ChainStore, new: &Hash, old: &Hash) -> bool {
    let (Some(bh), Some(th)) = (store.header(new), store.header(old)) else {
        return false;
    };
    let (Some(wb), Some(wt)) = (store.chain_weight(new), store.chain_weight(old)) else {
        return false;
    };
    wb == wt
        && bh.body.slot == th.body.slot
        && bh.body.prev == th.body.prev
        && bh.body.block_no + 1 == store.height_of(old).unwrap_or(u64::MAX)
        && matches!(
            (store.leader_output_of(new), store.leader_output_of(old)),
            (Some(c), Some(t)) if c < t
        )
}

/// Greedy nonce grinding: true if dropping this block (never publishing it)
/// gives the adversary strictly more leader slots next epoch than publishing
/// it does, judged on its own view of the chain. Blocks at or after the
/// nonce cutoff, and blocks in epoch 0 (whose next nonce is fixed at
/// genesis), cannot move the next nonce and are always published.
fn grind_prefers_drop(pool: &Forger, view: &mut Ledger, slot: u64, params: &Params) -> bool {
    let epoch = params.epoch_of(slot);
    if epoch == 0 || params.slot_in_epoch(slot) >= params.nonce_cutoff {
        return false;
    }
    let Some(out) = pool.ivrf_output(view, slot) else {
        return false;
    };
    let (target, with) = view.preview_next_nonce(Some(&out.nonce));
    if target != epoch + 1 {
        return false; // the view's accumulator is not on this epoch; don't guess
    }
    let (_, without) = view.preview_next_nonce(None);
    match (
        pool.count_leader_slots(view, target, &with),
        pool.count_leader_slots(view, target, &without),
    ) {
        (Some(a), Some(b)) => a < b,
        _ => false,
    }
}

fn main() {
    let args: HashMap<String, String> = parse_args();
    let kes = match args.get("kes").map(String::as_str) {
        None | Some("hash") => KesScheme::HashWots,
        Some("anchored") => KesScheme::HashAnchored,
        Some("mldsa") => KesScheme::MlDsa44,
        Some(other) => {
            eprintln!("unknown kes={other} (hash, anchored, mldsa)");
            std::process::exit(2);
        }
    };
    let params = Params::small().with_kes(kes);
    let n: usize = arg_int(&args, "pools", 10);
    let epochs: u64 = arg_int(&args, "epochs", 3);
    if n == 0 {
        bad_arg("pools=0 — a run needs at least 1 pool".into());
    }
    if epochs == 0 {
        bad_arg("epochs=0 — a run needs at least 1 epoch".into());
    }
    // Issue #397: bound by the largest per-pool Vec element this run
    // allocates (forgers, chain stores, mempools, adjacency, vote maps).
    check_representable(
        "pools",
        n,
        [
            std::mem::size_of::<Forger>(),
            std::mem::size_of::<ChainStore>(),
            std::mem::size_of::<Mempool>(),
            std::mem::size_of::<Vec<usize>>(),
            std::mem::size_of::<HashMap<u64, RoundVotes>>(),
            std::mem::size_of::<HashMap<(u64, Hash), usize>>(),
        ]
        .into_iter()
        .max()
        .unwrap_or(0),
    );
    let delay: u64 = arg_int(&args, "delay", 2);
    // Issue #253: well-formed extremes must not wrap. 2^59 epochs made
    // `epochs * 2400` wrap to 0 and the run printed "common prefix:
    // held" over zero slots. Representability only — no cap on slow runs.
    let Some(slots_total) = epochs.checked_mul(params.slots_per_epoch) else {
        bad_arg(format!(
            "epochs={epochs} — epochs * {} slots does not fit u64",
            params.slots_per_epoch
        ));
    };
    // `adv=` is the adversary's stake share: a finite fraction of the
    // total. `adv=NaN`/`adv=-0.3` used to run honest (`alpha > 0.0` is
    // false for both) and `adv=1.5` cast the honest share to 0. The
    // full [0, 1] stays allowed — measured cells run 0 to 0.6, and a
    // degenerate endpoint is the caller's stated scenario, not a typo
    // this parser can identify.
    let alpha: f64 = match args.get("adv") {
        None => 0.0,
        Some(v) => match v.parse::<f64>() {
            Ok(a) if a.is_finite() && (0.0..=1.0).contains(&a) => a,
            _ => bad_arg(format!(
                "adv={v} — expected a finite stake share between 0 and 1"
            )),
        },
    };
    if alpha > 0.0 && n < 2 {
        bad_arg(format!(
            "adv={alpha} at pools={n} — an adversary needs at least 1 honest pool"
        ));
    }
    let (adversary_stake, pool_stake) = stake_split(n, alpha);
    let k: u64 = arg_int(&args, "k", params.security_param);
    // Issue #200: opt-in settled-state pruning period in slots.
    // `prune=<slots>` makes every node call `ChainStore::prune_settled()`
    // at the end of each slot that is a positive multiple of the period.
    // Default 0: pruning is never called (SPEC §8a: an explicit operator
    // call), and the report stays byte-identical to the pre-#200 binary.
    // Parsed strictly (as every flag now is, issue #210): a typo'd, negative or fractional
    // period must fail loudly rather than silently becoming the off
    // control a pruning run is compared against.
    let prune_period: u64 = match args.get("prune") {
        None => 0,
        Some(v) => match v.parse() {
            Ok(n) => n,
            Err(_) => {
                eprintln!("prune=<slots> needs a non-negative integer, got {v}");
                std::process::exit(2);
            }
        },
    };
    let settle: u64 = arg_int(&args, "settle", k);
    // Depth comparisons against chain lengths (issue #294): a settle
    // depth past usize is deeper than any stored chain, where the old
    // cast wrapped it to a shallow depth on a 32-bit target.
    let settle_depth = usize::try_from(settle).unwrap_or(usize::MAX);
    let target: u64 = arg_int(&args, "target", settle.saturating_add(1).min(k));
    let give_up: u64 = arg_int(&args, "give_up", 3);
    let cross: u64 = arg_int(&args, "cross", 200);
    let seed: u64 = arg_int(&args, "seed", 0);
    // Issue #253, same class: the latest delivery this run can schedule
    // is `slot + 3 + 2*delay` (equivocator's second copy) or
    // `slot + 1 + delay + cross` (cross-release / late votes). At
    // delay=u64::MAX those wrapped to the current slot, so the largest
    // delay delivered near-instantly (141 honest blocks vs 80 at 100000).
    let horizon = (slots_total as u128 + 2 + 2 * delay as u128)
        .max(slots_total as u128 + delay as u128 + cross as u128);
    if horizon > u64::MAX as u128 {
        bad_arg(format!(
            "delay={delay} cross={cross} at epochs={epochs} — latest delivery slot does not fit u64"
        ));
    }
    // Every switch parses eagerly (issue #210); the gating below then
    // decides what is live. Set-but-inert stays allowed — bench scripts
    // compose flags conditionally, and `fincert=1` without `fin=1` is a
    // stated, reproducible command — but malformed never hides.
    let fin = arg_switch(&args, "fin");
    let fincert_flag = arg_switch(&args, "fincert");
    let finsv_flag = arg_switch(&args, "finsv");
    let findesc_flag = arg_switch(&args, "findesc");
    let peras_flag = arg_switch(&args, "peras");
    let fincert = fin && fincert_flag;
    let finsv = fin && finsv_flag;
    let fincert_any = fincert || finsv;
    // findesc=1: the certificate counts votes for descendants (see docs).
    let findesc = fincert_any && findesc_flag;
    let peras = !fin && peras_flag;
    let voting = fin || peras;
    let boost: u64 = arg_int(&args, "boost", 15);
    if peras && boost == 0 {
        // Issue #431: record_boost returns false when the boost does
        // not exceed the recorded 0, so a live Peras run at boost=0
        // counted every observed quorum as no quorum and entered
        // cooldown instead of certifying — and a zero boost is
        // indistinguishable from no certificate in boost_of, so
        // the certificate arm of cert-settlement could never
        // engage. Set-but-inert stays allowed (no peras=1, or fin=1 winning over it).
        bad_arg("boost=0 — a live Peras certificate boost is at least 1".into());
    }
    let cooldown_rounds: u64 = arg_int(&args, "cooldown", 3);
    let round_len: u64 = arg_int(&args, "round", 20);
    if round_len == 0 {
        bad_arg("round=0 — a voting round is at least 1 slot".into());
    }
    // Issue #261: the vote keys' period count must fit the u32 a key
    // carries. The old cast wrapped — epochs=572662306 round=5 needs
    // exactly 2^32 periods, became 0, and panicked in keygen; other
    // extremes wrapped to small counts, keys expiring long before the
    // run they were sized for. Only a voting run sizes vote keys, so
    // a non-voting run is not refused for a count nothing uses.
    let rounds_per_period = 64u64;
    let vote_periods_want = slots_total / round_len / rounds_per_period + 1;
    let vote_periods = match u32::try_from(vote_periods_want) {
        Ok(v) => v,
        Err(_) if voting => bad_arg(format!(
            "epochs={epochs} round={round_len} — vote keys need {vote_periods_want} periods, past u32"
        )),
        Err(_) => 0,
    };
    // Issue #351: block-KES keys start at period 0 and never rotate
    // here (vote keys above are sized for the run; block keys are the
    // protocol's), so past one lifetime no block can be forged — the
    // old run exited 0, printing rates and a common-prefix verdict
    // for slots in which production had silently stopped. After the
    // vote-period check, so its extreme diagnostics keep their wording;
    // a lifetime past u64 (None) bounds nothing representable.
    if let Some(lifetime) = params.kes_key_lifetime_slots() {
        if slots_total > lifetime {
            bad_arg(format!(
                "epochs={epochs} ({slots_total} slots) — the simulators do not rotate \
                 block-KES keys, and one key covers {lifetime} slots \
                 ({} periods x {} slots)",
                params.max_kes_periods, params.slots_per_kes_period
            ));
        }
    }
    let vdepth: usize = arg_int(&args, "vdepth", 2);
    // `seats=` parses here, with the rest of the command line, though
    // the committee is dealt later: a malformed count should not wait
    // for genesis setup to be refused.
    let total_seats: Option<usize> = opt_int(&args, "seats");
    if let Some(t) = total_seats {
        if t < n {
            bad_arg(format!("seats={t} — seats must be at least pools={n}"));
        }
        // Issue #397: seats are dealt (Vec<usize> ids, Vec<u64> stakes)
        // even in a non-voting run; a voting run also sizes one
        // hash-KES vote key per seat.
        let mut elem = std::mem::size_of::<usize>().max(std::mem::size_of::<u64>());
        if voting {
            elem = elem.max(std::mem::size_of::<tesseract::hashkes::HashKesSecret>());
        }
        check_representable("seats", t, elem);
    }
    // miss=<pool>:<epoch> — that pool's commitment for that epoch is
    // never submitted (SPEC §12 key-storage failure; see module docs).
    let miss: Option<(usize, u64)> = pool_epoch(&args, "miss", n, epochs);
    // late=<pool>:<epoch> — that pool's commitment for that epoch is
    // submitted only 10 slots before rule 7.1's last on-time landing
    // slot for the epoch (SPEC §12 forks case; see module docs).
    let late: Option<(usize, u64)> = pool_epoch(&args, "late", n, epochs);
    // Rule 7.1's last on-time landing slot for the late epoch, and the
    // slot at which the deferred submission enters the mempool. The
    // submission is only 10 slots before the deadline: a block is
    // displaced (if at all) within a block-time or two of landing, so
    // landing in the deadline's last slots is what puts the rollback
    // on the far side of it.
    // eclipse=<pool> — that pool's node is cut off from registration
    // gossip in both directions (SPEC §12 gossip eclipse; see module
    // docs). Block delivery is unaffected.
    let eclipse: u64 = args
        .get("eclipse")
        .map_or(0, |v| parse_pool_mask("eclipse", v, n));
    // pending=<n> — every node's mempool under a non-default pending-set
    // bound, so SPEC §12's eviction policy can be measured at scale
    // (issue #93). Absent: the default MAX_PENDING bound, unchanged.
    let pending_cap: Option<usize> = opt_int(&args, "pending");
    if pending_cap == Some(0) {
        // Issue #347: like pools=0/hops=0. The library's capacity 0 is
        // a true zero, but a pressure measurement with no queue
        // measures nothing and the pressure line's labels (full of
        // re-broadcasts) would be false.
        bad_arg("pending=0 — a pending-set bound is at least 1".into());
    }
    // anchors=global|relay — how KES period anchors move (issue #87).
    // `global` (default) is the original model: one global known-anchor
    // list offered to every forger. `relay` delivers each pool's anchors
    // per node through the registration gossip path instead.
    let anchor_relay = match args.get("anchors").map(String::as_str) {
        None | Some("global") => false,
        Some("relay") => true,
        Some(other) => {
            eprintln!("unknown anchors={other} (global, relay)");
            std::process::exit(2);
        }
    };
    // aeclipse=<pool> — that pool's period anchors never leave its own
    // node through gossip (issue #87; see module docs). Implies
    // anchors=relay; registration and block gossip are untouched.
    let aeclipse: u64 = args
        .get("aeclipse")
        .map_or(0, |v| parse_pool_mask("aeclipse", v, n));
    let anchor_relay = anchor_relay || aeclipse != 0;
    // The anchor report's counters are attributed to the eclipsed pool;
    // `watch=<pool>` attributes them (and the registration eclipse
    // counters) to a pool WITHOUT cutting anything, so a control run
    // produces the numbers the eclipse run is compared against.
    // Parsed even when an eclipse mask shadows it (issue #210).
    let watch_pool: Option<usize> = opt_int(&args, "watch");
    if let Some(w) = watch_pool {
        check_pool("watch", w, n);
    }
    let anchor_watch: Vec<usize> = if aeclipse != 0 {
        mask_list(aeclipse)
    } else {
        watch_pool.into_iter().collect()
    };
    // The report's eclipse counters are attributed to the eclipsed
    // pool; `watch=<pool>` attributes them to a pool WITHOUT cutting
    // its gossip, so a control run produces the numbers the eclipse
    // run is compared against.
    let watch: Vec<usize> = if eclipse != 0 {
        mask_list(eclipse)
    } else {
        watch_pool.into_iter().collect()
    };
    // fanout=<f> — each registration-gossip send reaches at most f
    // peers, chosen deterministically from the run seed (issue #90;
    // see module docs). Absent = unbounded, exactly as before.
    let fanout: Option<usize> = opt_int(&args, "fanout");
    // fanoutadv=<f> — the same bound with adversarial recipient
    // selection (issue #113): the f recipients minimise distinct new
    // holders of the gossiped registration (see `gossip_recipients`).
    // Mutually exclusive with `fanout`; absent = uniform selection.
    let fanoutadv: Option<usize> = opt_int(&args, "fanoutadv");
    // fanoutknow=<f> — the same bound with the full-knowledge
    // adversarial selection (issue #124): the preference also sees
    // in-flight and settled knowledge (see `knowledge_class`).
    // Mutually exclusive with `fanout` and `fanoutadv`.
    let fanoutknow: Option<usize> = opt_int(&args, "fanoutknow");
    if fanout.is_some() && fanoutadv.is_some() {
        bad_arg("fanout=<f> and fanoutadv=<f> are mutually exclusive".into());
    }
    if fanoutknow.is_some() && (fanout.is_some() || fanoutadv.is_some()) {
        bad_arg("fanoutknow=<f> is mutually exclusive with fanout=<f> and fanoutadv=<f>".into());
    }
    let adv_select = fanoutadv.is_some();
    let know_select = fanoutknow.is_some();
    let fanout = fanout.or(fanoutadv).or(fanoutknow);
    // topo=<mode> — the candidate peer set for registration gossip
    // (issue #122): `mesh` (absent, the default) is today's full-mesh
    // model; `ring:<k>` and `rand:<deg>` restrict each node's gossip
    // candidates to a seeded topology (see `build_topo`). The flag is
    // parsed here and the topology built once the run nonce exists.
    let topo_flag: Option<&str> = args.get("topo").map(String::as_str);
    // blocktopo=<mode> — topology-bound honest block propagation (issue
    // #162): the honest published-block path delivers to topological
    // neighbours and forwards on first receipt, instead of to every
    // node. Same grammar and adjacency construction as `topo=` (same
    // run nonce, so the graph is a pure function of (seed, config));
    // registration gossip is untouched (`topo=` stays independent).
    // Adversary modes publish and release blocks on their own paths,
    // which this flag does not model: a ring/rand value combined with
    // `adv>0` exits 2 rather than silently claiming coverage
    // (`blocktopo=mesh` is the default model, so it stays allowed).
    let blocktopo_flag: Option<&str> = args.get("blocktopo").map(String::as_str);
    // hops=<h> — the relay model (issue #95): a registration advances
    // one hop per delay step and dies after h send events. Absent, or
    // h = 1, no re-send ever fires: the single-hop model, unchanged.
    let hops: Option<usize> = opt_int(&args, "hops");
    if hops == Some(0) {
        bad_arg("hops=0 — a registration advances at least 1 hop".into());
    }
    let hop_limit: u64 = hops.unwrap_or(1) as u64;
    let late_deadline =
        late.map(|(_, e)| e.saturating_sub(1) * params.slots_per_epoch - params.stability_window);
    let late_submit_slot = late_deadline.map(|d| d.saturating_sub(10));
    let adv = (alpha > 0.0).then_some(0usize);
    if blocktopo_flag.is_some_and(|f| f != "mesh") && adv.is_some() {
        eprintln!(
            "blocktopo={} covers the honest block-delivery path only; with adv>0 the adversary modes publish and release blocks on their own paths (withhold release, LAM segment release, grind publish, equivocate twins, coordinate halves), which this flag does not model — run blocktopo= without adv, or leave the block channel topology-free",
            blocktopo_flag.unwrap()
        );
        std::process::exit(2);
    }
    let mode = match args.get("mode").map(String::as_str) {
        None | Some("withhold") => Mode::Withhold,
        Some("equivocate") => Mode::Equivocate,
        Some("grind") => Mode::Grind,
        Some("coordinate") => Mode::Coordinate,
        Some("lam") => Mode::Lam,
        Some(other) => {
            eprintln!("unknown mode={other} (withhold, equivocate, grind, coordinate, lam)");
            std::process::exit(2);
        }
    };

    let nonce = if seed == 0 {
        [9; 32]
    } else {
        h("netsim/seed", &[&seed.to_le_bytes()])
    };
    // The gossip candidate peer set (issue #122): a pure function of
    // the run nonce and the flag — the mesh when `topo` is absent.
    let topo = build_topo("topo", topo_flag, n, &nonce);
    // The topology-bound block channel (issue #162): the same
    // adjacency construction over the same nonce — a pure function of
    // (seed, config). `None` or the mesh is the default model (direct
    // delivery to every other node, no relay); ring/rand activate the
    // hop-by-hop channel with first-receipt forwarding.
    let blocktopo: Option<Topo> =
        blocktopo_flag.map(|f| build_topo("blocktopo", Some(f), n, &nonce));
    let blocktopo_active: Option<&Topo> = blocktopo.as_ref().filter(|t| !t.is_mesh);
    let mut genesis = Ledger::new(params.clone(), nonce);
    let mut pools: Vec<Forger> = (0..n)
        .map(|i| Forger::new(&pool_seed(101, i), &params))
        .collect();
    // The equivocating adversary's second copy of pool 0's keys: same seed
    // as pool 0 (101), so the same pool id, certificates and iVRF keys, but
    // an independent KES key state that has not signed the slots copy one
    // signs. It never registers; pool 0's registration covers both.
    let mut twin = adv.map(|_| Forger::new(&[101u8; 32], &params));
    let mut stakes = vec![0u64; n];
    for (i, p) in pools.iter_mut().enumerate() {
        let stake = match adv {
            Some(a) if i == a => adversary_stake,
            _ => pool_stake,
        };
        stakes[i] = stake;
        p.register(&mut genesis, stake).unwrap();
        p.commit(&mut genesis, 0, None).unwrap();
        p.commit(&mut genesis, 1, None).unwrap();
        if kes == KesScheme::HashAnchored {
            // Period 0's anchor comes with the genesis registration;
            // period 1's is set up at genesis too, later ones ride in blocks.
            p.register_anchor(&mut genesis, 1).unwrap();
        }
    }
    if let Some(t) = twin.as_mut() {
        t.prepare_commitment(0, params.slots_per_epoch);
        t.prepare_commitment(1, params.slots_per_epoch);
    }
    let mut nodes: Vec<ChainStore> = (0..n)
        .map(|_| ChainStore::new(genesis.clone(), k))
        .collect();
    let mut inbox: Vec<Msg> = Vec::new();
    let honest: Vec<usize> = (0..n).filter(|&i| Some(i) != adv).collect();
    // Withholder: fork point, private tip, unreleased blocks.
    let mut fork = nodes[0].tip_hash();
    let mut priv_tip = fork;
    let mut private: Vec<Block> = Vec::new();
    // LAM adversary: the current plan's segments (absolute slots), the
    // next segment to start, the segment being executed, and counters.
    let mut lam_segments: Vec<(u64, u64)> = Vec::new();
    let mut lam_next = 0usize;
    let mut lam_active: Option<usize> = None;
    let (mut lam_started, mut lam_releases, mut lam_abandoned) = (0u64, 0u64, 0u64);
    let (mut abandoned, mut prefix_broken_slots) = (0u64, 0u64);
    let (mut produced, mut battles, mut releases) = (0u64, 0u64, 0u64);
    let mut invalid = 0u64;
    // Topology-bound block channel counters (issue #162): first-hop
    // deliveries scheduled from the leader's publish, and relayed
    // deliveries scheduled from first-receipt forwarding. Printed
    // only under `blocktopo=` with a ring/rand topology, so the
    // default report stays byte-identical.
    let mut bt_first_hop = 0u64;
    let mut bt_forwards = 0u64;
    // Issue #177: arrival-delay and rollback-cause instrumentation for
    // the blocktopo channel (ring/rand only; printed on one line under
    // the same gate, default report byte-identical).
    let mut bt_arrivals = 0u64; // first genuine acceptances (per node, per block)
    let mut bt_arrival_sum = 0u64;
    let mut bt_arrival_max = 0u64;
    let mut bt_hop1 = (0u64, 0u64, 0u64); // (count, sum, max) of first-hop arrivals
    let mut bt_hop2 = (0u64, 0u64, 0u64);
    let mut bt_hop3 = (0u64, 0u64, 0u64); // hop 3 and beyond
    let mut bt_dup_copies = 0u64; // delivered copies already held
    let mut bt_rb_tie = 0u64; // rollback events: tie-break wins
    let mut bt_rb_stale = 0u64; // rollback events: forged on a superseded tip
    let mut bt_rb_late = 0u64; // rollback events: heavier chain, forged on the frontier
                               // Forge-time height snapshot per block: (forger's tip height, max tip
                               // height over all nodes at the same moment), taken before the forger's
                               // own store takes the block. Classifies `stale_tip_forge`.
    let mut bt_forge_info: HashMap<Hash, (u64, u64)> = HashMap::new();
    let (mut equivocations, mut ground) = (0u64, 0u64);
    // Registrations waiting to land in a block, and the bookkeeping the
    // mempools' re-submission path needs: every forged block by hash, and
    // each node's chain as of the last rollback scan. One mempool per
    // node (issue #76), plus the registration gossip in flight between
    // them: (arrival slot, recipient node, registration). Under
    // `pending=<n>` every queue is bounded by n instead of MAX_PENDING
    // (issue #93); n at or above the default clamps to it, so such a
    // run takes the default path with identical behaviour.
    let pending_bound = pending_cap.unwrap_or(MAX_PENDING).min(MAX_PENDING);
    let mut mempools: Vec<Mempool> = (0..n)
        .map(|_| Mempool::with_capacity(pending_bound))
        .collect();
    // Fanout peer selection draws from a stream seeded from the run
    // nonce (which the `seed` argument already determines).
    let mut gossip = Gossip {
        queue: Vec::new(),
        rng: u64::from_le_bytes(nonce[..8].try_into().unwrap()),
        deliveries: 0,
        forwarded: HashSet::new(),
        next_prop: 0,
        regoss_props: HashSet::new(),
        policy: GossipPolicy {
            eclipse,
            fanout,
            adversarial: adv_select || know_select,
            knowledge: know_select,
            topo: &topo,
        },
    };
    let gossip_policy = gossip.policy;
    // Rollback re-queues that restored a registration to the mempool of
    // the node belonging to the pool that submitted it, and — for the
    // `late` scenario — the nodes that re-broadcast the late commitment.
    let mut own_recoveries = 0u64;
    let mut late_rebroadcast_nodes: Vec<usize> = Vec::new();
    // KES period anchors in circulation (kes=anchored), offered per branch.
    let mut known_anchors: Vec<Registration> = Vec::new();
    let mut all_blocks: HashMap<Hash, Block> = HashMap::new();
    let mut prev_chains: Vec<Vec<Hash>> = nodes.iter().map(|nd| nd.chain()).collect();
    let mut resubmitted = 0u64;
    // Issue #102: why rollback re-submissions collapse as hops rise —
    // one counter per candidate mechanism, printed only under `hops`
    // so the control run's report stays byte-identical. (a) the two
    // reasons a re-submission is suppressed at the rollback scan: the
    // registration landed on the chain that replaced the block, or it
    // was already pending on the rolling-back node (delivered before
    // the rollback — under `hops`, by the relay); (b) a rollback
    // re-gossip that fired with every recipient already holding the
    // registration; (c) a relay re-send the forward-once key
    // suppressed inside a rollback re-gossip propagation.
    let mut sup_landed = 0u64;
    let mut sup_pending = 0u64;
    let mut sup_norecord = 0u64;
    let mut regossip_all_holders = 0u64;
    let mut fwd_once_suppressed = 0u64;
    // late=<pool>:<epoch> bookkeeping: the deferred submission waiting
    // for its slot, the block that first carried the commitment (hash
    // and landing slot), the first post-deadline rollback of that
    // block, whether the rollback scan re-queued the commitment, and
    // how many of the pool's blocks in the target epoch were invalid
    // for want of it.
    let mut late_stash: Option<Registration> = None;
    let mut late_carrying: Option<(Hash, u64)> = None;
    let mut late_carrier_pool: Option<usize> = None;
    let mut late_rolled_back_at: Option<u64> = None;
    let mut late_resubmitted = false;
    let mut late_invalid = 0u64;
    // eclipse=<pool> bookkeeping: gossip deliveries of the eclipsed
    // pool's registrations to peers (structurally zero under eclipse —
    // the same run without it shows what was cut), rollback re-queues
    // of its registrations by its own node vs by peers, and its blocks
    // rejected for want of a registration on the forger's branch.
    let mut watch_arrivals: std::collections::HashMap<usize, u64> = Default::default();
    let mut watch_own_requeues: std::collections::HashMap<usize, u64> = Default::default();
    let mut watch_peer_requeues: std::collections::HashMap<usize, u64> = Default::default();
    let mut watch_invalid: std::collections::HashMap<usize, u64> = Default::default();
    // Anchor-path bookkeeping (issue #87): gossip deliveries of the
    // watched pool's period anchors to peers (zero under `aeclipse`
    // except peer rollback re-queues), re-queues of its anchors split
    // by its own node vs peers, and headers rejected on delivery for a
    // missing anchor on the receiving branch (counted, not panicked:
    // a node rejects a block its branch cannot validate).
    let mut watch_anchor_arrivals: std::collections::HashMap<usize, u64> = Default::default();
    let mut watch_anchor_own_requeues: std::collections::HashMap<usize, u64> = Default::default();
    let mut watch_anchor_peer_requeues: std::collections::HashMap<usize, u64> = Default::default();
    let mut rejected_noanchor = 0u64;
    let mut rejected_noanchor_watch: std::collections::HashMap<usize, u64> = Default::default();
    let mut rejected_other = 0u64;
    // Issue #200: settled-state pruning counters. Printed only under
    // `prune=`, so the default report stays byte-identical.
    let mut prune_parent_refused = 0u64;
    let mut prune_target_refused = 0u64;

    // Finality gadget state (fin=1). Vote keys are separate hash-KES keys,
    // one KES slot per round; the adversary's twin is a clone of pool 0's.
    let stake_total: u64 = stakes.iter().sum();
    let vote_seed = |i: usize| h("netsim/vote-key", &[&(i as u64).to_le_bytes()]);
    // Committee seats. Default: one seat per pool, seat i = pool i. With
    // `seats=<S>`, S seats are dealt to pools in proportion to stake
    // (largest remainder), each seat carrying an equal share of its
    // pool's stake: the stake-proportional committee a deployment samples.
    let seats_of: Vec<Vec<usize>> = match total_seats {
        None => (0..n).map(|i| vec![i]).collect(),
        Some(total_seats) => {
            let mut count: Vec<usize> = stakes
                .iter()
                .map(|&st| (st as u128 * total_seats as u128 / stake_total as u128) as usize)
                .collect();
            let mut rem: Vec<(u128, usize)> = stakes
                .iter()
                .enumerate()
                .map(|(i, &st)| (st as u128 * total_seats as u128 % stake_total as u128, i))
                .collect();
            rem.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
            let short = total_seats - count.iter().sum::<usize>();
            for &(_, i) in rem.iter().take(short) {
                count[i] += 1;
            }
            let mut next = 0;
            count
                .iter()
                .map(|&c| {
                    let r: Vec<usize> = (next..next + c).collect();
                    next += c;
                    r
                })
                .collect()
        }
    };
    let n_seats: usize = seats_of.iter().map(Vec::len).sum();
    // Stake behind each seat: its pool's stake split evenly over the
    // pool's seats (remainder on the first), so seat stakes sum to the total.
    let mut seat_stakes = vec![0u64; n_seats];
    for (i, ss) in seats_of.iter().enumerate() {
        for (j, &s) in ss.iter().enumerate() {
            let c = ss.len() as u64;
            seat_stakes[s] = stakes[i] / c + if j == 0 { stakes[i] % c } else { 0 };
        }
    }
    let mut vote_keys: Vec<tesseract::hashkes::HashKesSecret> = if voting {
        (0..n_seats)
            .map(|i| {
                tesseract::hashkes::HashKesSecret::generate(
                    &vote_seed(i),
                    vote_periods,
                    rounds_per_period,
                )
            })
            .collect()
    } else {
        Vec::new()
    };
    // The coordinating adversary's second copy of each of its seats' vote
    // keys (same seed, independent one-time-key state).
    let mut twin_votes: Vec<tesseract::hashkes::HashKesSecret> = match adv {
        Some(a) if voting => seats_of[a]
            .iter()
            .map(|&s| {
                tesseract::hashkes::HashKesSecret::generate(
                    &vote_seed(s),
                    vote_periods,
                    rounds_per_period,
                )
            })
            .collect(),
        _ => Vec::new(),
    };
    let committee = Committee {
        keys: vote_keys.iter().map(|k| k.public_key()).collect(),
        max_periods: vote_periods,
        rounds_per_period,
        scheme_id: 0x03,
    };
    // Telescope parameters for `fincert=1`, chosen for this committee:
    // the strongest soundness on offer at 20-bit model reliability.
    // Period anchors for the ShortVote certificate path (`finsv=1`):
    // every seat registers its anchor for every vote period up front.
    let anchor_book = if finsv {
        let mut book = vote::AnchorBook::default();
        for (i, key) in vote_keys.iter().enumerate() {
            for period in 0..vote_periods {
                let a = key
                    .anchor_at(period)
                    .expect("anchor for an in-range period");
                book.register(&committee, i as u32, a)
                    .expect("a seat's own anchor registers");
            }
        }
        Some(book)
    } else {
        None
    };
    let tele_params = if fincert_any {
        let n_f = ((n_seats - 1) / 3).max(1);
        let n_p = n_seats - n_f;
        match [128, 96, 64, 48, 32, 16]
            .iter()
            .find_map(|&sec| vote::choose_telescope(n_p, n_f, sec, 20, 100_000))
        {
            Some(p) => Some(p),
            None => {
                eprintln!("fincert: no Telescope parameters fit {n_seats} seats");
                std::process::exit(2);
            }
        }
    } else {
        None
    };
    let mut vote_inbox: Vec<VoteMsg> = Vec::new();
    // Per node: round -> that round's first votes (see `RoundVotes`).
    let mut seen: Vec<HashMap<u64, RoundVotes>> = vec![HashMap::new(); n];
    let mut dirty = vec![false; n];
    let mut known = vec![0usize; n];
    let (mut votes_cast, mut bad_votes, mut vote_equivocations) = (0u64, 0u64, 0u64);
    let (mut fin_conflict_slots, mut fin_refused, mut fin_events) = (0u64, 0u64, 0u64);
    let mut fin_rollbacks = 0u64;
    // Finality evidence accounting: bytes the deciding node rested on
    // per finalization (the deciding round's full vote collection, or
    // the certificate), and the certificate path's attempt outcomes.
    // A failed (round, target) proof is retried only once more votes
    // for that target have arrived.
    let mut fin_evidence_bytes = 0u64;
    let (mut cert_attempts, mut cert_failed) = (0u64, 0u64);
    let mut cert_tried: Vec<HashMap<(u64, Hash), usize>> = vec![HashMap::new(); n];
    // Justification accounting for `findesc=1` (see `Justification`).
    let mut just_headers = 0u64;
    let mut just_headers_max = 0usize;
    let mut just_bytes = 0u64;
    let mut full_support_bytes = 0u64;
    // Peras state: the first round at which each node votes again
    // after a cooldown (it is cooling in round r iff r < cool_until),
    // and the report counters (honest nodes only).
    let mut cool_until = vec![0u64; n];
    let (mut certs_formed, mut cooldowns, mut weight_switches) = (0u64, 0u64, 0u64);
    // Settlement latency (see the module docs): first slot at which a
    // block was settled — by depth, or (Peras) by depth-or-certificate —
    // for every honest node at once.
    let mut settled_at: HashMap<Hash, u64> = HashMap::new();
    let mut cert_settled_at: HashMap<Hash, u64> = HashMap::new();
    let mut fin_settled_at: HashMap<Hash, u64> = HashMap::new();

    for slot in 0..slots_total {
        // Commitments for two epochs ahead enter the mempool.
        if params.slot_in_epoch(slot) == 0 {
            let e = params.epoch_of(slot) + 2;
            for (i, p) in pools.iter_mut().enumerate() {
                let c = p.prepare_commitment(e, params.slots_per_epoch);
                if miss == Some((i, e)) {
                    // The registration is never submitted: the pool has
                    // its key but no commitment lands for this epoch.
                    continue;
                }
                if late == Some((i, e)) {
                    // Deferred: the pool submits only shortly before
                    // rule 7.1's window closes (see `late_stash` below).
                    late_stash = Some(Registration::Commitment {
                        pool: p.pool_id(),
                        epoch: e,
                        commitment: c,
                    });
                    continue;
                }
                submit_reg(
                    &mut mempools,
                    &mut gossip,
                    i,
                    Registration::Commitment {
                        pool: p.pool_id(),
                        epoch: e,
                        commitment: c,
                    },
                    slot,
                    delay,
                    Some((&nodes, &all_blocks)),
                );
            }
            if let Some(t) = twin.as_mut() {
                t.prepare_commitment(e, params.slots_per_epoch);
            }
        }

        // LAM: plan the new epoch from the adversary's own current
        // view. A segment never spans an epoch boundary (the plan
        // enumerates one epoch's schedule), so a fork still held here
        // is flushed first — by construction the end-of-segment check
        // below has already released or abandoned it at its end slot.
        if let (Some(a), Mode::Lam) = (adv, mode) {
            if params.slot_in_epoch(slot) == 0 {
                if !private.is_empty() {
                    lam_abandoned += 1;
                    private.clear();
                }
                lam_active = None;
                fork = nodes[a].tip_hash();
                priv_tip = fork;
                let base = nodes[a].tip_hash();
                let view = nodes[a].state_at(&base).unwrap().clone();
                lam_segments = lam_plan(
                    &pools[a],
                    &view,
                    params.epoch_of(slot),
                    slot,
                    &params,
                    alpha,
                );
                lam_next = 0;
            }
        }

        // The deferred `late` submission enters the submitting pool's
        // own mempool at its slot (and gossips to peers from there).
        if late_stash.is_some() && Some(slot) == late_submit_slot {
            let reg = late_stash.take().unwrap();
            submit_reg(
                &mut mempools,
                &mut gossip,
                late.unwrap().0,
                reg,
                slot,
                delay,
                Some((&nodes, &all_blocks)),
            );
        }

        // Registration gossip arrives: a submission (or a rollback
        // re-broadcast) reaches a peer's mempool `delay` slots after it
        // was sent. Under the relay model (issue #95) a recipient of a
        // hop-k delivery with k < hop_limit also re-sends the
        // registration once per propagation — the first time it
        // receives a copy in flight — arriving `delay` slots later at
        // its own peers (hop k+1). Duplicates from other paths are
        // deduped by the mempool identity rule and never trigger a
        // re-send; the hop limit bounds in-flight forwarding only.
        {
            let mut keep = Vec::new();
            // Issue #124: the full-knowledge adversary's in-flight set
            // for this slot's relay decisions is the queue as it stood
            // when the delivery phase began — copies delivered in this
            // same phase still count as in flight.
            let inflight_snap: Vec<(usize, mempool::Identity)> = if gossip.policy.knowledge {
                gossip
                    .queue
                    .iter()
                    .map(|(_, to, r, _, _)| (*to, mempool::identity(r)))
                    .collect()
            } else {
                Vec::new()
            };
            for (at, to, reg, hop, prop) in gossip.queue.drain(..) {
                if at <= slot {
                    for &w in &watch {
                        if reg_pool(&reg) == pools[w].pool_id() {
                            *watch_arrivals.entry(w).or_default() += 1;
                        }
                    }
                    for &w in &anchor_watch {
                        if reg_pool(&reg) == pools[w].pool_id()
                            && matches!(reg, Registration::Anchor { .. })
                        {
                            *watch_anchor_arrivals.entry(w).or_default() += 1;
                        }
                    }
                    mempools[to].submit(reg.clone());
                    if hop < hop_limit {
                        if gossip.forwarded.insert((to, mempool::identity(&reg), prop)) {
                            let recipients = gossip_recipients(
                                gossip_policy.topo,
                                to,
                                gossip.policy,
                                gossip.policy.adversarial.then(|| SelectState {
                                    mempools: &mempools,
                                    id: mempool::identity(&reg),
                                    inflight: &inflight_snap,
                                    nodes: &nodes,
                                    all_blocks: &all_blocks,
                                }),
                                &mut gossip.rng,
                            );
                            gossip.deliveries += recipients.len() as u64;
                            for to2 in recipients {
                                keep.push((slot + delay, to2, reg.clone(), hop + 1, prop));
                            }
                        } else if gossip.regoss_props.contains(&prop) {
                            // Issue #102 (c): the forward-once key
                            // suppressed a relay re-send inside a
                            // rollback re-gossip propagation.
                            fwd_once_suppressed += 1;
                        }
                    }
                } else {
                    keep.push((at, to, reg, hop, prop));
                }
            }
            gossip.queue = keep;
        }

        // Anchored KES (SPEC §7b): at the start of each KES period every
        // pool submits its anchor for the next period, so it can land on
        // every branch before the pool's first header in that period.
        // Two delivery models (issue #87): `anchors=relay` puts the
        // anchor in the submitting pool's own mempool and gossips it to
        // peers like any registration — under `aeclipse=<pool>` the
        // eclipsed pool's anchors never leave its own node, so only its
        // blocks can carry them; `anchors=global` (default) keeps the
        // original model — one global known-anchor list offered to
        // every forger.
        let anchor_now = (kes == KesScheme::HashAnchored && params.slot_in_kes_period(slot) == 0)
            .then(|| params.kes_period_of(slot))
            .flatten();
        if let Some(now) = anchor_now {
            let next = now.checked_add(1);
            if anchor_relay {
                for i in 0..n {
                    let Some(reg) = next.and_then(|x| pools[i].anchor(x)) else {
                        continue;
                    };
                    if mask_has(aeclipse, i) {
                        // Never leaves its own node.
                        mempools[i].submit(reg);
                        continue;
                    }
                    submit_reg(
                        &mut mempools,
                        &mut gossip,
                        i,
                        reg,
                        slot,
                        delay,
                        Some((&nodes, &all_blocks)),
                    );
                }
            } else {
                known_anchors.retain(
                    |r| matches!(r, Registration::Anchor { anchor, .. } if anchor.period >= now),
                );
                known_anchors.extend(
                    pools
                        .iter_mut()
                        .filter_map(|p| next.and_then(|x| p.anchor(x))),
                );
            }
        }

        // Deliver due blocks. A block whose parent hasn't arrived waits.
        // A block that fails validation on this node is rejected and
        // dropped, counted by reason (issue #87): under `anchors=relay`
        // a header can arrive on a branch that never carried the anchor
        // its period half needs — the receiving node simply refuses it.
        loop {
            let mut progressed = false;
            let mut keep = Vec::new();
            for m in inbox.drain(..) {
                if m.at <= slot && nodes[m.to].contains(&m.block.header.body.prev) {
                    // Issue #177 (ring/rand only): the tip to compare a
                    // rollback against, read before the store moves. Under
                    // the default/mesh model `blocktopo_active` is None and
                    // nothing is read.
                    let old_tip = blocktopo_active.map(|_| nodes[m.to].tip_hash());
                    match nodes[m.to].add_block(&m.block) {
                        Ok(added) => {
                            // The recipient's mempool records the block's
                            // registrations as in-flight from this moment.
                            mempools[m.to].include_block(&m.block);
                            progressed = true;
                            // Issue #177 (ring/rand only): record the
                            // arrival delay of the first genuine acceptance,
                            // and classify tip switches that abandon blocks.
                            // Nothing is rescheduled, filtered or reordered.
                            if blocktopo_active.is_some() {
                                match added {
                                    Added::Duplicate => bt_dup_copies += 1,
                                    _ => {
                                        let d = slot.saturating_sub(m.block.header.body.slot);
                                        bt_arrivals += 1;
                                        bt_arrival_sum += d;
                                        bt_arrival_max = bt_arrival_max.max(d);
                                        match m.hop {
                                            1 => {
                                                bt_hop1.0 += 1;
                                                bt_hop1.1 += d;
                                                bt_hop1.2 = bt_hop1.2.max(d);
                                            }
                                            2 => {
                                                bt_hop2.0 += 1;
                                                bt_hop2.1 += d;
                                                bt_hop2.2 = bt_hop2.2.max(d);
                                            }
                                            _ => {
                                                bt_hop3.0 += 1;
                                                bt_hop3.1 += d;
                                                bt_hop3.2 = bt_hop3.2.max(d);
                                            }
                                        }
                                        if let Added::NewTip { rolled_back } = added {
                                            if rolled_back > 0 {
                                                if let Some(old) = old_tip {
                                                    let bh = m.block.header.hash();
                                                    let tie =
                                                        tie_break_switch(&nodes[m.to], &bh, &old);
                                                    // No forge-time snapshot: the cause
                                                    // cannot be separated, so leave the
                                                    // event to the residual bucket
                                                    // rather than allocating it.
                                                    let stale = bt_forge_info
                                                        .get(&bh)
                                                        .map(|&(fh, fr)| fh < fr);
                                                    if tie {
                                                        bt_rb_tie += 1;
                                                    } else if stale == Some(true) {
                                                        bt_rb_stale += 1;
                                                    } else if stale == Some(false) {
                                                        bt_rb_late += 1;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            // Topology-bound block channel (issue
                            // #162): first genuine acceptance — any
                            // result other than Duplicate stores the
                            // block — relays it once to the
                            // recipient's topological neighbours,
                            // excluding the sender, arriving `delay`
                            // slots after acceptance. Every later
                            // copy is a Duplicate and is not relayed,
                            // so a node forwards at most once per
                            // block. Blocks still awaiting a parent
                            // never reach this arm (they stay
                            // queued), and rejections are not
                            // relayed. Inert without `blocktopo=`.
                            if let Some(bt) = blocktopo_active {
                                if added != Added::Duplicate {
                                    for &to in &bt.adj[m.to] {
                                        if to == m.from {
                                            continue;
                                        }
                                        keep.push(Msg {
                                            at: slot + delay,
                                            to,
                                            from: m.to,
                                            hop: m.hop + 1,
                                            block: m.block.clone(),
                                        });
                                        bt_forwards += 1;
                                    }
                                }
                            }
                        }
                        Err(tesseract::ledger::Error::NoAnchor { .. }) => {
                            rejected_noanchor += 1;
                            if anchor_watch.contains(&m.to) {
                                *rejected_noanchor_watch.entry(m.to).or_default() += 1;
                            }
                        }
                        Err(tesseract::ledger::Error::PrunedParent) => {
                            // Issue #200: the parent's state was pruned
                            // as settled before this block arrived. Any
                            // chain through that parent would roll back
                            // more than k, so refusing loses no
                            // adoptable chain (only reachable under the
                            // opt-in prune= control).
                            prune_parent_refused += 1;
                        }
                        Err(_) => {
                            rejected_other += 1;
                        }
                    }
                } else {
                    keep.push(m);
                }
            }
            inbox = keep;
            if !progressed {
                break;
            }
        }

        if voting {
            // A node whose store gained a block may now support more.
            for i in 0..n {
                let c = nodes[i].block_count();
                if c != known[i] {
                    known[i] = c;
                    dirty[i] = true;
                }
            }
            // Deliver due votes. Every recipient verifies the signature.
            let mut keep = Vec::new();
            for m in vote_inbox.drain(..) {
                if m.at > slot {
                    keep.push(m);
                    continue;
                }
                if !vote::verify_vote(&committee, m.round, &m.block, &m.vote) {
                    bad_votes += 1;
                    continue;
                }
                let r = seen[m.to].entry(m.round).or_default();
                match r.get(&m.vote.seat) {
                    None => {
                        r.insert(m.vote.seat, (m.block, m.vote.clone()));
                        dirty[m.to] = true;
                    }
                    Some((b, _)) if *b != m.block => vote_equivocations += 1,
                    Some(_) => {}
                }
            }
            vote_inbox = keep;
            // Finalize from the last three rounds' votes.
            let cur = slot / round_len;
            if fin && fincert_any {
                // Certificate path: a block finalizes only behind a
                // verified Telescope certificate built from one round's
                // votes for that exact block (see the module docs).
                let p = tele_params.unwrap();
                for &i in &honest {
                    if !dirty[i] {
                        continue;
                    }
                    dirty[i] = false;
                    for r in cur.saturating_sub(2)..=cur {
                        let Some(vs) = seen[i].get(&r) else { continue };
                        if findesc {
                            // Descendant support: certify the highest block
                            // whose supporters (votes for it or any
                            // descendant) hold more than 2/3 of stake, with
                            // those votes as the certificate's ballots.
                            let Some(best) =
                                best_supported(&nodes[i], vs, &seat_stakes, stake_total)
                            else {
                                continue;
                            };
                            let support: Vec<Support> = vs
                                .values()
                                .filter(|(b, _)| nodes[i].is_ancestor(&best, b))
                                .map(|(b, v)| Support {
                                    block: *b,
                                    vote: v.clone(),
                                })
                                .collect();
                            if cert_tried[i].get(&(r, best)) == Some(&support.len()) {
                                continue;
                            }
                            cert_attempts += 1;
                            // The verifier sees only the certificate and its
                            // justification (the headers between the target
                            // and each ballot's block), never this node's
                            // store: ancestry is checked from the shipped
                            // headers alone.
                            let store = &nodes[i];
                            let justify = |blocks: &mut dyn Iterator<Item = &Hash>| {
                                Justification::build(store, &best, blocks)
                            };
                            let mut just: Option<Justification> = None;
                            let cert_len = if finsv {
                                let short: Vec<Support<ShortVote>> = support
                                    .iter()
                                    .map(|s| Support {
                                        block: s.block,
                                        vote: ShortVote::from(&s.vote),
                                    })
                                    .collect();
                                vote::prove_telescope(&p, r, &best, &short)
                                    .filter(|c| {
                                        just = justify(&mut c.votes.iter().map(|s| &s.block));
                                        just.as_ref().is_some_and(|j| {
                                            vote::verify_telescope_support_short(
                                                &committee,
                                                anchor_book.as_ref().unwrap(),
                                                &p,
                                                r,
                                                &best,
                                                c,
                                                j.oracle(),
                                            )
                                        })
                                    })
                                    .map(|c| c.encoded_len())
                            } else {
                                vote::prove_telescope(&p, r, &best, &support)
                                    .filter(|c| {
                                        just = justify(&mut c.votes.iter().map(|s| &s.block));
                                        just.as_ref().is_some_and(|j| {
                                            vote::verify_telescope_support(
                                                &committee,
                                                &p,
                                                r,
                                                &best,
                                                c,
                                                j.oracle(),
                                            )
                                        })
                                    })
                                    .map(|c| c.encoded_len())
                            };
                            // The full collection of supporting votes would
                            // need its own (larger or equal) justification.
                            let full_just = justify(&mut support.iter().map(|s| &s.block))
                                .map_or(0, |j| j.encoded_len());
                            let full_votes: usize =
                                support.iter().map(|s| 32 + s.vote.encoded_len()).sum();
                            let Some(cert_len) = cert_len else {
                                cert_failed += 1;
                                cert_tried[i].insert((r, best), support.len());
                                continue;
                            };
                            let j = just.expect("a verified certificate has a justification");
                            match nodes[i].finalize(&best) {
                                Ok(rb) => {
                                    fin_events += 1;
                                    fin_evidence_bytes += cert_len as u64;
                                    just_headers += j.headers.len() as u64;
                                    just_headers_max = just_headers_max.max(j.headers.len());
                                    just_bytes += j.encoded_len() as u64;
                                    full_support_bytes += (full_votes + full_just) as u64;
                                    if rb > 0 {
                                        fin_rollbacks += 1;
                                    }
                                }
                                Err(FinalizeError::Conflict) => fin_refused += 1,
                                Err(FinalizeError::Unknown) => {}
                                Err(FinalizeError::PrunedTarget) => {
                                    fin_refused += 1;
                                    // Issue #200: only reachable under
                                    // the opt-in prune= control.
                                    prune_target_refused += 1;
                                }
                            }
                            continue;
                        }
                        let mut by_target: HashMap<Hash, Vec<Vote>> = HashMap::new();
                        let mut stake_of: HashMap<Hash, u64> = HashMap::new();
                        for (seat, (b, v)) in vs {
                            by_target.entry(*b).or_default().push(v.clone());
                            *stake_of.entry(*b).or_default() += seat_stakes[*seat as usize];
                        }
                        let mut cands: Vec<Hash> = by_target
                            .keys()
                            .copied()
                            .filter(|b| {
                                3 * stake_of[b] > 2 * stake_total
                                    && nodes[i]
                                        .height_of(b)
                                        .is_some_and(|ht| ht > nodes[i].finalized_height())
                            })
                            .collect();
                        cands
                            .sort_by_key(|b| std::cmp::Reverse(nodes[i].height_of(b).unwrap_or(0)));
                        for best in cands {
                            let votes = &by_target[&best];
                            if cert_tried[i].get(&(r, best)) == Some(&votes.len()) {
                                continue; // already failed on this exact vote set
                            }
                            cert_attempts += 1;
                            let cert_len = if finsv {
                                let short: Vec<ShortVote> =
                                    votes.iter().map(ShortVote::from).collect();
                                vote::prove_telescope(&p, r, &best, &short)
                                    .filter(|c| {
                                        vote::verify_telescope_short(
                                            &committee,
                                            anchor_book.as_ref().unwrap(),
                                            &p,
                                            r,
                                            &best,
                                            c,
                                        )
                                    })
                                    .map(|c| c.encoded_len())
                            } else {
                                vote::prove_telescope(&p, r, &best, votes)
                                    .filter(|c| vote::verify_telescope(&committee, &p, r, &best, c))
                                    .map(|c| c.encoded_len())
                            };
                            let Some(cert_len) = cert_len else {
                                cert_failed += 1;
                                cert_tried[i].insert((r, best), votes.len());
                                continue;
                            };
                            match nodes[i].finalize(&best) {
                                Ok(rb) => {
                                    fin_events += 1;
                                    fin_evidence_bytes += cert_len as u64;
                                    if rb > 0 {
                                        fin_rollbacks += 1;
                                    }
                                    break; // ancestors come with it
                                }
                                Err(FinalizeError::Conflict) => fin_refused += 1,
                                Err(FinalizeError::Unknown) => {}
                                Err(FinalizeError::PrunedTarget) => {
                                    fin_refused += 1;
                                    // Issue #200: only reachable under
                                    // the opt-in prune= control.
                                    prune_target_refused += 1;
                                }
                            }
                        }
                    }
                }
            } else if fin {
                for &i in &honest {
                    if !dirty[i] {
                        continue;
                    }
                    dirty[i] = false;
                    for r in cur.saturating_sub(2)..=cur {
                        let Some(vs) = seen[i].get(&r) else { continue };
                        let Some(best) = best_supported(&nodes[i], vs, &seat_stakes, stake_total)
                        else {
                            continue;
                        };
                        if nodes[i].height_of(&best) <= Some(nodes[i].finalized_height()) {
                            continue;
                        }
                        match nodes[i].finalize(&best) {
                            Ok(rb) => {
                                fin_events += 1;
                                fin_evidence_bytes += vs
                                    .values()
                                    .map(|(_, v)| v.encoded_len() as u64)
                                    .sum::<u64>();
                                if rb > 0 {
                                    fin_rollbacks += 1;
                                }
                            }
                            Err(FinalizeError::Conflict) => fin_refused += 1,
                            Err(FinalizeError::Unknown) => {}
                            // A pruned target can only occur under the
                            // opt-in prune= control (issue #200); count
                            // it as refused.
                            Err(FinalizeError::PrunedTarget) => {
                                fin_refused += 1;
                                prune_target_refused += 1;
                            }
                        }
                    }
                }
            }
            seen.iter_mut().for_each(|m| m.retain(|&r, _| r + 3 > cur));

            // Peras: at a round boundary, certify from the round that
            // just ended. A node that was cooling during that round
            // ignores its votes (Peras's rule); a node that observes
            // no quorum enters cooldown for `cooldown_rounds` rounds.
            if peras && slot > 0 && slot % round_len == 0 {
                let r = slot / round_len;
                if r >= 2 {
                    for i in 0..n {
                        if cool_until[i] > r - 1 {
                            continue; // was cooling during round r-1
                        }
                        let Some(vs) = seen[i].get(&(r - 1)) else {
                            continue;
                        };
                        let mut support: HashMap<Hash, u64> = HashMap::new();
                        for (&seat, (target, _)) in vs {
                            *support.entry(*target).or_default() += seat_stakes[seat as usize];
                        }
                        let mut certified = false;
                        for (block, st) in &support {
                            if 4 * *st >= 3 * stake_total && nodes[i].record_boost(block, boost) {
                                certified = true;
                                if honest.contains(&i) {
                                    certs_formed += 1;
                                }
                            }
                        }
                        if certified {
                            if nodes[i].adopt_heaviest() && honest.contains(&i) {
                                weight_switches += 1;
                            }
                        } else {
                            cool_until[i] = r.saturating_add(cooldown_rounds);
                            // cooldown=0 skips no round, so it enters
                            // no cooldown to count (issue #431).
                            if cooldown_rounds > 0 && honest.contains(&i) {
                                cooldowns += 1;
                            }
                        }
                    }
                }
            }

            // Cast this round's votes.
            if slot > 0 && slot % round_len == 0 {
                let r = slot / round_len;
                for i in 0..n {
                    if peras && r < cool_until[i] {
                        continue; // cooling down: Peras casts no votes
                    }
                    let send = |inbox: &mut Vec<VoteMsg>,
                                to_half: Option<usize>,
                                block: Hash,
                                v: &Vote,
                                extra: u64| {
                        for to in 0..n {
                            let late = to_half.is_some_and(|h| to % 2 != h);
                            inbox.push(VoteMsg {
                                at: if to == i {
                                    slot
                                } else {
                                    slot + 1 + delay + if late { extra } else { 0 }
                                },
                                to,
                                round: r,
                                vote: v.clone(),
                                block,
                            });
                        }
                    };
                    if Some(i) == adv && mode == Mode::Coordinate {
                        // One vote per half, each for that half's branch.
                        let reps = [
                            honest.iter().copied().find(|t| t % 2 == 0),
                            honest.iter().copied().find(|t| t % 2 == 1),
                        ];
                        let targets: Vec<Option<Hash>> = reps
                            .iter()
                            .map(|rep| rep.and_then(|rp| vote_target(&nodes[rp], vdepth)))
                            .collect();
                        for (j, &st) in seats_of[i].iter().enumerate() {
                            if let Some(b0) = targets[0] {
                                if let Some(v) =
                                    vote::cast(&mut vote_keys[st], &committee, st as u32, r, &b0)
                                {
                                    votes_cast += 1;
                                    send(&mut vote_inbox, Some(0), b0, &v, cross);
                                }
                            }
                            if let (Some(b1), Some(tw)) = (targets[1], twin_votes.get_mut(j)) {
                                if targets[0] != Some(b1) {
                                    if let Some(v) = vote::cast(tw, &committee, st as u32, r, &b1) {
                                        votes_cast += 1;
                                        send(&mut vote_inbox, Some(1), b1, &v, cross);
                                    }
                                }
                            }
                        }
                        continue;
                    }
                    let Some(b) = vote_target(&nodes[i], vdepth) else {
                        continue;
                    };
                    for &st in &seats_of[i] {
                        if let Some(v) =
                            vote::cast(&mut vote_keys[st], &committee, st as u32, r, &b)
                        {
                            votes_cast += 1;
                            send(&mut vote_inbox, None, b, &v, 0);
                        }
                    }
                }
            }
        }

        // Rollback scan: a registration whose carrying block just left a
        // node's chain returns to THAT node's mempool, unless it also
        // landed on the chain that replaced the block. Each node's
        // mempool holds its own in-flight record for the block, so every
        // node that observed the rollback re-broadcasts independently —
        // and a node whose chain never contained the block re-broadcasts
        // nothing. A re-queued registration is gossiped to peers.
        for i in 0..n {
            let now = nodes[i].chain();
            if now == prev_chains[i] {
                continue;
            }
            let common = prev_chains[i]
                .iter()
                .zip(&now)
                .take_while(|(a, b)| a == b)
                .count();
            let surviving: Vec<Registration> = now[common..]
                .iter()
                .flat_map(|h| {
                    all_blocks
                        .get(h)
                        .map(|b| b.registrations.clone())
                        .unwrap_or_default()
                })
                .collect();
            let before: Vec<Registration> = mempools[i].pending().to_vec();
            for h in &prev_chains[i][common..] {
                // Issue #102: rolled_back_detail splits the
                // registrations a rollback did NOT re-queue by reason;
                // `resubmitted` keeps its exact old meaning.
                let out = mempools[i].rolled_back_detail(h, &surviving);
                resubmitted += out.requeued as u64;
                sup_landed += out.landed as u64;
                sup_pending += out.already_pending as u64;
                if out.no_record {
                    sup_norecord += 1;
                }
            }
            // What this node's scan just re-queued: count recoveries by
            // the submitting pool's own node, note the `late` scenario's
            // re-broadcasters, and gossip each re-queued registration.
            for reg in mempools[i].pending().to_vec() {
                if before.contains(&reg) {
                    continue;
                }
                if let Registration::Commitment { pool, .. } = &reg {
                    if *pool == pools[i].pool_id() {
                        own_recoveries += 1;
                    }
                }
                for &w in &watch {
                    if reg_pool(&reg) == pools[w].pool_id() {
                        if i == w {
                            *watch_own_requeues.entry(w).or_default() += 1;
                        } else {
                            *watch_peer_requeues.entry(w).or_default() += 1;
                        }
                    }
                }
                for &w in &anchor_watch {
                    if reg_pool(&reg) == pools[w].pool_id()
                        && matches!(reg, Registration::Anchor { .. })
                    {
                        if i == w {
                            *watch_anchor_own_requeues.entry(w).or_default() += 1;
                        } else {
                            *watch_anchor_peer_requeues.entry(w).or_default() += 1;
                        }
                    }
                }
                if let (Some((ch, _)), Some((lp, le))) = (late_carrying, late) {
                    if matches!(&reg, Registration::Commitment { pool, epoch, .. }
                        if *pool == pools[lp].pool_id() && *epoch == le)
                        && prev_chains[i][common..].contains(&ch)
                    {
                        if !late_rebroadcast_nodes.contains(&i) {
                            late_rebroadcast_nodes.push(i);
                        }
                        late_resubmitted = true;
                    }
                }
                if !mask_has(eclipse, i) {
                    // Issue #87: under `aeclipse=<pool>` the eclipsed
                    // pool's own anchors never leave its own node — a
                    // re-queue of one of its anchors is not gossiped
                    // out. Every other registration (and another pool's
                    // anchor) gossips as before.
                    let own_anchor = mask_has(aeclipse, i)
                        && matches!(
                            &reg,
                            Registration::Anchor { pool, .. }
                                if *pool == pools[i].pool_id()
                        );
                    // A rollback re-gossip is a fresh propagation (issue
                    // #95): fresh hop budget, fresh forward-once budget.
                    let prop = gossip.next_prop;
                    gossip.next_prop += 1;
                    // Issue #102 (c): record the re-gossip's propagation
                    // id so forward-once suppressions inside it can be
                    // attributed in the drain loop.
                    gossip.regoss_props.insert(prop);
                    // Issue #124: the in-flight set is the queue as it
                    // stands before this re-gossip is queued.
                    let inflight: Vec<(usize, mempool::Identity)> = if gossip.policy.knowledge {
                        gossip
                            .queue
                            .iter()
                            .map(|(_, to, r, _, _)| (*to, mempool::identity(r)))
                            .collect()
                    } else {
                        Vec::new()
                    };
                    let recipients = if own_anchor {
                        Vec::new()
                    } else {
                        gossip_recipients(
                            gossip_policy.topo,
                            i,
                            gossip.policy,
                            gossip.policy.adversarial.then(|| SelectState {
                                mempools: &mempools,
                                id: mempool::identity(&reg),
                                inflight: &inflight,
                                nodes: &nodes,
                                all_blocks: &all_blocks,
                            }),
                            &mut gossip.rng,
                        )
                    };
                    // Issue #102 (b): a re-gossip whose every recipient
                    // already holds the registration — pending, in
                    // flight, or on the recipient's chain — is a no-op;
                    // counted here, not conjectured (only under `hops`,
                    // where the instrumentation is on).
                    if hops.is_some() && !recipients.is_empty() {
                        let id = mempool::identity(&reg);
                        let all_hold = recipients.iter().all(|&to| {
                            mempools[to].holds(&id)
                                || nodes[to].chain().iter().any(|h| {
                                    all_blocks
                                        .get(h)
                                        .map(|b| {
                                            b.registrations
                                                .iter()
                                                .any(|r| mempool::identity(r) == id)
                                        })
                                        .unwrap_or(false)
                                })
                        });
                        if all_hold {
                            regossip_all_holders += 1;
                        }
                    }
                    gossip.deliveries += recipients.len() as u64;
                    for to in recipients {
                        gossip.queue.push((slot + delay, to, reg.clone(), 1, prop));
                    }
                }
            }
            // The `late` scenario's event: the carrying block leaves a
            // chain after rule 7.1's window has closed.
            if let (Some((ch, _)), Some(d)) = (late_carrying, late_deadline) {
                if slot > d
                    && late_rolled_back_at.is_none()
                    && prev_chains[i][common..].contains(&ch)
                {
                    late_rolled_back_at = Some(slot);
                }
            }
            prev_chains[i] = now;
        }

        // LAM: start the next planned segment when its first slot
        // arrives. The plan was computed against an earlier fork base;
        // the epoch nonce is branch-local, so a late previous-epoch
        // block can have changed the schedule since — if the segment's
        // first slot is not a leader slot on the current tip's state,
        // the plan has drifted: recompute it for the rest of the epoch
        // and start its first segment instead if it begins here.
        if let (Some(a), Mode::Lam) = (adv, mode) {
            if lam_active.is_none()
                && lam_next < lam_segments.len()
                && slot >= lam_segments[lam_next].0
            {
                let base = nodes[a].tip_hash();
                let mut view = nodes[a].state_at(&base).unwrap().clone();
                let starts_here = lam_segments[lam_next].0 == slot
                    && pools[a].check_leader(&mut view, slot).is_some();
                if starts_here {
                    fork = base;
                    priv_tip = base;
                    lam_active = Some(lam_next);
                    lam_next += 1;
                    lam_started += 1;
                } else {
                    let view = nodes[a].state_at(&base).unwrap().clone();
                    lam_segments = lam_plan(
                        &pools[a],
                        &view,
                        params.epoch_of(slot),
                        slot,
                        &params,
                        alpha,
                    );
                    lam_next = 0;
                    if !lam_segments.is_empty() && lam_segments[0].0 == slot {
                        let mut view = nodes[a].state_at(&base).unwrap().clone();
                        if pools[a].check_leader(&mut view, slot).is_some() {
                            fork = base;
                            priv_tip = base;
                            lam_active = Some(0);
                            lam_next = 1;
                            lam_started += 1;
                        }
                    }
                }
            }
        }

        // Leaders forge on their own view of the best chain; the withholder
        // on its private tip.
        let mut leaders = 0;
        for i in 0..n {
            if Some(i) == adv && mode == Mode::Coordinate {
                // Coordinating equivocator (see the mode list at the top):
                // one block per network half, each forged on that half's
                // own current tip — taken from a representative honest
                // node's store — and released to the other half only after
                // the `cross` window. Half 0 is signed by the adversary's
                // own key, half 1 by the cloned twin key.
                let reps: [Option<usize>; 2] = [
                    honest.iter().copied().find(|t| t % 2 == 0),
                    honest.iter().copied().find(|t| t % 2 == 1),
                ];
                let mut led = false;
                let mut published_first = false;
                for (half, rep) in reps.iter().enumerate() {
                    let Some(rep) = *rep else { continue };
                    let base = nodes[rep].tip_hash();
                    let mut view = nodes[rep].state_at(&base).unwrap().clone();
                    let regs = if anchor_relay {
                        relay_regs(&view, &carrying_for(&mempools[rep], slot, &params))
                    } else {
                        branch_regs(
                            &view,
                            &carrying_for(&mempools[rep], slot, &params),
                            &known_anchors,
                        )
                    };
                    let forged = if half == 0 {
                        if pools[i].check_leader(&mut view, slot).is_none() {
                            None
                        } else {
                            pools[i].forge_block(&mut view, slot, regs)
                        }
                    } else if let Some(t) = twin.as_mut() {
                        if t.check_leader(&mut view, slot).is_none() {
                            None
                        } else {
                            let mut reversed = regs;
                            reversed.reverse();
                            let mut payload = b"tesseract/netsim/rival".to_vec();
                            payload.extend_from_slice(&slot.to_le_bytes());
                            t.forge_block_with_payload(&mut view, slot, reversed, &payload)
                        }
                    } else {
                        None
                    };
                    let Some(block) = forged else { continue };
                    led = true;
                    // Validity is parent-state-determined: check against a
                    // clone of the parent state before publishing, exactly
                    // as recipients will. An invalid block is never
                    // published and its registrations stay in the mempool.
                    let mut check = nodes[rep].state_at(&base).unwrap().clone();
                    if check.apply_block(&block).is_err() {
                        invalid += 1;
                        if watch.contains(&i) {
                            *watch_invalid.entry(i).or_default() += 1;
                        }
                        continue;
                    }
                    produced += 1;
                    if half == 1 && published_first {
                        equivocations += 1;
                    }
                    if half == 0 {
                        published_first = true;
                        // The adversary's own node follows half 0's branch
                        // when it can (the parent may not have reached it).
                        // The parent came from another node's tip, so
                        // this store may hold it with its state pruned:
                        // count that refusal like a delivery refusal.
                        if matches!(
                            nodes[i].add_block(&block),
                            Err(tesseract::ledger::Error::PrunedParent)
                        ) {
                            prune_parent_refused += 1;
                        }
                    }
                    mempools[i].include_block(&block);
                    all_blocks.insert(block.header.hash(), block.clone());
                    for to in (0..n).filter(|&t| t != i) {
                        let at = if to % 2 == half {
                            slot + 1 + delay
                        } else {
                            slot + 1 + delay + cross
                        };
                        deliver(&mut inbox, at, to, i, &block);
                    }
                }
                if led {
                    leaders += 1;
                }
                continue;
            }
            let base = if Some(i) == adv
                && (mode == Mode::Withhold || (mode == Mode::Lam && lam_active.is_some()))
            {
                priv_tip
            } else {
                nodes[i].tip_hash()
            };
            let mut view = nodes[i].state_at(&base).unwrap().clone();
            if pools[i].check_leader(&mut view, slot).is_none() {
                continue;
            }
            leaders += 1;
            if Some(i) == adv
                && mode == Mode::Grind
                && grind_prefers_drop(&pools[i], &mut view, slot, &params)
            {
                // Dropped, not withheld: once the epoch ends, a late release
                // can no longer change the nonce it was priced against.
                ground += 1;
                continue;
            }
            let regs = if anchor_relay {
                relay_regs(&view, &carrying_for(&mempools[i], slot, &params))
            } else {
                branch_regs(
                    &view,
                    &carrying_for(&mempools[i], slot, &params),
                    &known_anchors,
                )
            };
            let Some(block) = pools[i].forge_block(&mut view, slot, regs.clone()) else {
                continue;
            };
            // Issue #177 (ring/rand only): stale-tip classification input
            // for this block, measured at forge time — before the forger's
            // own store takes it, so the forger's height is the tip it
            // forged on, and the frontier is the maximum tip height over
            // all nodes at that same moment. Pure reads: no delivery,
            // schedule or store state is changed.
            if blocktopo_active.is_some() {
                let forger_h = nodes[i].height();
                let frontier = (0..n).map(|j| nodes[j].height()).max().unwrap_or(0);
                bt_forge_info.insert(block.header.hash(), (forger_h, frontier));
            }
            // A pool leads with its local iVRF key whether or not its
            // commitment for the epoch landed on this branch; if it did
            // not, the block is invalid against its parent's state, every
            // node would reject it, and it is never published. Its
            // registrations stay in the mempool — no block carries them.
            if nodes[i].add_block(&block).is_err() {
                invalid += 1;
                if watch.contains(&i) {
                    *watch_invalid.entry(i).or_default() += 1;
                }
                if late == Some((i, params.epoch_of(slot))) {
                    late_invalid += 1;
                }
                continue;
            }
            produced += 1;
            // The forger's own mempool records the block at once — its
            // node's chain store holds it, withheld or not. Every other
            // node's mempool records it only on delivery, so a withheld
            // block drains just the adversary's own mempool: honest
            // mempools still hold its registrations pending and can
            // carry them in their own blocks (an abandoned private chain
            // must not swallow other pools' registrations).
            mempools[i].include_block(&block);
            // The `late` scenario: remember the block that currently
            // carries the deferred commitment, and the slot it lands.
            // (An in-window rollback re-queues the commitment and a
            // later block carries it again; the latest carrier is the
            // one whose rollback can lose it.)
            if let Some((lp, le)) = late {
                let pid = pools[lp].pool_id();
                if block.registrations.iter().any(|r| {
                    matches!(r, Registration::Commitment { pool, epoch, .. }
                        if *pool == pid && *epoch == le)
                }) {
                    late_carrying = Some((block.header.hash(), slot));
                    late_carrier_pool = Some(i);
                }
            }
            all_blocks.insert(block.header.hash(), block.clone());
            if Some(i) != adv {
                // Topology-bound block channel (issue #162): under
                // `blocktopo=<ring|rand>` the block goes to the
                // leader's topological neighbours only (hop 1,
                // arriving one delay step after forging); each
                // recipient relays it once on first genuine
                // acceptance (the delivery loop above). Without the
                // flag — or with `blocktopo=mesh` — the default
                // model: every other node, directly, no relay.
                match blocktopo_active {
                    Some(bt) => {
                        for &to in &bt.adj[i] {
                            deliver(&mut inbox, slot + 1 + delay, to, i, &block);
                            bt_first_hop += 1;
                        }
                    }
                    None => {
                        for to in (0..n).filter(|&t| t != i) {
                            deliver(&mut inbox, slot + 1 + delay, to, i, &block);
                        }
                    }
                }
                continue;
            }
            match mode {
                Mode::Coordinate => {
                    unreachable!("the coordinating adversary is handled above and continues")
                }
                Mode::Withhold => {
                    priv_tip = block.header.hash();
                    private.push(block);
                }
                Mode::Lam => {
                    if lam_active.is_some() {
                        // Inside a planned segment: withhold; the
                        // end-of-segment check below releases it.
                        priv_tip = block.header.hash();
                        private.push(block);
                    } else {
                        // Outside any segment the LAM adversary
                        // publishes immediately, like an honest pool.
                        for to in (0..n).filter(|&t| t != i) {
                            deliver(&mut inbox, slot + 1 + delay, to, i, &block);
                        }
                    }
                }
                Mode::Grind => {
                    for to in (0..n).filter(|&t| t != i) {
                        deliver(&mut inbox, slot + 1 + delay, to, i, &block);
                    }
                }
                Mode::Equivocate => {
                    // Forge the twin's rival block for the same slot on the
                    // same parent: `forge_block_with_payload` reads the tip
                    // from `view` without applying `block` to it, so the
                    // twin sees the same parent. The rival carries the
                    // same registrations in reverse order plus a payload
                    // the original does not have, so the bodies differ in
                    // every led slot — with no registration in flight the
                    // payload alone differs (and the hash KES is
                    // deterministic, so a byte-identical rival would not
                    // even be a second block). If the twin cannot sign,
                    // fall back to publishing the one block to everyone.
                    let mut reversed = regs;
                    reversed.reverse();
                    let mut payload = b"tesseract/netsim/rival".to_vec();
                    payload.extend_from_slice(&slot.to_le_bytes());
                    let rival = twin.as_mut().and_then(|t| {
                        t.forge_block_with_payload(&mut view, slot, reversed, &payload)
                    });
                    match rival {
                        Some(rival) => {
                            produced += 1;
                            equivocations += 1;
                            // The adversary knows both its blocks, so its
                            // own node can follow whichever branch wins.
                            let _ = nodes[i].add_block(&rival);
                            mempools[i].include_block(&rival);
                            all_blocks.insert(rival.header.hash(), rival.clone());
                            // Each half sees one version first; gossip shows
                            // it the other a few slots later.
                            for to in (0..n).filter(|&t| t != i) {
                                let (first, second) = if to % 2 == 0 {
                                    (&block, &rival)
                                } else {
                                    (&rival, &block)
                                };
                                deliver(&mut inbox, slot + 1 + delay, to, i, first);
                                deliver(&mut inbox, slot + 1 + 2 * delay + 2, to, i, second);
                            }
                        }
                        None => {
                            for to in (0..n).filter(|&t| t != i) {
                                deliver(&mut inbox, slot + 1 + delay, to, i, &block);
                            }
                        }
                    }
                }
            }
        }
        if leaders > 1 {
            battles += 1;
        }

        // Withholder: release, give up, or keep building.
        if let (Some(a), Mode::Withhold) = (adv, mode) {
            let honest_best = honest.iter().map(|&i| nodes[i].height()).max().unwrap();
            let priv_h = nodes[a].height_of(&priv_tip).unwrap();
            let fork_h = nodes[a].height_of(&fork).unwrap();
            let past_fork = honest_best.saturating_sub(fork_h);
            if !private.is_empty() && priv_h > honest_best && past_fork >= target {
                releases += 1;
                for b in private.drain(..) {
                    // Recipients' mempools record the block on delivery;
                    // the forger's own recorded it at forge time.
                    for to in (0..n).filter(|&t| t != a) {
                        deliver(&mut inbox, slot + 1, to, a, &b);
                    }
                }
                fork = priv_tip;
            } else if private.is_empty()
                || honest_best >= priv_h.saturating_add(give_up)
                || past_fork > k
            {
                if !private.is_empty() {
                    abandoned += 1;
                    private.clear();
                }
                fork = nodes[a].tip_hash();
                priv_tip = fork;
            }
        }

        // LAM: end-of-segment release, or abandon a segment the honest
        // chain has outrun. A release publishes the whole segment at
        // once (arriving next slot, the withholder's advantage); after
        // either outcome the rest of the epoch is replanned from the
        // adversary's new base.
        if let (Some(a), Mode::Lam) = (adv, mode) {
            if let Some(idx) = lam_active {
                let (seg_start, seg_end) = lam_segments[idx];
                let honest_best = honest.iter().map(|&i| nodes[i].height()).max().unwrap();
                let priv_h = nodes[a].height_of(&priv_tip).unwrap();
                let fork_h = nodes[a].height_of(&fork).unwrap();
                let past_fork = honest_best.saturating_sub(fork_h);
                let done = if slot >= seg_end {
                    for b in private.drain(..) {
                        // Recipients' mempools record the block on
                        // delivery; the forger's own recorded it at
                        // forge time.
                        for to in (0..n).filter(|&t| t != a) {
                            deliver(&mut inbox, slot + 1, to, a, &b);
                        }
                    }
                    lam_releases += 1;
                    fork = priv_tip;
                    true
                } else if slot > seg_start
                    && (honest_best >= priv_h.saturating_add(give_up) || past_fork > k)
                {
                    if !private.is_empty() {
                        lam_abandoned += 1;
                        private.clear();
                    }
                    fork = nodes[a].tip_hash();
                    priv_tip = fork;
                    true
                } else {
                    false
                };
                if done {
                    lam_active = None;
                    let base = nodes[a].tip_hash();
                    let view = nodes[a].state_at(&base).unwrap().clone();
                    lam_segments = lam_plan(
                        &pools[a],
                        &view,
                        params.epoch_of(slot),
                        slot + 1,
                        &params,
                        alpha,
                    );
                    lam_next = 0;
                }
            }
        }

        // Common prefix at depth `settle`, checked every slot.
        let chains: Vec<Vec<Hash>> = honest.iter().map(|&i| nodes[i].chain()).collect();
        let pruned = |c: &[Hash]| c.len().saturating_sub(settle_depth);
        if chains
            .iter()
            .any(|x| chains.iter().any(|y| !y.starts_with(&x[..pruned(x)])))
        {
            prefix_broken_slots += 1;
        }

        // Settlement tracking: count, per block, in how many honest
        // nodes' chains it is already `settle` deep — and, under Peras,
        // in how many it is that deep or carries a certificate boost.
        {
            let mut depth_ok: HashMap<Hash, usize> = HashMap::new();
            let mut cert_ok: HashMap<Hash, usize> = HashMap::new();
            for &i in &honest {
                let c = nodes[i].chain();
                for (idx, h) in c.iter().enumerate() {
                    if c.len() - 1 - idx >= settle_depth {
                        *depth_ok.entry(*h).or_default() += 1;
                        *cert_ok.entry(*h).or_default() += 1;
                    } else if peras && nodes[i].boost_of(h) > 0 {
                        *cert_ok.entry(*h).or_default() += 1;
                    }
                }
            }
            for (h, cnt) in depth_ok {
                if cnt == honest.len() {
                    settled_at.entry(h).or_insert(slot);
                }
            }
            if peras {
                for (h, cnt) in cert_ok {
                    if cnt == honest.len() {
                        cert_settled_at.entry(h).or_insert(slot);
                    }
                }
            }
        }

        // Finality latency tracking: a block is fin-settled once every
        // honest node's finalized block is that block or a descendant of
        // it. A node's chain never leaves its finalized block, so the
        // finalized prefix of its current chain — the first
        // `finalized_height` entries — is exactly what it has finalized.
        if fin {
            let mut fin_ok: HashMap<Hash, usize> = HashMap::new();
            for &i in &honest {
                let c = nodes[i].chain();
                let fh = (nodes[i].finalized_height() as usize).min(c.len());
                for h in c.iter().take(fh) {
                    *fin_ok.entry(*h).or_default() += 1;
                }
            }
            for (h, cnt) in fin_ok {
                if cnt == honest.len() {
                    fin_settled_at.entry(h).or_insert(slot);
                }
            }
        }

        // Finality safety: no two honest nodes hold conflicting finalized blocks.
        if fin {
            let f: Vec<Hash> = honest.iter().map(|&i| nodes[i].finalized()).collect();
            if f.iter().any(|a| {
                f.iter().any(|b| {
                    !global_ancestor(&all_blocks, a, b) && !global_ancestor(&all_blocks, b, a)
                })
            }) {
                fin_conflict_slots += 1;
            }
        }

        // Issue #200: opt-in settled-state pruning. At each positive
        // multiple of `prune`, every node drops the states of its
        // tip-ancestors more than k behind it (SPEC §8a: an explicit
        // operator call). Inert without the flag — the default path
        // never calls `prune_settled`, and the report stays
        // byte-identical.
        if prune_period > 0 && slot > 0 && slot % prune_period == 0 {
            for node in &mut nodes {
                node.prune_settled();
            }
        }
    }

    // Report from honest nodes' point of view.
    let final_chain = &nodes[honest[0]].chain();
    let deepest = honest.iter().map(|&i| nodes[i].max_rollback).max().unwrap();
    let prefix_held = prefix_broken_slots == 0 && deepest <= settle;
    let adv_blocks = adv.map_or(0, |a| {
        let id = pools[a].pool_id();
        final_chain
            .iter()
            .filter(|h| block_pool(&nodes[honest[0]], h) == Some(id))
            .count()
    });
    let slots = slots_total;
    let f = params.active_slot_coeff;

    println!("Tesseract network simulation");
    println!(
        "  {n} pools, {epochs} epochs ({slots} slots), f = {}/{}, delay = {delay} slots, k = {k}, seed = {seed}",
        f.0, f.1
    );
    match adv {
        Some(_) => {
            let strategy = match mode {
                Mode::Withhold => "private-chain attack",
                Mode::Equivocate => "equivocating (two blocks per led slot)",
                Mode::Grind => "grinding the epoch nonce by selective publication",
                Mode::Coordinate => {
                    "coordinating equivocation (per-half branches, timed cross-release)"
                }
                Mode::Lam => {
                    "lookahead-aware withholding (segments planned from its own epoch schedule)"
                }
            };
            println!(
                "  adversary: pool 0 with {:.0}% of stake, {strategy}",
                alpha * 100.0
            );
        }
        None => println!("  no adversary"),
    }
    let header_bytes: usize = all_blocks.values().map(|b| b.header.size()).sum();
    println!(
        "  KES: {kes:?}; mean header {} bytes over {} blocks",
        header_bytes / all_blocks.len().max(1),
        all_blocks.len()
    );
    if kes == KesScheme::HashAnchored {
        // SPEC §7b: a header whose period anchor is not yet on its
        // branch carries the full signature and registers the anchor
        // itself; every later header in that period is the short form.
        let self_anchored = all_blocks
            .values()
            .filter(|b| matches!(b.header.kes_sig, Some(KesSig::Hash(_))))
            .count();
        println!(
            "  self-anchoring headers (full signature, anchor not yet on the branch): {self_anchored} of {}",
            all_blocks.len()
        );
    }
    println!("blocks forged: {produced}; slots with more than one leader: {battles}");
    println!("registrations re-submitted after rollbacks: {resubmitted}");
    println!("re-submissions recovered by the submitting pool's own node: {own_recoveries}");
    // Pending-set pressure (issue #93): printed only under `pending=<n>`,
    // so the default report is unchanged. The split separates the two
    // pressure outcomes: evictions whose victim was an unprotected fresh
    // submission (the policy working as designed) vs the protected
    // re-broadcast fallback (the recovery path the bound discarded),
    // plus fresh submissions the bound refused outright.
    if pending_cap.is_some() {
        let ev: u64 = mempools.iter().map(|m| m.evicted()).sum();
        let ev_rb: u64 = mempools.iter().map(|m| m.evicted_rebroadcast()).sum();
        let ev_unprot = ev - ev_rb;
        let refused: u64 = mempools.iter().map(|m| m.refused_fresh()).sum();
        println!(
            "pending-set pressure (bound {pending_bound} across {n} nodes): evictions {ev} — unprotected fresh {ev_unprot}, protected re-broadcast {ev_rb}; fresh submissions refused (pending set full of re-broadcasts): {refused}"
        );
    }
    if let Some((mp, me)) = miss {
        let store = &nodes[honest[0]];
        let mid = pools[mp].pool_id();
        let in_epoch = |h: &Hash| {
            store
                .header(h)
                .is_some_and(|hd| params.epoch_of(hd.body.slot) == me)
        };
        let missed_blocks = final_chain
            .iter()
            .filter(|h| in_epoch(h) && block_pool(store, h) == Some(mid))
            .count();
        let other_blocks = final_chain
            .iter()
            .filter(|h| in_epoch(h) && block_pool(store, h) != Some(mid))
            .count();
        println!(
            "missed registration: pool {mp} submitted no commitment for epoch {me}; blocks in epoch {me} on the honest chain: pool {mp} {missed_blocks}, all other pools {other_blocks}"
        );
    }
    if let Some((lp, le)) = late {
        let store = &nodes[honest[0]];
        let lid = pools[lp].pool_id();
        let in_epoch = |h: &Hash| {
            store
                .header(h)
                .is_some_and(|hd| params.epoch_of(hd.body.slot) == le)
        };
        let late_blocks = final_chain
            .iter()
            .filter(|h| in_epoch(h) && block_pool(store, h) == Some(lid))
            .count();
        let other_blocks = final_chain
            .iter()
            .filter(|h| in_epoch(h) && block_pool(store, h) != Some(lid))
            .count();
        let deadline = late_deadline.unwrap();
        match (late_carrying, late_rolled_back_at) {
            (Some((_, landed)), Some(rb)) => println!(
                "late re-submission: pool {lp} commitment for epoch {le} landed at slot {landed} in a block forged by pool {}; its carrying block rolled back at slot {rb}, after rule 7.1's window closed (last on-time landing slot {deadline}); re-submitted by the mempool: {late_resubmitted}; re-broadcast by nodes: {late_rebroadcast_nodes:?}; pool {lp} blocks in epoch {le} invalid for want of the commitment: {late_invalid}; blocks in epoch {le} on the honest chain: pool {lp} {late_blocks}, all other pools {other_blocks}",
                late_carrier_pool.unwrap()
            ),
            _ => {
                let landed = late_carrying.map_or("none".into(), |(_, s)| s.to_string());
                let rb = late_rolled_back_at.map_or("none".into(), |s| s.to_string());
                println!(
                    "late re-submission: pool {lp} commitment for epoch {le} did not complete the scripted path (landed at slot {landed}, rolled back after the deadline at slot {rb})"
                );
            }
        }
    }
    for &e in &watch {
        let store = &nodes[honest[0]];
        let eid = pools[e].pool_id();
        let per_epoch: Vec<usize> = (0..epochs)
            .map(|ep| {
                final_chain
                    .iter()
                    .filter(|h| {
                        block_pool(store, h) == Some(eid)
                            && store
                                .header(h)
                                .is_some_and(|hd| params.epoch_of(hd.body.slot) == ep)
                    })
                    .count()
            })
            .collect();
        let cut = if eclipse != 0 {
            "registration gossip cut in both directions (block delivery unaffected)"
        } else {
            "watched, gossip not cut (control run)"
        };
        println!(
            "gossip eclipse: pool {e} node's {cut}; gossip deliveries of pool {e} registrations to peers: {}; re-queues of pool {e} registrations after rollbacks: {} by its own node, {} by peers; pool {e} blocks forged on a branch missing a registration (invalid, never published): {}; pool {e} blocks on the honest chain by epoch: {per_epoch:?}",
            watch_arrivals.get(&e).copied().unwrap_or(0),
            watch_own_requeues.get(&e).copied().unwrap_or(0),
            watch_peer_requeues.get(&e).copied().unwrap_or(0),
            watch_invalid.get(&e).copied().unwrap_or(0)
        );
    }
    for &w in &anchor_watch {
        let store = &nodes[honest[0]];
        let eid = pools[w].pool_id();
        let per_epoch: Vec<usize> = (0..epochs)
            .map(|ep| {
                final_chain
                    .iter()
                    .filter(|h| {
                        block_pool(store, h) == Some(eid)
                            && store
                                .header(h)
                                .is_some_and(|hd| params.epoch_of(hd.body.slot) == ep)
                    })
                    .count()
            })
            .collect();
        if anchor_relay {
            let cut = if mask_has(aeclipse, w) {
                "period anchors never leave its own node via gossip (its blocks still carry them; registration and block gossip unaffected)"
            } else {
                "watched, anchor gossip not cut (control run)"
            };
            println!(
                "anchor relay (relay): pool {w} — {cut}; gossip deliveries of pool {w} period anchors to peers: {}; re-queues of pool {w} anchors after rollbacks: {} by its own node, {} by peers; headers rejected for a missing anchor on delivery: {rejected_noanchor} (on pool {w}'s node: {}); pool {w} blocks on the honest chain by epoch: {per_epoch:?}",
                watch_anchor_arrivals.get(&w).copied().unwrap_or(0),
                watch_anchor_own_requeues.get(&w).copied().unwrap_or(0),
                watch_anchor_peer_requeues.get(&w).copied().unwrap_or(0),
                rejected_noanchor_watch.get(&w).copied().unwrap_or(0)
            );
        } else {
            println!(
                "anchor relay (global): pool {w} watched; anchors ride the global known-anchor list (no gossip path — the anchor counters are structurally zero); pool {w} blocks on the honest chain by epoch: {per_epoch:?}"
            );
        }
    }
    if rejected_other > 0 {
        println!(
            "blocks delivered but rejected for a reason other than a missing anchor: {rejected_other}"
        );
    }
    // Topology (issue #122): printed only under `topo=`, so the
    // default report stays byte-identical. Block propagation is
    // topology-free, so the cut applies to registration gossip only.
    if topo_flag.is_some() {
        println!(
            "gossip topology: {}; registration-gossip sends reach topological neighbours only (block propagation unaffected)",
            topo.kind
        );
    }
    // Topology-bound block channel (issue #162): printed only under
    // `blocktopo=` with a ring/rand topology, so the default report
    // stays byte-identical.
    if let Some(bt) = blocktopo_active {
        println!(
            "block topology: {}; honest block channel: first-hop deliveries {bt_first_hop}, relayed deliveries {bt_forwards} (a node relays a block it first accepts once to its topological neighbours excluding the sender, arriving delay slots after acceptance; blocks awaiting a parent, duplicates and rejections are not relayed; registration gossip unaffected)",
            bt.kind
        );
        // Issue #177: arrival-delay and rollback-cause decomposition of
        // the topology-bound block channel — same gate as the #162 line,
        // so the default report stays byte-identical.
        let reported = honest.iter().map(|&i| nodes[i].rollbacks).sum::<u64>();
        let classified = bt_rb_tie + bt_rb_stale + bt_rb_late;
        let other = reported.saturating_sub(classified);
        let mean = if bt_arrivals > 0 {
            bt_arrival_sum as f64 / bt_arrivals as f64
        } else {
            0.0
        };
        let m1 = if bt_hop1.0 > 0 {
            bt_hop1.1 as f64 / bt_hop1.0 as f64
        } else {
            0.0
        };
        let m2 = if bt_hop2.0 > 0 {
            bt_hop2.1 as f64 / bt_hop2.0 as f64
        } else {
            0.0
        };
        let m3 = if bt_hop3.0 > 0 {
            bt_hop3.1 as f64 / bt_hop3.0 as f64
        } else {
            0.0
        };
        println!(
            "blocktopo arrival & rollback decomposition (issue #177): first-accept arrivals {bt_arrivals}, mean {mean:.1} / max {bt_arrival_max} slots after the forge slot (hop 1: {} arrivals, mean {m1:.1} / max {}; hop 2: {}, mean {m2:.1} / max {}; hop 3+: {}, mean {m3:.1} / max {}); copies not first-accepted: duplicates {bt_dup_copies}, rejected {} (missing anchor {rejected_noanchor}, other {rejected_other}), still queued at run end {} (parent never arrived or slot never due); rollback cause split of the {reported} store-reported rollbacks: tie-break {bt_rb_tie}, stale-tip forge {bt_rb_stale}, late arrival {bt_rb_late}, other {other} (residual; expected 0)",
            bt_hop1.0,
            bt_hop1.2,
            bt_hop2.0,
            bt_hop2.2,
            bt_hop3.0,
            bt_hop3.2,
            rejected_noanchor + rejected_other,
            inbox.len()
        );
    }
    if let Some(f) = fanout {
        let rule = if know_select {
            "adversarial selection with full local knowledge: the recipients are the f eligible peers that minimise distinct new holders of the gossiped registration — settled holders (a block on the peer's own chain already carries it) first, then peers with a copy already in flight, then pending-set holders, then index order; no random draws"
        } else if adv_select {
            "adversarial selection: the recipients are the f eligible peers that minimise distinct new holders of the gossiped registration — pending-set holders first, then index order; no random draws"
        } else {
            "deterministic, seed-derived"
        };
        println!(
            "gossip fanout: at most {f} peers per registration-gossip send ({rule}); registration gossip deliveries scheduled: {}",
            gossip.deliveries
        );
    }
    if let Some(h) = hops {
        println!(
            "gossip relay: at most {hop_limit} send events per registration propagation (one hop per delay step; a node re-sends a registration it received at most once per propagation; relay sends take the same recipient rule as originating sends; hops={h}); registration gossip deliveries scheduled: {}",
            gossip.deliveries
        );
        println!(
            "relay suppression counters (issue #102): rolled-back registrations not re-queued — landed on the replacing chain: {sup_landed}, already pending on the rolling-back node: {sup_pending}, carrying block with no in-flight record: {sup_norecord}; rollback re-gossips fired with every recipient already holding the registration: {regossip_all_holders}; relay re-sends suppressed by the forward-once key within rollback re-gossip propagations: {fwd_once_suppressed}"
        );
    }
    if invalid > 0 {
        println!("blocks forged on a branch missing one of the pool's registrations (invalid, never published): {invalid}");
    }
    println!(
        "honest chain length: {} blocks ({:.3} per slot)",
        final_chain.len(),
        final_chain.len() as f64 / slots as f64
    );
    println!(
        "honest rollbacks: {} total, deepest {deepest} blocks (during the run)",
        honest.iter().map(|&i| nodes[i].rollbacks).sum::<u64>(),
    );
    println!(
        "common prefix at depth {settle}: {} (slots with honest chains disagreeing: {prefix_broken_slots})",
        if prefix_held { "held" } else { "VIOLATED" }
    );
    if fin {
        let fh: Vec<u64> = honest
            .iter()
            .map(|&i| nodes[i].finalized_height())
            .collect();
        let tip = honest.iter().map(|&i| nodes[i].height()).max().unwrap();
        println!(
            "finality: round {round_len} slots, vote depth {vdepth}, committee seats {n_seats}; votes cast {votes_cast}, invalid votes rejected {bad_votes}, equivocating votes seen {vote_equivocations}"
        );
        println!(
            "finality safety: {} (slots with conflicting finalized blocks across honest nodes: {fin_conflict_slots}; finalizations refused as conflicting: {fin_refused})",
            if fin_conflict_slots == 0 { "held" } else { "VIOLATED" }
        );
        println!(
            "finalized height over honest nodes: min {} max {} (longest honest chain {tip}); finalizations {fin_events}, of which forced a rollback {fin_rollbacks}",
            fh.iter().min().unwrap(),
            fh.iter().max().unwrap()
        );
        let mean_evidence = if fin_events > 0 {
            fin_evidence_bytes as f64 / fin_events as f64
        } else {
            0.0
        };
        if fincert_any {
            let p = tele_params.unwrap();
            println!(
                "finality evidence: telescope certificate{}{} (n_p {}, n_f {}, chain length {}, starts {}, model soundness {:.1} bits, model failure {:.1} bits); proof attempts {cert_attempts}, failed {cert_failed}; mean evidence per finalization {mean_evidence:.0} bytes",
                if finsv { " (short votes)" } else { "" },
                if findesc { " (descendant support)" } else { "" },
                p.n_p,
                p.n_f,
                p.u,
                p.starts,
                p.soundness_bits(),
                p.failure_bits()
            );
            if findesc {
                let per = |x: u64| x as f64 / fin_events.max(1) as f64;
                println!(
                    "justification (headers shipped with each descendant certificate, verified without the local store): mean {:.2} headers per finalization (max {just_headers_max}), mean {:.0} bytes; certificate + justification mean {:.0} bytes; all supporting votes + their justification mean {:.0} bytes",
                    per(just_headers),
                    per(just_bytes),
                    per(fin_evidence_bytes + just_bytes),
                    per(full_support_bytes)
                );
            }
        } else {
            println!(
                "finality evidence: full vote collection; mean evidence per finalization {mean_evidence:.0} bytes"
            );
        }
    }
    if peras {
        let tip0 = nodes[honest[0]].tip_hash();
        println!(
            "peras: boost {boost} per certificate, quorum 3/4 of stake, cooldown {cooldown_rounds} rounds; certificates recorded by honest nodes: {certs_formed}; cooldowns entered by honest nodes: {cooldowns}; tip switches by weight at certification: {weight_switches}"
        );
        println!(
            "peras: first honest node's tip chain weight {} vs length {}",
            nodes[honest[0]].chain_weight(&tip0).unwrap_or(0),
            nodes[honest[0]].height()
        );
    }
    // Settlement latency over the final honest chain's blocks (genesis
    // has no header and is skipped). A block still in the last `settle`
    // blocks at run end is expectedly unsettled; the count is reported
    // either way so a short run cannot hide behind its averages.
    let latency = |map: &HashMap<Hash, u64>| -> (usize, f64, u64, u64) {
        let mut ls: Vec<u64> = final_chain
            .iter()
            .filter_map(|h| {
                let s = map.get(h)?;
                let slot = nodes[honest[0]].header(h)?.body.slot;
                Some(s.saturating_sub(slot))
            })
            .collect();
        ls.sort_unstable();
        let mean = if ls.is_empty() {
            0.0
        } else {
            ls.iter().sum::<u64>() as f64 / ls.len() as f64
        };
        let median = ls.get(ls.len() / 2).copied().unwrap_or(0);
        let max = ls.last().copied().unwrap_or(0);
        (ls.len(), mean, median, max)
    };
    let chain_blocks = final_chain
        .iter()
        .filter(|h| nodes[honest[0]].header(h).is_some())
        .count();
    let (sn, smean, smedian, smax) = latency(&settled_at);
    println!(
        "settlement latency at depth {settle}: {sn} of {chain_blocks} final-chain blocks settled for every honest node; mean {smean:.1} slots, median {smedian}, max {smax}; {} not settled by run end",
        chain_blocks - sn
    );
    if peras {
        let (cn, cmean, cmedian, cmax) = latency(&cert_settled_at);
        let by_cert = cert_settled_at
            .iter()
            .filter(|(&h, &cs)| {
                final_chain.contains(&h) && settled_at.get(&h).is_none_or(|&ds| cs < ds)
            })
            .count();
        println!(
            "peras settlement latency (depth {settle} or certificate): {cn} of {chain_blocks} final-chain blocks settled for every honest node; mean {cmean:.1} slots, median {cmedian}, max {cmax}; settled by certificate before depth: {by_cert}"
        );
    }
    if fin {
        let (fn_, fmean, fmedian, fmax) = latency(&fin_settled_at);
        let by_fin = fin_settled_at
            .iter()
            .filter(|(&h, &fs)| {
                final_chain.contains(&h) && settled_at.get(&h).is_none_or(|&ds| fs < ds)
            })
            .count();
        println!(
            "finality latency (finalized for every honest node): {fn_} of {chain_blocks} final-chain blocks; mean {fmean:.1} slots, median {fmedian}, max {fmax}; finalized before depth-{settle} settlement: {by_fin}"
        );
    }
    if adv.is_some() {
        match mode {
            Mode::Withhold => println!(
                "adversary releases: {releases} (target reorg {target} blocks), abandoned: {abandoned}; adversary blocks in the honest chain: {adv_blocks} of {} ({:.1}%, stake {:.0}%)",
                final_chain.len(),
                100.0 * adv_blocks as f64 / final_chain.len().max(1) as f64,
                alpha * 100.0
            ),
            Mode::Equivocate | Mode::Coordinate => println!(
                "equivocations: {equivocations}; adversary blocks in the honest chain: {adv_blocks} of {} ({:.1}%, stake {:.0}%)",
                final_chain.len(),
                100.0 * adv_blocks as f64 / final_chain.len().max(1) as f64,
                alpha * 100.0
            ),
            Mode::Grind => println!(
                "blocks dropped to grind the nonce: {ground}; adversary blocks in the honest chain: {adv_blocks} of {} ({:.1}%, stake {:.0}%)",
                final_chain.len(),
                100.0 * adv_blocks as f64 / final_chain.len().max(1) as f64,
                alpha * 100.0
            ),
            Mode::Lam => println!(
                "adversary plan: {lam_started} withholding segments executed, {lam_releases} released on plan, {lam_abandoned} abandoned early; adversary blocks in the honest chain: {adv_blocks} of {} ({:.1}%, stake {:.0}%)",
                final_chain.len(),
                100.0 * adv_blocks as f64 / final_chain.len().max(1) as f64,
                alpha * 100.0
            ),
        }
    }
    if prune_period > 0 {
        // Issue #200: settled-state pruning observations. Every node
        // ran `prune_settled()` at the end of each slot that is a
        // positive multiple of `prune`; the control run (no flag)
        // never calls it. Retained = stored blocks still carrying a
        // ledger state (tip and side-branch states, ancestors within
        // k at the last call, and everything stored since that call,
        // yet eligible or not); genesis is kept separately and not
        // counted in either figure. All three figures aggregate the
        // per-node stores, so a block held by every node counts once
        // per node.
        let dropped: u64 = nodes.iter().map(|s| s.pruned_states).sum();
        let retained: usize = nodes.iter().map(|s| s.stored_states()).sum();
        let blocks: usize = nodes.iter().map(|s| s.block_count()).sum();
        let tip_intact = nodes.iter().all(|s| s.state_at(&s.tip_hash()).is_some());
        println!(
            "settled-state pruning (issue #200): prune={prune_period} slots; {dropped} states dropped; {retained} of {blocks} stored blocks retain state across {n} nodes; tip states intact: {tip_intact}"
        );
        println!(
            "pruning refusals: {prune_parent_refused} blocks rejected on a pruned parent; {prune_target_refused} finality refusals on a pruned target"
        );
    }
}

fn block_pool(store: &ChainStore, h: &Hash) -> Option<Hash> {
    store.header(h).map(|hd| hd.body.pool_id)
}
