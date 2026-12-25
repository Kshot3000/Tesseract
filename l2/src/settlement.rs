//! A reference model of the Cardano settlement contract.
//!
//! One UTxO holds the rollup's funds and this record as its datum; every
//! action spends and recreates it. `cardano/lib/tesseract_l2/settlement.ak`
//! is the same function, and the generated vectors check that both produce
//! the same next record.

use std::collections::HashMap;

use crate::hash::{h, Hash};
use crate::key::verify_return;
use crate::mldsa;
use crate::plutus;
use crate::smt::{self, empty_leaf, node, Smt};
use crate::state::{
    self, deposit_msg, inbox_leaf, withdrawal_leaf, Context, Needs, Outcome, State, Witness,
    CHAIN_CARDANO, FORCED, GROUP, HALF_TREE, MAX_RECORD, MIN_AMOUNT, TREE_DEPTH,
};

/// Inbox messages a batch must consume when that many are waiting.
pub const INBOX_BATCH: u64 = 64;
/// Depth of the tree of batches, and so the most that can wait for finality
/// at once: 32,768, or a week's worth at one per 20-second block.
pub const BATCH_DEPTH: usize = 15;
pub const MAX_PENDING: u64 = 1 << BATCH_DEPTH;
/// Longest validity interval a time-dependent action may use (1 hour).
pub const MAX_VALIDITY_MS: u64 = 3_600_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Params {
    /// Payment key hash that may commit while the rollup makes progress.
    pub sequencer: [u8; 28],
    /// `AttestorKey` commitments of those whose word is taken for what happened on Midnight, and
    /// how many of them must agree.
    pub attestors: [Hash; 3],
    pub quorum: u64,
    /// How long a batch can have its signatures demanded, in ms.
    pub window: u64,
    /// How long the answer to a challenge may take, in ms.
    pub response: u64,
    /// Without a finalised batch for this long, anyone may commit, in ms.
    pub stale: u64,
    /// What a reverted batch costs its author, in lovelace.
    pub bond: u64,
    /// What a demand costs until it goes unanswered, in lovelace.
    pub demand: u64,
    /// How long before a proof its notice must have been given, in ms.
    pub notice: u64,
}

/// Depth of the tree of demands: `step * 8 + record` is an index in it.
pub const DEMAND_DEPTH: usize = 13;
/// Most steps in a batch, so that every record has a place there.
pub const MAX_STEPS: usize = 1 << (DEMAND_DEPTH - 3);
/// Longest entry a valid step can need.
pub const MAX_ENTRY: usize = 32 + GROUP * MAX_RECORD;

/// An unanswered demand for a signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    /// Until when it can be answered.
    pub deadline: u64,
    /// Who is paid if it is not: its price, and if they gave notice of the
    /// demand, the reward too.
    pub by: [u8; 28],
    pub noticed: bool,
}

/// The leaf of a demand, or of one that was answered.
pub fn demand_leaf(open: Option<&Asked>) -> Hash {
    let data = open.map_or(vec![], |a| plutus::asked(a).cbor());
    h("tesseract/l2/demand", &[&data])
}

/// Shows that `owner` said at time `at` that they had a proof, without saying
/// against what. Without one a proof works, but pays nothing: anyone can copy
/// it out of a waiting transaction, and a copier's notice comes too late.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub owner: [u8; 28],
    pub at: u64,
    pub salt: Hash,
}

/// Where a demand for this record sits among a batch's demands, and what a
/// notice of it names.
pub fn demand_place(step: u64, record: u64) -> u64 {
    step * 8 + record
}

/// What a notice of a wrong step names: a place no demand can have.
pub fn fraud_place(step: u64) -> u64 {
    step * 8 + 7
}

impl Notice {
    /// What the notice says, hidden by `salt`: that `owner` has a proof
    /// against `place` in the batch with these steps.
    pub fn hash(owner: &[u8; 28], steps_root: &Hash, place: u64, salt: &Hash) -> Hash {
        let said = plutus::noticed(owner, steps_root, place, salt).cbor();
        h("tesseract/l2/notice", &[&said])
    }

    /// The name of the token that carries notice `hash`, given at time `at`.
    /// Its minting policy sees to the time.
    pub fn token(at: u64, hash: &Hash) -> Hash {
        let data = [&at.to_le_bytes()[..], hash].concat();
        h("tesseract/l2/notice-token", &[&data])
    }
}

/// What the next batch builds on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tip {
    pub number: u64,
    pub post_root: Hash,
    /// Inbox messages consumed by the end of the batch.
    pub inbox_done: u64,
    /// The inbox when the batch was committed.
    pub inbox_len: u64,
}

/// What is kept of the last final batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Final {
    pub tip: Tip,
    /// The withdrawal tree after it, and `State::to_midnight`.
    pub wd_root: Hash,
    pub to_midnight: u64,
}

/// A batch waiting for finality.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Batch {
    pub tip: Tip,
    /// Who posted it, by key hash.
    pub by: [u8; 28],
    pub pre_root: Hash,
    /// Root over the posted entries, and how many there are.
    pub steps_root: Hash,
    pub steps: u64,
    /// The withdrawal tree after the batch, and `State::to_midnight`.
    pub wd_root: Hash,
    pub to_midnight: u64,
    pub inbox_root: Hash,
    pub committed_at: u64,
    /// Root over the demands made of it, and how many are unanswered.
    pub demands_root: Hash,
    pub open_demands: u64,
}

impl Batch {
    pub fn leaf(&self) -> Hash {
        h("tesseract/l2/batch", &[&plutus::batch(self).cbor()])
    }
}

/// A pending batch, shown to be one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchOpening {
    pub batch: Batch,
    pub path: Vec<Hash>,
}

/// The contract's record. Its size does not depend on what is pending.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settlement {
    pub params: Params,
    pub inbox_len: u64,
    pub inbox_root: Hash,
    /// Claimed withdrawals: a tree with a non-empty leaf at each index paid.
    pub claimed_root: Hash,
    /// Returns from Midnight taken in so far, and the lovelace they carried.
    pub returns: u64,
    pub returned: u64,
    /// Lovelace the sequencer has at stake.
    pub bond: u64,
    /// When a batch last became final.
    pub progress_at: u64,
    pub finalized: Final,
    /// The newest batch: `finalized` if none is pending.
    pub tip: Tip,
    /// The pending batches, each at its number modulo `MAX_PENDING`. What is
    /// at other places is left over and cannot be opened.
    pub batches_root: Hash,
}

/// One posted step: `state root after it || its records`.
pub fn entry(root: &Hash, records: &[u8]) -> Vec<u8> {
    [&root[..], records].concat()
}

pub fn entry_leaf(entry: &[u8]) -> Hash {
    h("tesseract/l2/step", &[entry])
}

/// The root over the posted entries, padded with empty leaves to a power of
/// two.
pub fn steps_root(entries: &[Vec<u8>]) -> Hash {
    let mut level: Vec<Hash> = entries.iter().map(|e| entry_leaf(e)).collect();
    level.resize(entries.len().next_power_of_two(), empty_leaf());
    while level.len() > 1 {
        level = level.chunks(2).map(|c| node(&c[0], &c[1])).collect();
    }
    level[0]
}

/// How many attestors signed return number `index` from Midnight. `sigs[i]`
/// belongs to attestor `i`, and is empty if there is none; one that is there
/// must verify.
fn attested(
    attestors: &[Hash; 3],
    rollup: &[u8],
    index: u64,
    (key, amount): (&Hash, u64),
    sigs: &[Vec<u8>],
) -> Result<u64, Rejected> {
    ensure(sigs.len() == 3, "one signature or blank per attestor")?;
    let mut n = 0;
    for (attestor, sig) in attestors.iter().zip(sigs) {
        if sig.is_empty() {
            continue;
        }
        ensure(
            verify_return(attestor, rollup, index, key, amount, sig),
            "attestor signature does not verify",
        )?;
        n += 1;
    }
    Ok(n)
}

/// The leaf that marks a withdrawal as paid.
pub fn claimed_leaf() -> Hash {
    h("tesseract/l2/claimed", &[])
}

/// `demand_place`, if there can be such a record.
fn slot(b: &Batch, step: u64, record: u64) -> Result<u64, Rejected> {
    ensure(step < b.steps && record < GROUP as u64, "no such step")?;
    Ok(demand_place(step, record))
}

/// Opens step `i` of a batch: its entry, the entry before it (which carries
/// the step's pre-state root) and that pre-state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepOpening {
    pub entry: Vec<u8>,
    pub path: Vec<Hash>,
    /// Unused for step 0, whose pre-state is the batch's.
    pub prev_entry: Vec<u8>,
    pub prev_path: Vec<Hash>,
    pub pre: State,
}

impl StepOpening {
    pub fn new(entries: &[Vec<u8>], i: usize, pre: State) -> Self {
        let mut t = Smt::new(smt::depth_for(entries.len() as u64));
        for (j, e) in entries.iter().enumerate() {
            t.set(j as u64, entry_leaf(e));
        }
        let (prev_entry, prev_path) = if i == 0 {
            (vec![], vec![])
        } else {
            (entries[i - 1].clone(), t.path(i as u64 - 1))
        };
        StepOpening {
            entry: entries[i].clone(),
            path: t.path(i as u64),
            prev_entry,
            prev_path,
            pre,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Lock `amount` lovelace; opens a layer 2 account for `key`.
    Deposit {
        key: Hash,
        amount: u64,
        path: Vec<Hash>,
    },
    /// Post a transaction the sequencer must include. `Env::shown` has the
    /// token that says it is signed.
    Force { msg: Vec<u8>, path: Vec<Hash> },
    /// Post a batch: every entry, and the state it ends in. `old` is what is
    /// left over in its place.
    Commit {
        entries: Vec<Vec<u8>>,
        post: State,
        old: Hash,
        path: Vec<Hash>,
    },
    /// Demand the signature of a record.
    Demand {
        batch: Box<BatchOpening>,
        step: u64,
        record: u64,
        notice: Option<Notice>,
        path: Vec<Hash>,
    },
    /// Show it: `Env::shown` has the token that says so.
    Answer {
        batch: Box<BatchOpening>,
        step: u64,
        record: u64,
        open: Box<StepOpening>,
        witness: Box<Witness>,
        asked: Asked,
        path: Vec<Hash>,
    },
    /// Show that a step's posted root is wrong. Reverts the batch and all
    /// after it. `before` opens the batch it was built on, unless that is
    /// final.
    Fraud {
        batch: Box<BatchOpening>,
        before: Option<Box<BatchOpening>>,
        step: u64,
        open: Box<StepOpening>,
        witnesses: Vec<Witness>,
        notice: Option<Notice>,
    },
    /// A demand went unanswered: same effect.
    Timeout {
        batch: Box<BatchOpening>,
        before: Option<Box<BatchOpening>>,
        step: u64,
        record: u64,
        asked: Asked,
        path: Vec<Hash>,
    },
    /// The oldest batch outlived its window.
    Finalize { batch: Box<BatchOpening> },
    /// Pay a finalised withdrawal to Cardano.
    Claim {
        index: u64,
        dest: Hash,
        amount: u64,
        path: Vec<Hash>,
        claimed_path: Vec<Hash>,
    },
    /// Take in the next return from Midnight, on the attestors' word. Its
    /// lovelace never left the contract.
    Return {
        key: Hash,
        amount: u64,
        path: Vec<Hash>,
        sigs: Vec<Vec<u8>>,
    },
    /// Add to the sequencer's bond.
    Bond { amount: u64 },
    /// Give the sequencer its bond back, when no batch is waiting.
    Unbond,
}

/// What the transaction around the action shows.
#[derive(Clone, Debug)]
pub struct Env {
    pub rollup: Vec<u8>,
    /// Validity interval, in ms.
    pub from: u64,
    pub to: u64,
    /// Key hashes the transaction names as signers.
    pub signers: Vec<[u8; 28]>,
    /// Names of the notice and signature tokens it shows.
    pub shown: Vec<Hash>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rejected(pub &'static str);

/// Lovelace the action moves: into the contract, or out to a key hash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Funds {
    None,
    In(u64),
    Out { key_hash: [u8; 28], amount: u64 },
}

fn ensure(ok: bool, why: &'static str) -> Result<(), Rejected> {
    if ok {
        Ok(())
    } else {
        Err(Rejected(why))
    }
}

fn replace(
    root: &Hash,
    index: u64,
    path: &[Hash],
    old: &Hash,
    new: &Hash,
    depth: usize,
) -> Result<Hash, Rejected> {
    ensure(
        smt::fold(old, index, path, depth).as_ref() == Some(root),
        "path does not open the tree",
    )?;
    Ok(smt::fold(new, index, path, depth).expect("same path"))
}

impl Env {
    fn first(&self) -> Result<[u8; 28], Rejected> {
        self.signers
            .first()
            .copied()
            .ok_or(Rejected("nobody signed"))
    }

    /// Does it show that `key` signed `digest`?
    fn signed(&self, key: &Hash, digest: &Hash) -> Result<(), Rejected> {
        ensure(
            self.shown.contains(&mldsa::fact(key, digest)),
            "no such signature",
        )
    }
}

impl Params {
    /// An honest sequencer must be able to finalise before `stale` runs out,
    /// two quorums must share an attestor, and every payout must be large
    /// enough for an output.
    pub fn sane(&self) -> bool {
        let [a, b, c] = &self.attestors;
        self.window > 0
            && self.response > 0
            && self.stale > self.window + self.response
            && (a != b && b != c && a != c)
            && (self.quorum == 2 || self.quorum == 3)
            && self.bond >= 2 * MIN_AMOUNT
            && self.demand >= MIN_AMOUNT
            && self.notice > 0
            && self.notice < self.window
    }
}

impl Settlement {
    pub fn genesis(params: Params, now: u64) -> Self {
        assert!(params.sane(), "unsafe parameters");
        let e = smt::empty_root(TREE_DEPTH);
        let tip = Tip {
            number: 0,
            post_root: State::genesis().root(),
            inbox_done: 0,
            inbox_len: 0,
        };
        Settlement {
            params,
            inbox_len: 0,
            inbox_root: e,
            claimed_root: e,
            returns: 0,
            returned: 0,
            bond: 0,
            progress_at: now,
            finalized: Final {
                tip: tip.clone(),
                wd_root: e,
                to_midnight: 0,
            },
            tip,
            batches_root: smt::empty_root(BATCH_DEPTH),
        }
    }

    /// Who answers for a batch posted with these signers.
    fn author(&self, env: &Env) -> Result<[u8; 28], Rejected> {
        if env.signers.contains(&self.params.sequencer) {
            Ok(self.params.sequencer)
        } else {
            env.first()
        }
    }

    /// What a demand at `place` in `b` puts on record.
    fn asked(
        &self,
        env: &Env,
        b: &Batch,
        place: u64,
        notice: Option<&Notice>,
    ) -> Result<Asked, Rejected> {
        let who = self.noticed(env, b, place, notice)?;
        Ok(Asked {
            deadline: env.to + self.params.response,
            by: who.map_or_else(|| env.first(), Ok)?,
            noticed: who.is_some(),
        })
    }

    /// Check that `o` is a pending batch.
    fn pending<'a>(&self, o: &'a BatchOpening) -> Result<&'a Batch, Rejected> {
        let n = o.batch.tip.number;
        ensure(
            n > self.finalized.tip.number && n <= self.tip.number,
            "no such pending batch",
        )?;
        ensure(
            smt::fold(&o.batch.leaf(), n % MAX_PENDING, &o.path, BATCH_DEPTH)
                == Some(self.batches_root),
            "not the batch",
        )?;
        Ok(&o.batch)
    }

    /// Put `new` in the place of the batch `o` opens.
    fn amend(&mut self, o: &BatchOpening, new: &Batch) {
        let i = new.tip.number % MAX_PENDING;
        self.batches_root =
            smt::fold(&new.leaf(), i, &o.path, BATCH_DEPTH).expect("it opened the batch");
    }

    /// Who gave notice, in time, of a proof against `place` in `b`.
    fn noticed(
        &self,
        env: &Env,
        b: &Batch,
        place: u64,
        notice: Option<&Notice>,
    ) -> Result<Option<[u8; 28]>, Rejected> {
        let Some(Notice { owner, at, salt }) = notice else {
            return Ok(None);
        };
        let hash = Notice::hash(owner, &b.steps_root, place, salt);
        ensure(
            env.shown.contains(&Notice::token(*at, &hash)),
            "no such notice",
        )?;
        ensure(
            env.from >= at.saturating_add(self.params.notice),
            "the notice is too new",
        )?;
        Ok(Some(*owner))
    }

    /// Drop `b` and all after it. Its author loses a bond, and half of that
    /// goes to `reward`, if anyone gave notice.
    fn revert(
        &mut self,
        b: &Batch,
        before: Option<&BatchOpening>,
        reward: bool,
    ) -> Result<u64, Rejected> {
        let number = b.tip.number;
        self.tip = if number - 1 == self.finalized.tip.number {
            ensure(before.is_none(), "the batch before is final")?;
            self.finalized.tip.clone()
        } else {
            let o = before.ok_or(Rejected("the batch before is missing"))?;
            let last = self.pending(o)?;
            ensure(last.tip.number == number - 1, "not the batch before")?;
            last.tip.clone()
        };
        // One bond covers all the sequencer has waiting, so an earlier proof
        // may have taken it. Anyone else put theirs in with the batch.
        let lost = if b.by == self.params.sequencer {
            self.bond.min(self.params.bond)
        } else {
            self.params.bond
        };
        if b.by == self.params.sequencer {
            self.bond -= lost;
        }
        Ok(if reward { lost / 2 } else { 0 })
    }

    pub fn context(b: &Batch, rollup: &[u8]) -> Context {
        Context {
            rollup: rollup.to_vec(),
            batch: b.tip.number,
            inbox_root: b.inbox_root,
            inbox_len: b.tip.inbox_len,
        }
    }

    /// Check `o` against `b`: the step's posted root and records.
    fn open<'a>(b: &Batch, step: u64, o: &'a StepOpening) -> Result<(Hash, &'a [u8]), Rejected> {
        let depth = smt::depth_for(b.steps);
        ensure(step < b.steps, "no such step")?;
        ensure(
            smt::fold(&entry_leaf(&o.entry), step, &o.path, depth) == Some(b.steps_root),
            "entry is not in the batch",
        )?;
        let pre_root = if step == 0 {
            b.pre_root
        } else {
            ensure(
                smt::fold(&entry_leaf(&o.prev_entry), step - 1, &o.prev_path, depth)
                    == Some(b.steps_root),
                "previous entry is not in the batch",
            )?;
            o.prev_entry[..32].try_into().unwrap()
        };
        ensure(o.pre.root() == pre_root, "wrong pre-state")?;
        Ok((o.entry[..32].try_into().unwrap(), &o.entry[32..]))
    }

    fn push_inbox(&mut self, msg: &[u8], path: &[Hash]) -> Result<(), Rejected> {
        ensure(self.inbox_len < HALF_TREE, "inbox is full")?;
        self.inbox_root = replace(
            &self.inbox_root,
            self.inbox_len,
            path,
            &empty_leaf(),
            &inbox_leaf(msg),
            TREE_DEPTH,
        )?;
        self.inbox_len += 1;
        Ok(())
    }

    /// The record after `action`, and the funds it moves.
    pub fn apply(&self, env: &Env, action: &Action) -> Result<(Settlement, Funds), Rejected> {
        let mut s = self.clone();
        let short = env.from <= env.to && env.to - env.from <= MAX_VALIDITY_MS;
        let mut funds = Funds::None;
        match action {
            Action::Deposit { key, amount, path } => {
                ensure(*amount >= MIN_AMOUNT, "deposit too small")?;
                s.push_inbox(&deposit_msg(key, *amount), path)?;
                funds = Funds::In(*amount);
            }
            Action::Force { msg, path } => {
                ensure(msg.first() == Some(&1), "not a forced transaction")?;
                ensure(
                    msg.len() > FORCED && msg.len() <= FORCED + MAX_RECORD,
                    "wrong length",
                )?;
                let nonce = u64::from_le_bytes(msg[33..FORCED].try_into().unwrap());
                let digest = mldsa::digest(&env.rollup, nonce, &msg[FORCED..]);
                env.signed(msg[1..33].try_into().unwrap(), &digest)?;
                s.push_inbox(msg, path)?;
            }
            Action::Commit {
                entries,
                post,
                old,
                path,
            } => {
                ensure(short, "validity interval too long")?;
                let by = self.author(env)?;
                if by == self.params.sequencer {
                    ensure(self.bond >= self.params.bond, "no bond")?;
                } else {
                    ensure(
                        env.from >= self.progress_at + self.params.stale,
                        "not the sequencer's turn to be replaced",
                    )?;
                    funds = Funds::In(self.params.bond);
                }
                ensure(
                    self.tip.number - self.finalized.tip.number < MAX_PENDING,
                    "too many pending batches",
                )?;
                ensure(!entries.is_empty(), "empty batch")?;
                ensure(entries.len() <= MAX_STEPS, "too many steps")?;
                ensure(
                    entries.iter().all(|e| e.len() > 32 && e.len() <= MAX_ENTRY),
                    "bad entry length",
                )?;
                let tip = &self.tip;
                let post_root = post.root();
                ensure(
                    entries.last().unwrap()[..32] == post_root,
                    "last entry is not the final state",
                )?;
                ensure(
                    post.inbox_count <= self.inbox_len
                        && post.inbox_count >= tip.inbox_len.min(tip.inbox_done + INBOX_BATCH),
                    "inbox not consumed",
                )?;
                let b = Batch {
                    tip: Tip {
                        number: tip.number + 1,
                        post_root,
                        inbox_done: post.inbox_count,
                        inbox_len: self.inbox_len,
                    },
                    by,
                    pre_root: tip.post_root,
                    steps_root: steps_root(entries),
                    steps: entries.len() as u64,
                    wd_root: post.wd_root,
                    to_midnight: post.to_midnight,
                    inbox_root: self.inbox_root,
                    committed_at: env.to,
                    demands_root: smt::empty_root(DEMAND_DEPTH),
                    open_demands: 0,
                };
                s.batches_root = replace(
                    &self.batches_root,
                    b.tip.number % MAX_PENDING,
                    path,
                    old,
                    &b.leaf(),
                    BATCH_DEPTH,
                )?;
                s.tip = b.tip;
            }
            Action::Demand {
                batch,
                step,
                record,
                notice,
                path,
            } => {
                let mut b = self.pending(batch)?.clone();
                ensure(short, "validity interval too long")?;
                ensure(
                    env.to <= b.committed_at + self.params.window,
                    "challenge window is over",
                )?;
                let at = slot(&b, *step, *record)?;
                let asked = self.asked(env, &b, at, notice.as_ref())?;
                b.demands_root = replace(
                    &b.demands_root,
                    at,
                    path,
                    &empty_leaf(),
                    &demand_leaf(Some(&asked)),
                    DEMAND_DEPTH,
                )?;
                b.open_demands += 1;
                s.amend(batch, &b);
                funds = Funds::In(self.params.demand);
            }
            Action::Answer {
                batch,
                step,
                record,
                open,
                witness,
                asked,
                path,
            } => {
                let mut b = self.pending(batch)?.clone();
                let (_, records) = Self::open(&b, *step, open)?;
                let ctx = Self::context(&b, &env.rollup);
                match state::needs(&open.pre, &ctx, records, *record, witness) {
                    Err(_) => return Err(Rejected("bad witness")),
                    Ok(Needs::Nothing) => {}
                    Ok(Needs::Everything) => return Err(Rejected("nobody can sign it")),
                    Ok(Needs::Signature { key, digest }) => env.signed(&key, &digest)?,
                }
                ensure(env.to <= asked.deadline, "too late")?;
                b.demands_root = replace(
                    &b.demands_root,
                    slot(&b, *step, *record)?,
                    path,
                    &demand_leaf(Some(asked)),
                    &demand_leaf(None),
                    DEMAND_DEPTH,
                )?;
                b.open_demands -= 1;
                s.amend(batch, &b);
                funds = Funds::Out {
                    key_hash: b.by,
                    amount: self.params.demand,
                };
            }
            Action::Fraud {
                batch,
                before,
                step,
                open,
                witnesses,
                notice,
            } => {
                let b = self.pending(batch)?;
                let (claimed, records) = Self::open(b, *step, open)?;
                let ctx = Self::context(b, &env.rollup);
                match state::step(&open.pre, &ctx, records, witnesses) {
                    Err(_) => return Err(Rejected("bad witness")),
                    Ok(Outcome::Valid(p)) => {
                        ensure(p.root() != claimed, "the step is correct")?;
                    }
                    Ok(Outcome::Invalid) => {}
                }
                let who = self.noticed(env, b, fraud_place(*step), notice.as_ref())?;
                let amount = s.revert(b, before.as_deref(), who.is_some())?;
                if let (Some(key_hash), 1..) = (who, amount) {
                    funds = Funds::Out { key_hash, amount };
                }
            }
            Action::Timeout {
                batch,
                before,
                step,
                record,
                asked,
                path,
            } => {
                let b = self.pending(batch)?;
                ensure(env.from > asked.deadline, "not expired")?;
                let at = slot(b, *step, *record)?;
                ensure(
                    smt::fold(&demand_leaf(Some(asked)), at, path, DEMAND_DEPTH)
                        == Some(b.demands_root),
                    "no such open demand",
                )?;
                let reward = s.revert(b, before.as_deref(), asked.noticed)?;
                funds = Funds::Out {
                    key_hash: asked.by,
                    amount: self.params.demand + reward,
                };
            }
            Action::Finalize { batch } => {
                let b = self.pending(batch)?;
                ensure(
                    b.tip.number == self.finalized.tip.number + 1,
                    "an older batch is pending",
                )?;
                ensure(
                    env.from > b.committed_at + self.params.window,
                    "window still open",
                )?;
                ensure(b.open_demands == 0, "open demand")?;
                s.progress_at = env.from;
                s.finalized = Final {
                    tip: b.tip.clone(),
                    wd_root: b.wd_root,
                    to_midnight: b.to_midnight,
                };
                if b.by != self.params.sequencer {
                    funds = Funds::Out {
                        key_hash: b.by,
                        amount: self.params.bond,
                    };
                }
            }
            Action::Claim {
                index,
                dest,
                amount,
                path,
                claimed_path,
            } => {
                let leaf = withdrawal_leaf(*index, CHAIN_CARDANO, dest, *amount);
                ensure(
                    smt::fold(&leaf, *index, path, TREE_DEPTH) == Some(self.finalized.wd_root),
                    "withdrawal is not final",
                )?;
                s.claimed_root = replace(
                    &self.claimed_root,
                    *index,
                    claimed_path,
                    &empty_leaf(),
                    &claimed_leaf(),
                    TREE_DEPTH,
                )?;
                funds = Funds::Out {
                    key_hash: dest[..28].try_into().unwrap(),
                    amount: *amount,
                };
            }
            Action::Return {
                key,
                amount,
                path,
                sigs,
            } => {
                ensure(*amount >= MIN_AMOUNT, "return too small")?;
                // The attestors are trusted with what is on Midnight, and
                // with nothing else: no more comes back than went out.
                ensure(
                    u128::from(self.returned) + u128::from(*amount)
                        <= u128::from(self.finalized.to_midnight),
                    "more than went to Midnight",
                )?;
                let signed = attested(
                    &self.params.attestors,
                    &env.rollup,
                    self.returns,
                    (key, *amount),
                    sigs,
                )?;
                ensure(signed >= self.params.quorum, "no quorum")?;
                s.push_inbox(&deposit_msg(key, *amount), path)?;
                s.returns += 1;
                s.returned += amount;
            }
            Action::Bond { amount } => {
                ensure(*amount >= MIN_AMOUNT, "bond too small")?;
                s.bond += amount;
                funds = Funds::In(*amount);
            }
            Action::Unbond => {
                ensure(
                    env.signers.contains(&self.params.sequencer),
                    "not the sequencer",
                )?;
                ensure(
                    self.tip.number == self.finalized.tip.number,
                    "a batch is waiting",
                )?;
                ensure(self.bond > 0, "no bond")?;
                s.bond = 0;
                funds = Funds::Out {
                    key_hash: self.params.sequencer,
                    amount: self.bond,
                };
            }
        }
        Ok((s, funds))
    }
}

/// The demands made of one batch.
#[derive(Clone, Debug)]
struct Demands {
    tree: Smt,
    asked: HashMap<u64, Asked>,
}

/// What the contract keeps only roots of, as anyone can rebuild it from the
/// actions on Cardano.
#[derive(Clone, Debug)]
pub struct Batches {
    /// The pending batches, oldest first.
    pub live: Vec<Batch>,
    demands: Vec<Demands>,
    tree: Smt,
    /// Every leaf ever set in `tree`.
    leaves: HashMap<u64, Hash>,
}

impl Default for Batches {
    fn default() -> Self {
        Batches {
            live: vec![],
            demands: vec![],
            tree: Smt::new(BATCH_DEPTH),
            leaves: HashMap::new(),
        }
    }
}

impl Batches {
    pub fn find(&self, number: u64) -> Result<usize, Rejected> {
        let found = self.live.iter().position(|b| b.tip.number == number);
        found.ok_or(Rejected("no such pending batch"))
    }

    pub fn open(&self, number: u64) -> Result<Box<BatchOpening>, Rejected> {
        let i = self.find(number)?;
        Ok(Box::new(BatchOpening {
            batch: self.live[i].clone(),
            path: self.tree.path(number % MAX_PENDING),
        }))
    }

    /// The batch before `number`, if that is pending.
    pub fn before(&self, number: u64) -> Option<Box<BatchOpening>> {
        self.open(number - 1).ok()
    }

    /// The commit of a batch on top of `s`.
    pub fn commit(&self, s: &Settlement, entries: Vec<Vec<u8>>, post: State) -> Action {
        let i = (s.tip.number + 1) % MAX_PENDING;
        Action::Commit {
            entries,
            post,
            old: self.leaves.get(&i).copied().unwrap_or_else(empty_leaf),
            path: self.tree.path(i),
        }
    }

    /// The open demand for record `j` of step `i`.
    pub fn asked(&self, number: u64, (i, j): (u64, u64)) -> Result<Asked, Rejected> {
        let d = &self.demands[self.find(number)?];
        let asked = d.asked.get(&demand_place(i, j)).cloned();
        asked.ok_or(Rejected("no such open demand"))
    }

    /// The path of its place among the demands.
    pub fn place(&self, number: u64, (i, j): (u64, u64)) -> Result<Vec<Hash>, Rejected> {
        Ok(self.demands[self.find(number)?]
            .tree
            .path(demand_place(i, j)))
    }

    pub fn demand(
        &self,
        number: u64,
        at: (u64, u64),
        notice: Option<Notice>,
    ) -> Result<Action, Rejected> {
        Ok(Action::Demand {
            batch: self.open(number)?,
            step: at.0,
            record: at.1,
            notice,
            path: self.place(number, at)?,
        })
    }

    pub fn timeout(&self, number: u64, at: (u64, u64)) -> Result<Action, Rejected> {
        Ok(Action::Timeout {
            batch: self.open(number)?,
            before: self.before(number),
            step: at.0,
            record: at.1,
            asked: self.asked(number, at)?,
            path: self.place(number, at)?,
        })
    }

    pub fn finalize(&self) -> Result<Action, Rejected> {
        let b = self.live.first().ok_or(Rejected("nothing to finalise"))?;
        Ok(Action::Finalize {
            batch: self.open(b.tip.number)?,
        })
    }

    /// Follow an action the contract took, from `was` to `now`.
    pub fn follow(&mut self, was: &Settlement, now: &Settlement, env: &Env, action: &Action) {
        match action {
            Action::Commit { entries, post, .. } => {
                self.live.push(Batch {
                    tip: now.tip.clone(),
                    by: was.author(env).expect("it was taken"),
                    pre_root: was.tip.post_root,
                    steps_root: steps_root(entries),
                    steps: entries.len() as u64,
                    wd_root: post.wd_root,
                    to_midnight: post.to_midnight,
                    inbox_root: was.inbox_root,
                    committed_at: env.to,
                    demands_root: smt::empty_root(DEMAND_DEPTH),
                    open_demands: 0,
                });
                self.demands.push(Demands {
                    tree: Smt::new(DEMAND_DEPTH),
                    asked: HashMap::new(),
                });
                self.store(self.live.len() - 1);
            }
            Action::Demand {
                batch,
                step,
                record,
                notice,
                ..
            } => {
                let at = demand_place(*step, *record);
                let asked = was.asked(env, &batch.batch, at, notice.as_ref());
                self.mark(batch, at, Some(asked.expect("it was taken")));
            }
            Action::Answer {
                batch,
                step,
                record,
                ..
            } => self.mark(batch, demand_place(*step, *record), None),
            Action::Fraud { batch, .. } | Action::Timeout { batch, .. } => {
                let i = self.find(batch.batch.tip.number).expect("it was pending");
                self.live.truncate(i);
                self.demands.truncate(i);
            }
            Action::Finalize { .. } => {
                self.live.remove(0);
                self.demands.remove(0);
            }
            Action::Deposit { .. }
            | Action::Force { .. }
            | Action::Claim { .. }
            | Action::Return { .. }
            | Action::Bond { .. }
            | Action::Unbond => {}
        }
        assert_eq!(self.tree.root(), now.batches_root);
    }

    fn mark(&mut self, o: &BatchOpening, at: u64, asked: Option<Asked>) {
        let i = self.find(o.batch.tip.number).expect("it was pending");
        let (b, d) = (&mut self.live[i], &mut self.demands[i]);
        d.tree.set(at, demand_leaf(asked.as_ref()));
        b.demands_root = d.tree.root();
        match asked {
            Some(asked) => {
                d.asked.insert(at, asked);
                b.open_demands += 1;
            }
            None => {
                d.asked.remove(&at);
                b.open_demands -= 1;
            }
        }
        self.store(i);
    }

    fn store(&mut self, i: usize) {
        let b = &self.live[i];
        let (at, leaf) = (b.tip.number % MAX_PENDING, b.leaf());
        self.tree.set(at, leaf);
        self.leaves.insert(at, leaf);
    }
}
