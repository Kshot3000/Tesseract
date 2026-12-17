//! A chain's genesis as public data.
//!
//! A ledger at genesis holds the protocol parameters, the genesis nonce,
//! and each pool's cold key, stake and starting registrations:
//! operational certificates, the iVRF commitments for the first two
//! epochs, and, under anchored hash KES, the first period anchor. None of
//! that is secret. [`Genesis`] carries exactly that, with an encoding
//! (`Genesis::encode`, `wire::decode_genesis`), so that anyone can rebuild
//! the genesis ledger and validate a chain from block 1 without any
//! pool's keys. That includes a node in another process, or a light client
//! compiled to WASM (`wasm/`).
//!
//! `Forger::register` builds its pool's entry with
//! `Forger::genesis_pool` and applies it with [`GenesisPool::apply`], so a
//! ledger built through the simulator and one rebuilt from a decoded
//! genesis go through the same calls.

use crate::block::{pool_id, Registration, COLD_VK_LEN};
use crate::hash::Hash;
use crate::leader::valid_active_slot_coeff;
use crate::ledger::{commitment_on_time, Error, Ledger};
use crate::params::Params;

/// One pool at genesis.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenesisPool {
    /// SLH-DSA cold verification key (`block::COLD_VK_LEN` bytes).
    pub cold_vk: Vec<u8>,
    pub stake: u64,
    /// Applied in order, as genesis registrations: current at once, with no
    /// activation delay.
    pub registrations: Vec<Registration>,
}

impl GenesisPool {
    /// Register this pool and its registrations in `ledger`. Every
    /// registration must name this pool. On any error `ledger` is
    /// unchanged (issue #333): the pool lands before its registrations
    /// are validated, so applying in place left a refused entry's pool,
    /// stake and earlier registrations behind, and a corrected retry
    /// then met `DuplicatePool` — the same clone-swap the ledger's
    /// public apply paths use (issue #279).
    pub fn apply(&self, ledger: &mut Ledger) -> Result<Hash, Error> {
        ledger.atomically(|ledger| {
            let id = ledger.register_pool(self.cold_vk.clone(), self.stake, None)?;
            for r in &self.registrations {
                match r {
                    Registration::Commitment {
                        pool,
                        epoch,
                        commitment,
                    } if *pool == id => {
                        ledger.register_commitment(pool, *epoch, *commitment, None)?
                    }
                    Registration::OpCert { pool, opcert } if *pool == id => {
                        ledger.register_opcert(pool, opcert.clone(), None)?
                    }
                    Registration::Anchor { pool, anchor } if *pool == id => {
                        ledger.register_anchor(pool, anchor.clone())?
                    }
                    _ => return Err(Error::UnknownPool),
                }
            }
            Ok(id)
        })
    }

    pub fn pool_id(&self) -> Hash {
        pool_id(&self.cold_vk)
    }
}

/// Everything needed to rebuild a chain's genesis ledger.
#[derive(Clone, Debug)]
pub struct Genesis {
    pub params: Params,
    pub nonce: Hash,
    pub pools: Vec<GenesisPool>,
}

/// Leading bytes of an encoded genesis, and its format version.
pub const GENESIS_MAGIC: &[u8; 4] = b"TSRG";
pub const GENESIS_VERSION: u8 = 1;

impl Genesis {
    /// The genesis ledger.
    pub fn ledger(&self) -> Result<Ledger, Error> {
        let mut l = Ledger::new(self.params.clone(), self.nonce);
        for p in &self.pools {
            p.apply(&mut l)?;
        }
        Ok(l)
    }

    /// Encoding: magic, version, the parameters field by field, the nonce,
    /// then each pool (cold key, stake, a registration count and the
    /// registrations as `Registration::encode` writes them).
    /// `wire::decode_genesis` is the strict inverse. None when the layout
    /// cannot carry the value (issue #310): more eras than the 1-byte
    /// count (unreachable through `EraSchedule::new` since issue #386
    /// refused redundant entries; the check stays as defense), more
    /// pools or registrations than a 2-byte count, a cold
    /// key that is not `COLD_VK_LEN` bytes (it carries no length, so a
    /// wrong-length key would shift every following field), or a
    /// registration past its fixed widths (issue #447: an opcert
    /// cold signature at any length but `COLD_SIG_LEN`, or an anchor
    /// node count past one byte, both written unchecked through the
    /// total `Registration::encode`) — as the Peras and justification
    /// encoders refuse what they cannot write, rather than reporting
    /// success with truncated bytes that do not round-trip. Envelope
    /// only, as in issue #439: canonical depths, periods, scheme ids,
    /// signature validity and pool matching stay the decoder's and
    /// ledger's checks, so a representable registration the decoder
    /// would refuse can still encode here. `Registration::encode`
    /// itself stays total and byte-identical — its bytes are a
    /// body-hash input, and the body-hash, standalone-registration,
    /// header and block total paths stay open.
    pub fn encode(&self) -> Option<Vec<u8>> {
        let p = &self.params;
        let mut b = Vec::new();
        b.extend_from_slice(GENESIS_MAGIC);
        b.push(GENESIS_VERSION);
        for v in [
            p.slots_per_epoch,
            p.active_slot_coeff.0,
            p.active_slot_coeff.1,
            p.slots_per_kes_period,
        ] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(&p.max_kes_periods.to_le_bytes());
        for v in [
            p.nonce_cutoff,
            p.security_param,
            p.stability_window,
            p.opcert_activation_delay,
        ] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        let eras = p.era_schedule.entries();
        b.push(u8::try_from(eras.len()).ok()?);
        for (slot, id) in eras {
            b.extend_from_slice(&slot.to_le_bytes());
            b.push(*id);
        }
        match &p.checkpoint {
            None => b.push(0),
            Some((block_no, h)) => {
                b.push(1);
                b.extend_from_slice(&block_no.to_le_bytes());
                b.extend_from_slice(h);
            }
        }
        b.extend_from_slice(&self.nonce);
        b.extend_from_slice(&u16::try_from(self.pools.len()).ok()?.to_le_bytes());
        for pool in &self.pools {
            if pool.cold_vk.len() != COLD_VK_LEN {
                return None;
            }
            b.extend_from_slice(&pool.cold_vk);
            b.extend_from_slice(&pool.stake.to_le_bytes());
            b.extend_from_slice(&u16::try_from(pool.registrations.len()).ok()?.to_le_bytes());
            for r in &pool.registrations {
                if !r.fits_fixed_widths() {
                    return None;
                }
                r.encode(&mut b);
            }
        }
        Some(b)
    }
}

/// Bounds a decoded genesis's parameters must meet, so that no ledger
/// arithmetic divides by zero or indexes past a key, and every scheme
/// the era schedule names has even its largest header shape (an
/// anchored scheme's self-anchoring full form included) inside the
/// wire cap (issue #321: deep enough iVRF/KES trees put an ML-DSA header past
/// `wire::MAX_HEADER_BYTES`, so the genesis decoded but no header under
/// it ever could; hash, anchored and classical headers fit at every
/// bound here, so the check is per scheduled scheme, not a blanket
/// epoch bound). These are sanity bounds for decoding a configuration,
/// not a statement of which parameters are secure: that is SPEC §5
/// and §8.
pub fn params_sane(p: &Params) -> bool {
    let (num, den) = p.active_slot_coeff;
    p.slots_per_epoch > 0
        && valid_active_slot_coeff(num, den)
        && (1..=1 << 20).contains(&p.slots_per_kes_period)
        && (1..=1 << 16).contains(&p.max_kes_periods)
        && p.nonce_cutoff > 0
        && p.nonce_cutoff < p.slots_per_epoch
        && p.security_param > 0
        && p.stability_window < p.slots_per_epoch
        && p.era_schedule.ids().all(|id| {
            crate::wire::largest_header_len(p, id)
                .is_some_and(|len| len <= crate::wire::MAX_HEADER_BYTES)
        })
}

/// An honest chain simulated from a fresh genesis, by [`simulate`].
pub struct Simulation {
    /// The genesis, as public data.
    pub genesis: Genesis,
    pub blocks: Vec<crate::block::Block>,
    /// The pools' forgers, as they stand after the last block (test key
    /// material only).
    pub forgers: Vec<crate::forge::Forger>,
    /// The ledger after the last block.
    pub state: Ledger,
}

/// One distinct test seed per pool index (issue #261, the #257
/// recipe). The first 256 keep their historical uniform
/// `[seed_base + i; 32]` seeds, so existing simulated chains keep
/// their pool identities; the old expression repeated pool 0's seed
/// at i = 256. Later indices encode the index and the base, with two
/// differing marker bytes so the seed can never equal a uniform one.
pub fn pool_seed(seed_base: u8, i: usize) -> [u8; 32] {
    if i < 256 {
        return [seed_base.wrapping_add(i as u8); 32];
    }
    let mut seed = [0u8; 32];
    seed[..8].copy_from_slice(&(i as u64).to_le_bytes());
    seed[8] = seed_base;
    seed[9] = 1;
    seed[10] = 2;
    seed
}

/// Simulate an honest chain from a fresh genesis: `pools` forgers with
/// equal stake (seeds from `pool_seed`, test material only), every
/// slot of `epochs` epochs, iVRF commitments two epochs ahead and, under
/// anchored hash KES, each period's anchor one period ahead.
/// `genesis.ledger()` followed by `apply_block` on each block reproduces
/// the chain. Used by the tests and by the light-client vector generator
/// (`wasm/`).
///
/// A sparse chain can miss rule 7.1's window entirely (issue #361):
/// commitments whose deadline passed with no block to carry them are
/// dropped, not carried late, and a pool whose commitment for an
/// epoch never landed produces nothing that epoch — the epoch is
/// lost, as in netsim, not the run.
///
/// Precondition (issue #365, the #351 CLI bound on this path): the
/// run's slots fit `u64`, and a run that reaches KES-signing slots
/// stays inside one unrotated key's lifetime
/// ([`Params::kes_key_lifetime_slots`]) — the keys start at period 0
/// and nothing here rotates them, so past it no leader can forge.
/// A plain `Simulation` has no refusal to return, and truncating the
/// run would hand back a plausible shorter chain, so both panic up
/// front with the bound named, like `epoch_of`'s zero length. A run
/// that signs nothing with KES — classical-only, or ending before
/// the schedule's first KES era — is ungated (issue #323), and a
/// lifetime past `u64` bounds nothing representable.
pub fn simulate(params: &Params, pools: usize, epochs: u64, seed_base: u8) -> Simulation {
    use crate::forge::Forger;
    use crate::kes::KesScheme;
    // Issue #365: the unchecked product wrapped in release, turning
    // an unrepresentable epoch count into a short plausible chain,
    // and a representable run past the keys' lifetime panicked
    // mid-run at the first post-expiry leader. Eras only move
    // forward, so the schedule's first KES entry opens its KES
    // suffix; the run forges slots `1..slots`, so it signs with KES
    // past the key exactly when that suffix starts inside it and
    // its last slot is at or past the lifetime.
    let Some(slots) = epochs.checked_mul(params.slots_per_epoch) else {
        panic!(
            "simulate: epochs={epochs} — epochs * {} slots does not fit u64",
            params.slots_per_epoch
        );
    };
    let kes_from = params
        .era_schedule
        .entries()
        .iter()
        .find(|(_, id)| crate::scheme::lookup(*id).is_some_and(|d| d.kes.is_some()))
        .map(|(slot, _)| *slot);
    if let (Some(kes_from), Some(lifetime)) = (kes_from, params.kes_key_lifetime_slots()) {
        if slots > 1 && kes_from < slots && slots > lifetime {
            panic!(
                "simulate: epochs={epochs} ({slots} slots) — the simulator does not \
                 rotate block-KES keys, and one key covers {lifetime} slots \
                 ({} periods x {} slots); the schedule signs with KES from slot {kes_from}",
                params.max_kes_periods, params.slots_per_kes_period
            );
        }
    }
    let nonce = [42; 32];
    let mut forgers: Vec<Forger> = (0..pools)
        .map(|i| Forger::new(&pool_seed(seed_base, i), params))
        .collect();
    let mut genesis = Genesis {
        params: params.clone(),
        nonce,
        pools: Vec::new(),
    };
    for f in forgers.iter_mut() {
        let mut entry = f.genesis_pool(100);
        for epoch in [0, 1] {
            entry.registrations.push(Registration::Commitment {
                pool: f.pool_id(),
                epoch,
                commitment: f.prepare_commitment(epoch, params.slots_per_epoch),
            });
        }
        genesis.pools.push(entry);
    }
    let mut state = genesis.ledger().expect("simulated genesis applies");
    let anchored = params.kes_scheme() == KesScheme::HashAnchored;
    // Epoch 2's commitments ride in the first blocks (the loop below
    // starts at slot 1, so its epoch-start step never runs for epoch 0).
    let mut pending: Vec<Registration> = forgers
        .iter_mut()
        .map(|f| Registration::Commitment {
            pool: f.pool_id(),
            epoch: 2,
            commitment: f.prepare_commitment(2, params.slots_per_epoch),
        })
        .collect();
    let mut blocks = Vec::new();
    for slot in 1..slots {
        if params.slot_in_epoch(slot) == 0 {
            let e = params.epoch_of(slot) + 2;
            for f in forgers.iter_mut() {
                let commitment = f.prepare_commitment(e, params.slots_per_epoch);
                pending.push(Registration::Commitment {
                    pool: f.pool_id(),
                    epoch: e,
                    commitment,
                });
            }
        }
        if anchored && params.slot_in_kes_period(slot) == 0 {
            if let Some(next) = params.kes_period_of(slot).and_then(|p| p.checked_add(1)) {
                for f in forgers.iter_mut() {
                    pending.extend(f.anchor(next));
                }
            }
        }
        // Issue #361: `check_leader` reads the local iVRF key, so a
        // pool whose commitment for this epoch missed rule 7.1's
        // window still "leads" — but no header of its can apply.
        let epoch = params.epoch_of(slot);
        let Some(i) = (0..pools).find(|&i| {
            state.has_commitment(&forgers[i].pool_id(), epoch)
                && forgers[i].check_leader(&mut state, slot).is_some()
        }) else {
            continue;
        };
        // The carrying filter netsim already applied: a commitment
        // rides only while its settlement window is open. Anchors
        // and certificates have no timing rule and stay.
        pending.retain(|r| match r {
            Registration::Commitment { epoch, .. } => commitment_on_time(params, slot, *epoch),
            Registration::OpCert { .. } | Registration::Anchor { .. } => true,
        });
        let mut view = state.clone();
        let block = forgers[i]
            .forge_block(&mut view, slot, std::mem::take(&mut pending))
            .expect("leader forges");
        state.apply_block(&block).expect("honest block applies");
        blocks.push(block);
    }
    Simulation {
        genesis,
        blocks,
        forgers,
        state,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forge::Forger;
    use crate::kes::KesScheme;
    use crate::wire::{decode_genesis, WireError};

    #[test]
    fn decoded_genesis_rebuilds_the_chain() {
        for kes in [KesScheme::HashAnchored, KesScheme::HashWots] {
            let params = Params::small().with_kes(kes);
            let Simulation {
                genesis: g, blocks, ..
            } = simulate(&params, 3, 2, 90);
            assert!(blocks.len() > 100, "{kes:?}: {} blocks", blocks.len());
            let bytes = g.encode().unwrap();
            let d = decode_genesis(&bytes).unwrap();
            assert_eq!(d.encode().unwrap(), bytes);
            let mut l = d.ledger().unwrap();
            for b in &blocks {
                l.apply_block(b).unwrap();
            }
            assert_eq!(l.tip().unwrap().0, blocks.last().unwrap().header.hash());
        }
    }

    #[test]
    fn register_and_genesis_pool_build_the_same_ledger() {
        // A ledger set up the old way (Forger::register, Forger::commit)
        // accepts the simulated chain and ends in the same state.
        for kes in [KesScheme::HashAnchored, KesScheme::HashWots] {
            let params = Params::small().with_kes(kes);
            let Simulation {
                genesis: g, blocks, ..
            } = simulate(&params, 3, 1, 90);
            let mut direct = Ledger::new(params.clone(), g.nonce);
            for i in 0..3u8 {
                let mut f = Forger::new(&[90 + i; 32], &params);
                f.register(&mut direct, 100).unwrap();
                f.commit(&mut direct, 0, None).unwrap();
                f.commit(&mut direct, 1, None).unwrap();
            }
            let mut rebuilt = g.ledger().unwrap();
            for b in &blocks {
                direct.apply_block(b).unwrap();
                rebuilt.apply_block(b).unwrap();
            }
            assert_eq!(direct.tip(), rebuilt.tip());
            assert_eq!(direct.nonce_for(3), rebuilt.nonce_for(3));
        }
    }

    #[test]
    fn a_registration_for_another_pool_is_refused() {
        let params = Params::small();
        let mut a = Forger::new(&[7; 32], &params);
        let mut b = Forger::new(&[8; 32], &params);
        let mut entry = a.genesis_pool(1);
        entry.registrations = b.genesis_pool(1).registrations;
        let mut l = Ledger::new(params, [1; 32]);
        assert_eq!(entry.apply(&mut l), Err(Error::UnknownPool));
    }

    #[test]
    fn decoder_refuses_bad_genesis() {
        let params = Params::small();
        let g = simulate(&params, 2, 0, 1).genesis;
        let bytes = g.encode().unwrap();
        // Every strict prefix is truncated; one extra byte is trailing.
        for cut in [0, 4, 5, 40, bytes.len() - 1] {
            assert!(decode_genesis(&bytes[..cut]).is_err(), "cut {cut}");
        }
        let mut long = bytes.clone();
        long.push(0);
        assert_eq!(decode_genesis(&long).err(), Some(WireError::TrailingBytes));
        // Insane parameters.
        for bad in [
            Params {
                slots_per_epoch: 0,
                ..params.clone()
            },
            Params {
                active_slot_coeff: (3, 4),
                ..params.clone()
            },
            Params {
                nonce_cutoff: params.slots_per_epoch,
                ..params.clone()
            },
            Params {
                max_kes_periods: 0,
                ..params.clone()
            },
        ] {
            let g2 = Genesis {
                params: bad,
                ..g.clone()
            };
            assert_eq!(
                decode_genesis(&g2.encode().unwrap()).err(),
                Some(WireError::OutOfRange("genesis parameters"))
            );
        }
        // Duplicate pool.
        let mut g3 = g.clone();
        g3.pools.push(g3.pools[0].clone());
        assert_eq!(
            decode_genesis(&g3.encode().unwrap()).err(),
            Some(WireError::NotCanonical("genesis pools"))
        );
        // Wrong magic and version.
        let mut m = bytes.clone();
        m[0] ^= 1;
        assert!(decode_genesis(&m).is_err());
        let mut v = bytes;
        v[4] = 2;
        assert!(decode_genesis(&v).is_err());
    }
    #[test]
    fn pool_seeds_keep_history_and_never_alias() {
        // Issue #261: first 256 byte-identical to the historical
        // uniform seeds (sim base 1, netsim base 101); pool 256 no
        // longer repeats pool 0, and no two of 0..1024 collide.
        for base in [1u8, 42, 101] {
            for i in 0..256 {
                assert_eq!(pool_seed(base, i), [base.wrapping_add(i as u8); 32]);
            }
            let seeds: std::collections::HashSet<_> =
                (0..1024).map(|i| pool_seed(base, i)).collect();
            assert_eq!(seeds.len(), 1024);
        }
    }
}
