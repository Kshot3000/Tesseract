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
//! epoch starts) carries the whole pending set. The hash KES's top
//! material (SPEC §4b/§12) rides the same way: at the start of each KES
//! period every pool queues the *next* period's registration in the mempool
//! (built without evolving the key), so any block forged during this period
//! carries it and it lands a full period before it is needed — a pool that
//! enters a period whose material is still missing on its branch (e.g. after
//! a rollback) queues the registration and skips the slot it leads — the
//! material rides in the next block, whoever forges it. Inclusion drains the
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
use tesseract::kes::KesScheme;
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
    let seed = arg(&args, "seed", 0.0) as u64;
    let adv = (alpha > 0.0).then_some(0usize);
    let mode = match args.get("mode").map(String::as_str) {
        None | Some("withhold") => Mode::Withhold,
        Some("equivocate") => Mode::Equivocate,
        Some("grind") => Mode::Grind,
        Some(other) => {
            eprintln!("unknown mode={other} (withhold, equivocate, grind)");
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

        // Hash KES (SPEC §4b/§12): period P+1's top material reaches the
        // chain only inside a block, and a pool whose period has no
        // registered material skips the slots it leads — so if the material
        // were queued at the period boundary, no block could ever carry it
        // (every pool would skip, nothing would land). Instead, at the start
        // of each period every pool queues the *next* period's registration,
        // built without evolving the key (the key cannot go backwards, and
        // evolving to build it would leave the current period unsigned). It
        // rides in any block forged during this period and lands a full
        // period before it is needed.
        if params.kes_scheme() == KesScheme::HashWots {
            let spk = params.slots_per_kes_period;
            if params.slot_in_kes_period(slot) == 0 {
                let next = slot + spk;
                for p in pools.iter_mut() {
                    if let Some(reg) = p.top_material_registration_ahead(next) {
                        mempool.submit(reg);
                    }
                }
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
                // Top material has no settlement deadline, but it is only
                // useful for its own period and later ones: carrying an
                // already-passed period's material (which the sticky
                // pending set keeps around) would just bloat every block.
                // Re-landing it after a rollback is what lets a pool lead
                // again, and that still happens while the period is live.
                Registration::TopMaterial { material, .. } => {
                    material.period >= params.kes_period_of(slot)
                }
            })
            .cloned()
            .collect();

        // Leaders forge on their own view of the best chain; the withholder
        // on its private tip.
        let mut leaders = 0;
        for i in 0..n {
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
            // Hash KES (SPEC §4b/§12): the header is verifiable only if the
            // pool's top material for the slot's period is in the parent
            // state. If it is not, queue the registration — it rides in
            // the next block, whoever forges it — and skip this slot
            // rather than forge a block every node would reject.
            if params.kes_scheme() == KesScheme::HashWots {
                if let Some(period) = pools[i].period_at(slot) {
                    if !view.has_top_material(&pools[i].pool_id(), &pools[i].kes_pk(), period) {
                        if let Some(reg) = pools[i].top_material_registration(slot) {
                            mempool.submit(reg);
                        }
                        continue;
                    }
                }
            }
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
            // A withheld block is never gossiped, so it is not public
            // gossip and must not drain the shared mempool: the
            // registrations it carries stay pending for the honest
            // chain's blocks to carry and land. (The adversary's own
            // private chain still applies them, via add_block below.)
            // Draining here would let a private-chain adversary starve
            // the honest chain of the very top material it needs to
            // lead, stalling block production network-wide.
            let withheld = Some(i) == adv && mode == Mode::Withhold;
            if !withheld {
                mempool.include_block(&block);
            }
            all_blocks.insert(block.header.hash(), block.clone());
            if Some(i) != adv {
                for to in (0..n).filter(|&t| t != i) {
                    deliver(&mut inbox, slot + 1 + delay, to, &block);
                }
                continue;
            }
            match mode {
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
            Mode::Equivocate => println!(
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
