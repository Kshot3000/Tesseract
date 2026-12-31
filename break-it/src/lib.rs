//! Forging blocks with stolen keys, for the page at `site/break`.
//!
//! The page has a chain that moved from Ed25519 signatures to hybrid ones and
//! then to hash-based ones. A visitor changes a block and picks what an
//! attacker can do: find every pool's Ed25519 key, as a large quantum computer
//! could from the public keys, or sign for every hash-based key, as if that
//! construction had a flaw. This signs the changed block and all blocks after
//! it with whatever the attacker has, and gives them to the ledger that every
//! Tesseract node runs.
//!
//! The keys are made from fixed, public test seeds (`pool_seed`). Nothing here
//! breaks Ed25519: the attacker is handed the key.

use std::cell::RefCell;
use std::fmt::Write;

use ed25519_dalek::{Signer, SigningKey};
use tesseract::block::{encode_body, Block};
use tesseract::genesis::{pool_seed, Genesis};
use tesseract::hash::{h, Hash};
use tesseract::kes::{KesKey, KesScheme};
use tesseract::ledger::{Error, Ledger};
use tesseract::params::{Era, EraSchedule, Params};
use tesseract::{block, scheme, wire};

pub const POOLS: usize = 4;
pub const SEED_BASE: u8 = 40;
/// Slots in each era. Also one KES period.
pub const ERA_SLOTS: u64 = 300;

/// The attacker finds every pool's Ed25519 key.
pub const QUANTUM: u32 = 1;
/// The attacker can sign as every pool's hash KES.
pub const HASH_FLAW: u32 = 2;

/// The test network's small parameters, with a third of the page's slots in
/// each era.
pub fn params() -> Params {
    let ids = [Era::Classical, Era::Hybrid, Era::PqOnly]
        .into_iter()
        .enumerate()
        .map(|(n, era)| {
            (
                n as u64 * ERA_SLOTS,
                scheme::id_for(era, KesScheme::HashWots),
            )
        });
    Params::small().with_eras(EraSchedule::new(ids.collect()).expect("the eras are in order"))
}

pub struct Chain {
    genesis: Genesis,
    pub blocks: Vec<Block>,
}

/// What became of the changed block and each one after it.
#[derive(Debug, PartialEq, Eq)]
pub struct Outcome {
    pub from: usize,
    /// Forged blocks that the ledger took, starting with block `from`.
    pub accepted: usize,
    /// Why it refused the next one, if it did.
    pub refused: Option<Error>,
}

impl Chain {
    /// The chain in `chain.bin`, which `src/bin/chain.rs` writes: the genesis'
    /// length, the genesis, then each block after its own length.
    pub fn of_the_page() -> Chain {
        Chain::decode(include_bytes!("../chain.bin")).expect("chain.bin is up to date")
    }

    fn decode(file: &[u8]) -> Option<Chain> {
        let mut parts = Vec::new();
        let mut left = file;
        while let Some((len, rest)) = left.split_first_chunk::<4>() {
            let (part, rest) = rest.split_at_checked(u32::from_le_bytes(*len) as usize)?;
            parts.push(part);
            left = rest;
        }
        let (genesis, blocks) = parts.split_first()?;
        let genesis = wire::decode_genesis(genesis).ok()?;
        let blocks = blocks
            .iter()
            .map(|b| wire::decode_block(b, &genesis.params).ok())
            .collect::<Option<_>>()?;
        left.is_empty().then_some(Chain { genesis, blocks })
    }

    fn pool(&self, id: &Hash) -> usize {
        let is = |p: &tesseract::genesis::GenesisPool| p.pool_id() == *id;
        self.genesis
            .pools
            .iter()
            .position(is)
            .expect("the block's pool is in the genesis")
    }

    /// Puts `payload` in block `from` and signs it and all later blocks again
    /// as well as `power` allows. A signature the attacker cannot make stays
    /// as it was. Leader proofs stay too: they are public once a block is out,
    /// and they do not depend on what the block says.
    pub fn forge(&self, from: usize, payload: &[u8], power: u32) -> Outcome {
        let mut ledger = self.genesis.ledger().expect("the genesis is valid");
        for b in &self.blocks[..from] {
            ledger.apply_block(b).expect("the chain is valid");
        }
        let mut accepted = 0;
        let mut refused = None;
        for b in &self.blocks[from..] {
            let payload = if accepted == 0 { payload } else { &b.payload };
            let forged = self.sign(&ledger, b, payload, power);
            if let Err(e) = ledger.apply_block(&forged) {
                refused = Some(e);
                break;
            }
            accepted += 1;
        }
        Outcome {
            from,
            accepted,
            refused,
        }
    }

    fn sign(&self, ledger: &Ledger, old: &Block, payload: &[u8], power: u32) -> Block {
        let mut b = old.clone();
        b.payload = payload.to_vec();
        b.header.body.prev = ledger.tip().map_or([0; 32], |(hash, ..)| hash);
        b.header.body.body_hash = block::body_hash(&encode_body(&b.registrations, payload));
        let signed = b.header.body.signed_bytes();
        let seed = pool_seed(SEED_BASE, self.pool(&b.header.body.pool_id));
        if power & QUANTUM != 0 && b.header.classical_sig.is_some() {
            let key = SigningKey::from_bytes(&h("tesseract/forger/ed25519", &[&seed]));
            b.header.classical_sig = Some(key.sign(&signed).to_bytes());
        }
        if power & HASH_FLAW != 0 && b.header.kes_sig.is_some() {
            let p = &self.genesis.params;
            let slot = b.header.body.slot;
            let mut key = KesKey::generate(
                KesScheme::HashWots,
                &h("tesseract/forger/kes", &[&seed]),
                p.max_kes_periods,
                p.slots_per_kes_period,
            );
            let period = p.kes_period_of(slot).expect("the chain is short");
            assert!(key.evolve_to(period), "the chain fits one key");
            b.header.kes_sig = key.sign(KesScheme::HashWots, p.slot_in_kes_period(slot), &signed);
        }
        b
    }

    /// The chain for the page, as JSON.
    pub fn describe(&self) -> String {
        let blocks: Vec<String> = self
            .blocks
            .iter()
            .map(|b| {
                let body = &b.header.body;
                let era = scheme::lookup(body.scheme_id)
                    .expect("the chain is valid")
                    .era
                    .rank();
                format!(
                    r#"{{"slot":{},"era":{era},"pool":{},"says":{}}}"#,
                    body.slot,
                    self.pool(&body.pool_id) + 1,
                    quote(&String::from_utf8_lossy(&b.payload)),
                )
            })
            .collect();
        format!("[{}]", blocks.join(","))
    }
}

fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c < ' ' => write!(out, "\\u{:04x}", c as u32).expect("a string takes anything"),
            c => out.push(c),
        }
    }
    out + "\""
}

// ------------------------------------------------------- what the page calls

#[cfg(target_arch = "wasm32")]
mod no_rng {
    fn refuse(_: &mut [u8]) -> Result<(), getrandom::Error> {
        Err(getrandom::Error::UNSUPPORTED)
    }
    getrandom::register_custom_getrandom!(refuse);
}

thread_local! {
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static TEXT: RefCell<String> = const { RefCell::new(String::new()) };
    static CHAIN: RefCell<Option<Chain>> = const { RefCell::new(None) };
}

/// Room for `len` bytes that the page fills in before `forge`.
#[no_mangle]
pub extern "C" fn input(len: usize) -> *mut u8 {
    INPUT.with_borrow_mut(|i| {
        i.clear();
        i.resize(len, 0);
        i.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn text_at() -> *const u8 {
    TEXT.with_borrow(|t| t.as_ptr())
}

#[no_mangle]
pub extern "C" fn text_len() -> usize {
    TEXT.with_borrow(|t| t.len())
}

/// Opens the page's chain and describes it.
#[no_mangle]
pub extern "C" fn load_chain() {
    let chain = Chain::of_the_page();
    TEXT.set(chain.describe());
    CHAIN.set(Some(chain));
}

/// Forges block `from` with the input as its payload.
#[no_mangle]
pub extern "C" fn forge(from: usize, power: u32) {
    let outcome = CHAIN.with_borrow(|c| {
        let chain = c.as_ref().expect("load_chain comes first");
        INPUT.with_borrow(|payload| chain.forge(from, payload, power))
    });
    let refused = match outcome.refused {
        Some(e) => quote(&format!("{e:?}")),
        None => "null".into(),
    };
    TEXT.set(format!(
        r#"{{"from":{from},"accepted":{},"refused":{refused}}}"#,
        outcome.accepted
    ));
}
