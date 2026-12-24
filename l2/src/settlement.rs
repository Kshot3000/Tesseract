//! A reference model of the Cardano settlement contract.
//!
//! One UTxO holds the rollup's funds and this record as its datum; every
//! action spends and recreates it. `cardano/lib/tesseract_l2/settlement.ak`
//! is the same function, and the generated vectors check that both produce
//! the same next record.

use ed25519_dalek::{Signature, VerifyingKey};

use crate::hash::{h, Hash};
use crate::key::SIG_LEN;
use crate::smt::{self, empty_leaf, node, Smt};
use crate::state::{
    self, deposit_msg, inbox_leaf, withdrawal_leaf, Context, Outcome, Record, State, Witness,
    CHAIN_CARDANO, HALF_TREE, MIN_AMOUNT, TREE_DEPTH,
};

/// Inbox messages a batch must consume when that many are waiting.
pub const INBOX_BATCH: u64 = 64;
/// Most batches waiting for finality at once.
pub const MAX_PENDING: usize = 8;
/// Longest validity interval a time-dependent action may use (1 hour).
pub const MAX_VALIDITY_MS: u64 = 3_600_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Params {
    /// Payment key hash that may commit while the rollup makes progress.
    pub sequencer: [u8; 28],
    /// Ed25519 keys whose word is taken for what happened on Midnight, and
    /// how many of them must agree.
    pub attestors: [[u8; 32]; 3],
    pub quorum: u64,
    /// How long a batch can have its signatures demanded, in ms.
    pub window: u64,
    /// How long the answer to a challenge may take, in ms.
    pub response: u64,
    /// Without a finalised batch for this long, anyone may commit, in ms.
    pub stale: u64,
}

/// A demand for the signature of step `step`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Challenge {
    pub step: u64,
    /// Answer by then, or 0 once answered.
    pub deadline: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Batch {
    pub number: u64,
    /// State root before and after the batch.
    pub pre_root: Hash,
    pub post_root: Hash,
    /// Root over the posted entries, and how many there are.
    pub steps_root: Hash,
    pub steps: u64,
    /// The withdrawal tree after the batch, and `State::to_midnight`.
    pub wd_root: Hash,
    pub to_midnight: u64,
    /// Inbox messages consumed by the end of the batch.
    pub inbox_done: u64,
    /// The inbox when the batch was committed.
    pub inbox_len: u64,
    pub inbox_root: Hash,
    pub committed_at: u64,
    pub challenges: Vec<Challenge>,
}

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
    /// When a batch last became final.
    pub progress_at: u64,
    pub finalized: Batch,
    /// Oldest first.
    pub pending: Vec<Batch>,
}

/// One posted step: `state root after it || record`.
pub fn entry(root: &Hash, record: &[u8]) -> Vec<u8> {
    [&root[..], record].concat()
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

/// What an attestor signs for return number `index` from Midnight.
pub fn return_digest(rollup: &[u8], index: u64, key: &Hash, amount: u64) -> Hash {
    h(
        "tesseract/l2/return",
        &[&[rollup, &index.to_le_bytes(), key, &amount.to_le_bytes()].concat()],
    )
}

/// How many attestors signed. `sigs[i]` belongs to attestor `i`, and is empty
/// if there is none; one that is there must verify.
fn attested(attestors: &[[u8; 32]; 3], digest: &Hash, sigs: &[Vec<u8>]) -> Result<u64, Rejected> {
    ensure(sigs.len() == 3, "one signature or blank per attestor")?;
    let mut n = 0;
    for (key, sig) in attestors.iter().zip(sigs) {
        if sig.is_empty() {
            continue;
        }
        let ok = VerifyingKey::from_bytes(key)
            .and_then(|k| k.verify_strict(digest, &Signature::from_slice(sig)?))
            .is_ok();
        ensure(ok, "attestor signature does not verify")?;
        n += 1;
    }
    Ok(n)
}

/// The leaf that marks a withdrawal as paid.
pub fn claimed_leaf() -> Hash {
    h("tesseract/l2/claimed", &[])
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
    /// Post a signed transaction the sequencer must include.
    Force { msg: Vec<u8>, path: Vec<Hash> },
    /// Post a batch: every entry, and the state it ends in.
    Commit { entries: Vec<Vec<u8>>, post: State },
    /// Demand the signature of a step.
    Demand { batch: u64, step: u64 },
    /// Give it.
    Answer {
        batch: u64,
        step: u64,
        open: Box<StepOpening>,
        witness: Box<Witness>,
        sig: Vec<u8>,
    },
    /// Show that a step's posted root is wrong. Reverts the batch and all
    /// after it.
    Fraud {
        batch: u64,
        step: u64,
        open: Box<StepOpening>,
        witness: Box<Witness>,
    },
    /// A challenge went unanswered: same effect.
    Timeout { batch: u64, step: u64 },
    /// The oldest batch outlived its window.
    Finalize,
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
}

/// What the transaction around the action shows.
#[derive(Clone, Debug)]
pub struct Env {
    pub rollup: Vec<u8>,
    /// Validity interval, in ms.
    pub from: u64,
    pub to: u64,
    pub signers: Vec<[u8; 28]>,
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
) -> Result<Hash, Rejected> {
    ensure(
        smt::fold(old, index, path, TREE_DEPTH).as_ref() == Some(root),
        "path does not open the tree",
    )?;
    Ok(smt::fold(new, index, path, TREE_DEPTH).expect("same path"))
}

impl Params {
    /// An honest sequencer must be able to finalise before `stale` runs out,
    /// and two quorums must share an attestor.
    pub fn sane(&self) -> bool {
        let [a, b, c] = &self.attestors;
        self.window > 0
            && self.response > 0
            && self.stale > self.window + self.response
            && (a != b && b != c && a != c)
            && (self.quorum == 2 || self.quorum == 3)
    }
}

impl Settlement {
    pub fn genesis(params: Params, now: u64) -> Self {
        assert!(params.sane(), "unsafe parameters");
        let e = smt::empty_root(TREE_DEPTH);
        let root = State::genesis().root();
        Settlement {
            params,
            inbox_len: 0,
            inbox_root: e,
            claimed_root: e,
            returns: 0,
            returned: 0,
            progress_at: now,
            finalized: Batch {
                number: 0,
                pre_root: root,
                post_root: root,
                steps_root: empty_leaf(),
                steps: 0,
                wd_root: e,
                to_midnight: 0,
                inbox_done: 0,
                inbox_len: 0,
                inbox_root: e,
                committed_at: now,
                challenges: vec![],
            },
            pending: vec![],
        }
    }

    pub fn tip(&self) -> &Batch {
        self.pending.last().unwrap_or(&self.finalized)
    }

    fn find(&self, number: u64) -> Result<usize, Rejected> {
        self.pending
            .iter()
            .position(|b| b.number == number)
            .ok_or(Rejected("no such pending batch"))
    }

    pub fn context(b: &Batch, rollup: &[u8]) -> Context {
        Context {
            rollup: rollup.to_vec(),
            batch: b.number,
            inbox_root: b.inbox_root,
            inbox_len: b.inbox_len,
        }
    }

    /// Check `o` against `b`: the step's posted root and record.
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
                    msg.len() > 1 + SIG_LEN && msg.len() <= 1 + SIG_LEN + 46,
                    "wrong length",
                )?;
                s.push_inbox(msg, path)?;
            }
            Action::Commit { entries, post } => {
                ensure(short, "validity interval too long")?;
                ensure(
                    env.signers.contains(&self.params.sequencer)
                        || env.from >= self.progress_at + self.params.stale,
                    "not the sequencer's turn to be replaced",
                )?;
                ensure(self.pending.len() < MAX_PENDING, "too many pending batches")?;
                ensure(!entries.is_empty(), "empty batch")?;
                ensure(entries.iter().all(|e| e.len() > 32), "short entry")?;
                let tip = self.tip();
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
                s.pending.push(Batch {
                    number: tip.number + 1,
                    pre_root: tip.post_root,
                    post_root,
                    steps_root: steps_root(entries),
                    steps: entries.len() as u64,
                    wd_root: post.wd_root,
                    to_midnight: post.to_midnight,
                    inbox_done: post.inbox_count,
                    inbox_len: self.inbox_len,
                    inbox_root: self.inbox_root,
                    committed_at: env.to,
                    challenges: vec![],
                });
            }
            Action::Demand { batch, step } => {
                let i = self.find(*batch)?;
                let b = &mut s.pending[i];
                ensure(short, "validity interval too long")?;
                ensure(*step < b.steps, "no such step")?;
                ensure(
                    env.to <= b.committed_at + self.params.window,
                    "challenge window is over",
                )?;
                ensure(
                    b.challenges.iter().all(|c| c.step != *step),
                    "already challenged",
                )?;
                b.challenges.insert(
                    0,
                    Challenge {
                        step: *step,
                        deadline: env.to + self.params.response,
                    },
                );
            }
            Action::Answer {
                batch,
                step,
                open,
                witness,
                sig,
            } => {
                let i = self.find(*batch)?;
                let b = &self.pending[i];
                let (_, record) = Self::open(b, *step, open)?;
                let ok = match Record::decode(record) {
                    // Nothing to sign: the inbox is Cardano's own record.
                    Some(Record::Inbox) => true,
                    Some(r) => {
                        let ctx = Self::context(b, &env.rollup);
                        state::signature_ok(&open.pre, &ctx, &r, witness, sig)
                            .map_err(|_| Rejected("bad witness"))?
                    }
                    None => false,
                };
                ensure(ok, "signature does not verify")?;
                let c = s.pending[i]
                    .challenges
                    .iter_mut()
                    .find(|c| c.step == *step && c.deadline != 0)
                    .ok_or(Rejected("no such open challenge"))?;
                ensure(env.to <= c.deadline, "too late")?;
                c.deadline = 0;
            }
            Action::Fraud {
                batch,
                step,
                open,
                witness,
            } => {
                let i = self.find(*batch)?;
                let b = &self.pending[i];
                let (claimed, record) = Self::open(b, *step, open)?;
                let ctx = Self::context(b, &env.rollup);
                match state::step(&open.pre, &ctx, record, witness) {
                    Err(_) => return Err(Rejected("bad witness")),
                    Ok(Outcome::Valid(p)) => {
                        ensure(p.root() != claimed, "the step is correct")?;
                    }
                    Ok(Outcome::Invalid) => {}
                }
                s.pending.truncate(i);
            }
            Action::Timeout { batch, step } => {
                let i = self.find(*batch)?;
                ensure(
                    self.pending[i]
                        .challenges
                        .iter()
                        .any(|c| c.step == *step && c.deadline != 0 && env.from > c.deadline),
                    "no expired challenge",
                )?;
                s.pending.truncate(i);
            }
            Action::Finalize => {
                ensure(!self.pending.is_empty(), "nothing to finalise")?;
                let mut b = s.pending.remove(0);
                ensure(
                    env.from > b.committed_at + self.params.window,
                    "window still open",
                )?;
                ensure(
                    b.challenges.iter().all(|c| c.deadline == 0),
                    "open challenge",
                )?;
                b.challenges.clear();
                s.progress_at = env.from;
                s.finalized = b;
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
                let digest = return_digest(&env.rollup, self.returns, key, *amount);
                ensure(
                    attested(&self.params.attestors, &digest, sigs)? >= self.params.quorum,
                    "no quorum",
                )?;
                s.push_inbox(&deposit_msg(key, *amount), path)?;
                s.returns += 1;
                s.returned += amount;
            }
        }
        Ok((s, funds))
    }
}
