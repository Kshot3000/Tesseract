//! Network simulator: every pool runs its own node and chain selection,
//! blocks arrive after a network delay, and one pool may be an adversary.
//!
//!     cargo run --release --bin netsim -- pools=10 epochs=6 delay=2 adv=0.3 k=20 mode=withhold
//!
//! `adv` is the adversary's stake fraction (0 disables it). `mode` picks its
//! strategy:
//!
//! * `withhold` (default): keep blocks private and release them only when
//!   the private chain is longer than every honest node's, to force a reorg.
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
//! boundary every pool's iVRF commitment for two epochs ahead becomes a
//! pending registration, and every block forged while it can still settle
//! (rule 7.1: a stability window before the next epoch starts) carries the
//! whole pending set. A registration therefore lands only on branches that
//! include a carrying block, and a pool whose commitment never lands in
//! time does not lead in that epoch. Re-carrying is safe: the first
//! commitment on a branch wins and later copies are no-ops. The
//! equivocating adversary's rival block carries the same registrations in
//! reverse order — a different body, the same registrations; in slots
//! where no registration is in flight there is no body traffic to vary,
//! so it publishes a single block like everyone else.

use std::collections::HashMap;

use tesseract::block::{Block, Registration};
use tesseract::chain::ChainStore;
use tesseract::forge::Forger;
use tesseract::hash::Hash;
use tesseract::ledger::Ledger;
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
    let n = arg(&args, "pools", 10.0) as usize;
    let epochs = arg(&args, "epochs", 6.0) as u64;
    let delay = arg(&args, "delay", 2.0) as u64;
    let alpha = arg(&args, "adv", 0.0);
    let k = arg(&args, "k", 20.0) as u64;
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

    let params = Params::small();
    let mut genesis = Ledger::new(params.clone(), [9; 32]);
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
    let mut private: Vec<Block> = Vec::new(); // withholder's unreleased blocks
    let (mut produced, mut battles, mut releases) = (0u64, 0u64, 0u64);
    let (mut equivocations, mut ground) = (0u64, 0u64);
    // Registrations waiting to land in a block, all for one target epoch.
    let mut pending: Vec<Registration> = Vec::new();
    let mut pending_target = 0u64;

    for slot in 0..epochs * params.slots_per_epoch {
        // Commitments for two epochs ahead become pending registrations.
        if params.slot_in_epoch(slot) == 0 {
            let e = params.epoch_of(slot) + 2;
            pending.clear();
            pending_target = e;
            for p in pools.iter_mut() {
                let c = p.prepare_commitment(e, params.slots_per_epoch);
                pending.push(Registration::Commitment {
                    pool: p.pool_id(),
                    epoch: e,
                    commitment: c,
                });
            }
            if let Some(t) = twin.as_mut() {
                t.prepare_commitment(e, params.slots_per_epoch);
            }
        }
        // The pending set rides in a block only while it can still settle:
        // rule 7.1 needs the landing slot a stability window before the
        // target's previous epoch starts. After that the pools have missed
        // this epoch's registration window; carrying it would invalidate
        // the block.
        let carrying: Vec<Registration> = if !pending.is_empty()
            && slot + params.stability_window
                <= pending_target.saturating_sub(1) * params.slots_per_epoch
        {
            pending.clone()
        } else {
            Vec::new()
        };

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

        // Leaders forge on their own view of the best chain.
        let mut leaders = 0;
        for i in 0..n {
            let mut view = nodes[i].tip_state().clone();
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
            produced += 1;
            nodes[i].add_block(&block).unwrap();
            if Some(i) != adv {
                for to in (0..n).filter(|&t| t != i) {
                    deliver(&mut inbox, slot + 1 + delay, to, &block);
                }
                continue;
            }
            match mode {
                Mode::Withhold => private.push(block),
                Mode::Grind => {
                    for to in (0..n).filter(|&t| t != i) {
                        deliver(&mut inbox, slot + 1 + delay, to, &block);
                    }
                }
                Mode::Equivocate => {
                    // Forge the twin's rival block for the same slot on the
                    // same parent: `forge_block` reads the tip from `view`
                    // without applying `block` to it, so the twin sees the
                    // same parent. The rival carries the same registrations
                    // in reverse order: a different body, the same
                    // registrations. With no registration in flight there
                    // is no body to vary (and the hash KES is deterministic,
                    // so a byte-identical rival would not even be a second
                    // block), and if the twin cannot sign, fall back to
                    // publishing the one block to everyone.
                    let rival = if carrying.is_empty() {
                        None
                    } else {
                        let mut reversed = carrying.clone();
                        reversed.reverse();
                        twin.as_mut()
                            .and_then(|t| t.forge_block(&mut view, slot, reversed))
                    };
                    match rival {
                        Some(rival) => {
                            produced += 1;
                            equivocations += 1;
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

        // Withholding adversary: release the private chain once it is longer
        // than every honest node's chain (the best moment to try a reorg).
        if let (Some(a), Mode::Withhold) = (adv, mode) {
            let honest_best = (0..n)
                .filter(|&i| i != a)
                .map(|i| nodes[i].height())
                .max()
                .unwrap();
            if !private.is_empty() && nodes[a].height() > honest_best {
                releases += 1;
                for b in private.drain(..) {
                    for to in (0..n).filter(|&t| t != a) {
                        deliver(&mut inbox, slot + 1, to, &b);
                    }
                }
            }
            // Blocks no longer on the adversary's best chain are worthless.
            let chain = nodes[a].chain();
            private.retain(|b| chain.contains(&b.header.hash()));
        }
    }

    // Report from honest nodes' point of view.
    let honest: Vec<usize> = (0..n).filter(|&i| Some(i) != adv).collect();
    let chains: Vec<Vec<Hash>> = honest.iter().map(|&i| nodes[i].chain()).collect();
    let shortest = chains.iter().map(|c| c.len()).min().unwrap();
    let settled = shortest.saturating_sub(k as usize);
    let agree = chains.iter().all(|c| c[..settled] == chains[0][..settled]);
    let final_chain = &chains[0];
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
        "  {n} pools, {epochs} epochs ({slots} slots), f = {}/{}, delay = {delay} slots, k = {k}",
        f.0, f.1
    );
    match adv {
        Some(_) => {
            let strategy = match mode {
                Mode::Withhold => "withholding blocks",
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
    println!(
        "honest chain length: {} blocks ({:.3} per slot)",
        final_chain.len(),
        final_chain.len() as f64 / slots as f64
    );
    println!(
        "honest rollbacks: {} total, deepest {} blocks",
        honest.iter().map(|&i| nodes[i].rollbacks).sum::<u64>(),
        honest.iter().map(|&i| nodes[i].max_rollback).max().unwrap()
    );
    println!(
        "common prefix: all honest nodes agree on the first {settled} blocks: {}",
        if agree { "yes" } else { "NO" }
    );
    if adv.is_some() {
        match mode {
            Mode::Withhold => println!(
                "adversary releases: {releases}; adversary blocks in the honest chain: {adv_blocks} of {} ({:.1}%, stake {:.0}%)",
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
