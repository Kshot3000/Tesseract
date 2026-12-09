//! Network simulator: every pool runs its own node and chain selection,
//! blocks arrive after a network delay, and one pool may be an adversary.
//!
//!     cargo run --release --bin netsim -- pools=10 epochs=3 delay=2 adv=0.3 mode=withhold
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
//!
//! A block reaches other nodes at the start of slot `s + 1 + delay`, so
//! `delay=0` means the next slot.
//!
//! Registrations travel in block bodies, not out of band: at each epoch
//! boundary every pool's iVRF commitment for two epochs ahead is submitted
//! to a shared mempool, and a block forged while a pending registration can
//! still settle (rule 7.1: a stability window before the target's previous
//! epoch starts) carries the whole pending set. Inclusion drains the
//! mempool: a registration therefore lands only on branches that include a
//! carrying block, and if that block is rolled back the mempool
//! re-broadcasts the registration (see `tesseract::mempool`) — unless it
//! also landed on the chain that replaced the block. A registration
//! re-submitted after its settlement window has closed is lost, and the
//! pool does not lead in that epoch. The mempool is one shared gossip
//! layer for all nodes — any node's rollback re-broadcasts for everyone —
//! which idealises each pool re-submitting its own registrations. The
//! equivocating adversary's rival block carries the same registrations in
//! reverse order plus a payload the original does not have, so the two
//! bodies differ in every slot it leads — with no registration in flight
//! the payload alone makes the rival a second, different block.

use std::collections::HashMap;

use tesseract::block::{Block, Registration};
use tesseract::chain::ChainStore;
use tesseract::forge::Forger;
use tesseract::hash::{h, Hash};
use tesseract::ledger::Ledger;
use tesseract::mempool::Mempool;
use tesseract::params::Params;

struct Msg {
    at: u64,
    to: usize,
    block: Block,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Withhold,
    Equivocate,
    Grind,
    Coordinate,
}

fn arg(args: &HashMap<String, String>, key: &str, default: f64) -> f64 {
    args.get(key)
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn deliver(inbox: &mut Vec<Msg>, at: u64, to: usize, block: &Block) {
    inbox.push(Msg {
        at,
        to,
        block: block.clone(),
    });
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
    let args: HashMap<String, String> = std::env::args()
        .skip(1)
        .filter_map(|a| {
            a.split_once('=')
                .map(|(k, v)| (k.to_string(), v.to_string()))
        })
        .collect();
    let params = Params::small();
    let n = arg(&args, "pools", 10.0) as usize;
    let epochs = arg(&args, "epochs", 3.0) as u64;
    let delay = arg(&args, "delay", 2.0) as u64;
    let alpha = arg(&args, "adv", 0.0);
    let k = arg(&args, "k", params.security_param as f64) as u64;
    let settle = arg(&args, "settle", k as f64) as u64;
    let target = arg(&args, "target", (settle + 1).min(k) as f64) as u64;
    let give_up = arg(&args, "give_up", 3.0) as u64;
    let cross = arg(&args, "cross", 200.0) as u64;
    let seed = arg(&args, "seed", 0.0) as u64;
    let adv = (alpha > 0.0).then_some(0usize);
    let mode = match args.get("mode").map(String::as_str) {
        None | Some("withhold") => Mode::Withhold,
        Some("equivocate") => Mode::Equivocate,
        Some("grind") => Mode::Grind,
        Some("coordinate") => Mode::Coordinate,
        Some(other) => {
            eprintln!("unknown mode={other} (withhold, equivocate, grind, coordinate)");
            std::process::exit(2);
        }
    };

    let nonce = if seed == 0 {
        [9; 32]
    } else {
        h("netsim/seed", &[&seed.to_le_bytes()])
    };
    let mut genesis = Ledger::new(params.clone(), nonce);
    let mut pools: Vec<Forger> = (0..n)
        .map(|i| Forger::new(&[(i + 101) as u8; 32], &params))
        .collect();
    // The equivocating adversary's second copy of pool 0's keys: same seed
    // as pool 0 (101), so the same pool id, certificates and iVRF keys, but
    // an independent KES key state that has not signed the slots copy one
    // signs. It never registers; pool 0's registration covers both.
    let mut twin = adv.map(|_| Forger::new(&[101u8; 32], &params));
    let total = 1_000_000u64;
    for (i, p) in pools.iter_mut().enumerate() {
        let stake = match adv {
            Some(a) if i == a => (alpha * total as f64) as u64,
            Some(_) => ((1.0 - alpha) * total as f64) as u64 / (n as u64 - 1),
            None => total / n as u64,
        };
        p.register(&mut genesis, stake).unwrap();
        p.commit(&mut genesis, 0, None).unwrap();
        p.commit(&mut genesis, 1, None).unwrap();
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
    let (mut abandoned, mut prefix_broken_slots) = (0u64, 0u64);
    let (mut produced, mut battles, mut releases) = (0u64, 0u64, 0u64);
    let mut invalid = 0u64;
    let (mut equivocations, mut ground) = (0u64, 0u64);
    // Registrations waiting to land in a block, and the bookkeeping the
    // mempool's re-submission path needs: every forged block by hash, and
    // each node's chain as of the last rollback scan.
    let mut mempool = Mempool::new();
    let mut all_blocks: HashMap<Hash, Block> = HashMap::new();
    let mut prev_chains: Vec<Vec<Hash>> = nodes.iter().map(|nd| nd.chain()).collect();
    let mut resubmitted = 0u64;

    for slot in 0..epochs * params.slots_per_epoch {
        // Commitments for two epochs ahead enter the mempool.
        if params.slot_in_epoch(slot) == 0 {
            let e = params.epoch_of(slot) + 2;
            for p in pools.iter_mut() {
                let c = p.prepare_commitment(e, params.slots_per_epoch);
                mempool.submit(Registration::Commitment {
                    pool: p.pool_id(),
                    epoch: e,
                    commitment: c,
                });
            }
            if let Some(t) = twin.as_mut() {
                t.prepare_commitment(e, params.slots_per_epoch);
            }
        }

        // Deliver due blocks. A block whose parent hasn't arrived waits.
        loop {
            let mut progressed = false;
            let mut keep = Vec::new();
            for m in inbox.drain(..) {
                if m.at <= slot && nodes[m.to].contains(&m.block.header.body.prev) {
                    nodes[m.to]
                        .add_block(&m.block)
                        .expect("valid block rejected");
                    progressed = true;
                } else {
                    keep.push(m);
                }
            }
            inbox = keep;
            if !progressed {
                break;
            }
        }

        // Rollback scan: a registration whose carrying block just left a
        // node's chain returns to the mempool, unless it also landed on
        // the chain that replaced the block. The first node to report a
        // block's rollback consumes its record; other nodes reporting the
        // same block find the registration already re-queued.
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
            for h in &prev_chains[i][common..] {
                resubmitted += mempool.rolled_back(h, &surviving) as u64;
            }
            prev_chains[i] = now;
        }

        // The pending set rides in a block only while it can still settle:
        // rule 7.1 needs the landing slot a stability window before the
        // target's previous epoch starts. After that the pool has missed
        // this epoch's registration window; carrying it would invalidate
        // the block.
        let carrying: Vec<Registration> = mempool
            .pending()
            .iter()
            .filter(|r| match r {
                Registration::Commitment { epoch, .. } => {
                    slot + params.stability_window
                        <= epoch.saturating_sub(1) * params.slots_per_epoch
                }
                Registration::OpCert { .. } => true,
            })
            .cloned()
            .collect();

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
                    let forged = if half == 0 {
                        if pools[i].check_leader(&mut view, slot).is_none() {
                            None
                        } else {
                            pools[i].forge_block(&mut view, slot, carrying.clone())
                        }
                    } else if let Some(t) = twin.as_mut() {
                        if t.check_leader(&mut view, slot).is_none() {
                            None
                        } else {
                            let mut reversed = carrying.clone();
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
                        let _ = nodes[i].add_block(&block);
                    }
                    mempool.include_block(&block);
                    all_blocks.insert(block.header.hash(), block.clone());
                    for to in (0..n).filter(|&t| t != i) {
                        let at = if to % 2 == half {
                            slot + 1 + delay
                        } else {
                            slot + 1 + delay + cross
                        };
                        deliver(&mut inbox, at, to, &block);
                    }
                }
                if led {
                    leaders += 1;
                }
                continue;
            }
            let base = if Some(i) == adv && mode == Mode::Withhold {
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
            let Some(block) = pools[i].forge_block(&mut view, slot, carrying.clone()) else {
                continue;
            };
            // A pool leads with its local iVRF key whether or not its
            // commitment for the epoch landed on this branch; if it did
            // not, the block is invalid against its parent's state, every
            // node would reject it, and it is never published. Its
            // registrations stay in the mempool — no block carries them.
            if nodes[i].add_block(&block).is_err() {
                invalid += 1;
                continue;
            }
            produced += 1;
            mempool.include_block(&block);
            all_blocks.insert(block.header.hash(), block.clone());
            if Some(i) != adv {
                for to in (0..n).filter(|&t| t != i) {
                    deliver(&mut inbox, slot + 1 + delay, to, &block);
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
                Mode::Grind => {
                    for to in (0..n).filter(|&t| t != i) {
                        deliver(&mut inbox, slot + 1 + delay, to, &block);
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
                    let mut reversed = carrying.clone();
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
                            mempool.include_block(&rival);
                            all_blocks.insert(rival.header.hash(), rival.clone());
                            // Each half sees one version first; gossip shows
                            // it the other a few slots later.
                            for to in (0..n).filter(|&t| t != i) {
                                let (first, second) = if to % 2 == 0 {
                                    (&block, &rival)
                                } else {
                                    (&rival, &block)
                                };
                                deliver(&mut inbox, slot + 1 + delay, to, first);
                                deliver(&mut inbox, slot + 1 + 2 * delay + 2, to, second);
                            }
                        }
                        None => {
                            for to in (0..n).filter(|&t| t != i) {
                                deliver(&mut inbox, slot + 1 + delay, to, &block);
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
                    for to in (0..n).filter(|&t| t != a) {
                        deliver(&mut inbox, slot + 1, to, &b);
                    }
                }
                fork = priv_tip;
            } else if private.is_empty() || honest_best >= priv_h + give_up || past_fork > k {
                if !private.is_empty() {
                    abandoned += 1;
                    private.clear();
                }
                fork = nodes[a].tip_hash();
                priv_tip = fork;
            }
        }

        // Common prefix at depth `settle`, checked every slot.
        let chains: Vec<Vec<Hash>> = honest.iter().map(|&i| nodes[i].chain()).collect();
        let pruned = |c: &[Hash]| c.len().saturating_sub(settle as usize);
        if chains
            .iter()
            .any(|x| chains.iter().any(|y| !y.starts_with(&x[..pruned(x)])))
        {
            prefix_broken_slots += 1;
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
    let slots = epochs * params.slots_per_epoch;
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
            };
            println!(
                "  adversary: pool 0 with {:.0}% of stake, {strategy}",
                alpha * 100.0
            );
        }
        None => println!("  no adversary"),
    }
    println!("blocks forged: {produced}; slots with more than one leader: {battles}");
    println!("registrations re-submitted after rollbacks: {resubmitted}");
    if invalid > 0 {
        println!("blocks forged on a branch missing the pool's epoch commitment (invalid, never published): {invalid}");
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
        }
    }
}

fn block_pool(store: &ChainStore, h: &Hash) -> Option<Hash> {
    store.header(h).map(|hd| hd.body.pool_id)
}
