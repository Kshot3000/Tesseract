//! The state transition, as a pure function of commitments and a witness.
//!
//! This is what a fraud proof re-runs on Cardano, so
//! `cardano/lib/tesseract_l2/state.ak` must agree with it on every input;
//! `src/bin/vectors.rs` generates the cases both are tested on.
//!
//! Three results are kept apart:
//! * `Ok(Valid(state))`: the record is valid and leads to `state`;
//! * `Ok(Invalid)`: the record is not allowed here, so a batch holding it is
//!   fraudulent;
//! * `Err(BadWitness)`: the witness does not open the commitments. That says
//!   nothing about the record, and must never count as fraud.

use crate::hash::{h, Hash};
use crate::key::{self, KEY_SLOTS, SIG_LEN};
use crate::smt::{self, empty_leaf};

/// Depth of the account, inbox and withdrawal trees.
pub const TREE_DEPTH: usize = 20;
/// Most inbox messages, and the most accounts that may exist when a user
/// opens another. Each is half the account tree, so a deposit always finds a
/// free account.
pub const HALF_TREE: u64 = 1 << (TREE_DEPTH - 1);
/// Smallest deposit, account opening and withdrawal, in lovelace. A Cardano
/// output much smaller than this cannot exist.
pub const MIN_AMOUNT: u64 = 2_000_000;
/// Fee-free transactions an account may have in one batch.
pub const QUOTA: u64 = 16;

pub const CHAIN_CARDANO: u8 = 0;
pub const CHAIN_MIDNIGHT: u8 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Account {
    /// `key::commitment` of the account's key.
    pub key: Hash,
    pub balance: u64,
    /// Transactions sent so far. Never reset, not even by a new key.
    pub nonce: u64,
    /// The nonce at which `key` came into force.
    pub key_start: u64,
    /// Last batch this account sent in, and how many it sent there.
    pub window: u64,
    pub used: u64,
}

impl Account {
    pub fn open(key: Hash, balance: u64) -> Self {
        Account {
            key,
            balance,
            ..Default::default()
        }
    }

    /// One-time key position the next transaction must use.
    pub fn position(&self) -> u64 {
        self.nonce - self.key_start
    }

    pub fn leaf(&self) -> Hash {
        let mut b = Vec::with_capacity(72);
        b.extend_from_slice(&self.key);
        for x in [
            self.balance,
            self.nonce,
            self.key_start,
            self.window,
            self.used,
        ] {
            b.extend_from_slice(&x.to_le_bytes());
        }
        h("tesseract/l2/account", &[&b])
    }
}

/// A withdrawal's leaf in the withdrawal tree. A claim opens it.
pub fn withdrawal_leaf(index: u64, chain: u8, dest: &Hash, amount: u64) -> Hash {
    let mut b = Vec::with_capacity(49);
    b.extend_from_slice(&index.to_le_bytes());
    b.push(chain);
    b.extend_from_slice(dest);
    b.extend_from_slice(&amount.to_le_bytes());
    h("tesseract/l2/withdrawal", &[&b])
}

pub fn inbox_leaf(msg: &[u8]) -> Hash {
    h("tesseract/l2/inbox", &[msg])
}

/// Everything the layer 2 knows, in 96 bytes. Accounts and withdrawals fill
/// their trees from the left, so the counts say which leaves are in use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub accounts_root: Hash,
    pub account_count: u64,
    pub wd_root: Hash,
    pub wd_count: u64,
    /// Inbox messages consumed.
    pub inbox_count: u64,
    /// All lovelace ever withdrawn to Midnight: the most that may ever come
    /// back from there.
    pub to_midnight: u64,
}

impl State {
    pub fn genesis() -> Self {
        let e = smt::empty_root(TREE_DEPTH);
        State {
            accounts_root: e,
            account_count: 0,
            wd_root: e,
            wd_count: 0,
            inbox_count: 0,
            to_midnight: 0,
        }
    }

    pub fn root(&self) -> Hash {
        let mut b = Vec::with_capacity(96);
        b.extend_from_slice(&self.accounts_root);
        b.extend_from_slice(&self.account_count.to_le_bytes());
        b.extend_from_slice(&self.wd_root);
        b.extend_from_slice(&self.wd_count.to_le_bytes());
        b.extend_from_slice(&self.inbox_count.to_le_bytes());
        b.extend_from_slice(&self.to_midnight.to_le_bytes());
        h("tesseract/l2/state", &[&b])
    }
}

/// What a batch says happened. Signed records are the exact bytes signed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Record {
    /// Consume the next inbox message.
    Inbox,
    Transfer {
        from: u32,
        to: u32,
        amount: u64,
    },
    /// Open a new account for `key` with `amount` from the sender, so a
    /// newcomer needs nothing on either chain.
    Open {
        from: u32,
        key: Hash,
        amount: u64,
    },
    Withdraw {
        from: u32,
        chain: u8,
        dest: Hash,
        amount: u64,
    },
    /// Replace the sender's key.
    Rotate {
        from: u32,
        key: Hash,
    },
}

impl Record {
    pub fn encode(&self) -> Vec<u8> {
        let mut b = Vec::new();
        match self {
            Record::Inbox => b.push(0),
            Record::Transfer { from, to, amount } => {
                b.push(1);
                b.extend_from_slice(&from.to_le_bytes());
                b.extend_from_slice(&to.to_le_bytes());
                b.extend_from_slice(&amount.to_le_bytes());
            }
            Record::Open { from, key, amount } => {
                b.push(2);
                b.extend_from_slice(&from.to_le_bytes());
                b.extend_from_slice(key);
                b.extend_from_slice(&amount.to_le_bytes());
            }
            Record::Withdraw {
                from,
                chain,
                dest,
                amount,
            } => {
                b.push(3);
                b.extend_from_slice(&from.to_le_bytes());
                b.push(*chain);
                b.extend_from_slice(dest);
                b.extend_from_slice(&amount.to_le_bytes());
            }
            Record::Rotate { from, key } => {
                b.push(4);
                b.extend_from_slice(&from.to_le_bytes());
                b.extend_from_slice(key);
            }
        }
        b
    }

    /// Total: any bytes that are not exactly one record are `None`.
    pub fn decode(b: &[u8]) -> Option<Record> {
        let u4 = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let u8_ = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
        let h32 = |i: usize| -> Hash { b[i..i + 32].try_into().unwrap() };
        Some(match (b.first()?, b.len()) {
            (0, 1) => Record::Inbox,
            (1, 17) => Record::Transfer {
                from: u4(1),
                to: u4(5),
                amount: u8_(9),
            },
            (2, 45) => Record::Open {
                from: u4(1),
                key: h32(5),
                amount: u8_(37),
            },
            (3, 46) => Record::Withdraw {
                from: u4(1),
                chain: b[5],
                dest: h32(6),
                amount: u8_(38),
            },
            (4, 37) => Record::Rotate {
                from: u4(1),
                key: h32(5),
            },
            _ => return None,
        })
    }

    pub fn sender(&self) -> Option<u32> {
        match self {
            Record::Inbox => None,
            Record::Transfer { from, .. }
            | Record::Open { from, .. }
            | Record::Withdraw { from, .. }
            | Record::Rotate { from, .. } => Some(*from),
        }
    }
}

/// Inbox message `0 || key || amount`: a deposit, or a return from Midnight,
/// that opens an account.
pub fn deposit_msg(key: &Hash, amount: u64) -> Vec<u8> {
    let mut b = vec![0];
    b.extend_from_slice(key);
    b.extend_from_slice(&amount.to_le_bytes());
    b
}

/// Inbox message `1 || signature || record`: a transaction its sender posts
/// on Cardano because the sequencer will not take it.
pub fn forced_msg(sig: &[u8], record: &[u8]) -> Vec<u8> {
    [&[1], sig, record].concat()
}

/// What the settlement contract fixes for a batch.
#[derive(Clone, Debug)]
pub struct Context {
    /// Names the rollup in every signature: the settlement token's policy.
    pub rollup: Vec<u8>,
    pub batch: u64,
    /// The inbox when the batch was committed.
    pub inbox_root: Hash,
    pub inbox_len: u64,
}

/// Openings for one step. A step reads only the fields it needs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Witness {
    pub msg: Vec<u8>,
    pub msg_path: Vec<Hash>,
    /// The sender, in the step's pre-state.
    pub from: Account,
    pub from_path: Vec<Hash>,
    /// The second leaf touched: the receiver after the sender's update, or
    /// the free account or withdrawal slot being filled.
    pub to: Account,
    pub to_path: Vec<Hash>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Valid(State),
    Invalid,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadWitness;

use Outcome::{Invalid, Valid};

/// Replace the leaf at `index`: `path` must open `old` under `root`.
fn update(
    root: &Hash,
    index: u64,
    path: &[Hash],
    old: &Hash,
    new: &Hash,
) -> Result<Hash, BadWitness> {
    if smt::fold(old, index, path, TREE_DEPTH).as_ref() != Some(root) {
        return Err(BadWitness);
    }
    smt::fold(new, index, path, TREE_DEPTH).ok_or(BadWitness)
}

/// Run one posted record from `pre`.
pub fn step(pre: &State, ctx: &Context, record: &[u8], w: &Witness) -> Result<Outcome, BadWitness> {
    match Record::decode(record) {
        None => Ok(Invalid),
        Some(Record::Inbox) => consume_inbox(pre, ctx, w),
        Some(r) => signed(pre, ctx, &r, w, false),
    }
}

fn consume_inbox(pre: &State, ctx: &Context, w: &Witness) -> Result<Outcome, BadWitness> {
    let i = pre.inbox_count;
    if i >= ctx.inbox_len {
        return Ok(Invalid);
    }
    if smt::fold(&inbox_leaf(&w.msg), i, &w.msg_path, TREE_DEPTH) != Some(ctx.inbox_root) {
        return Err(BadWitness);
    }
    let after = |s: State| {
        Ok(Valid(State {
            inbox_count: i + 1,
            ..s
        }))
    };
    if w.msg.first() == Some(&0) {
        // The contract only ever appends well-formed deposits.
        let key: Hash = w.msg[1..33].try_into().unwrap();
        let amount = u64::from_le_bytes(w.msg[33..41].try_into().unwrap());
        return after(open_account(pre, &w.to_path, key, amount)?);
    }
    // A forced transaction: the same rules as any other, except the quota,
    // and a failure is a no-op instead of fraud, since its sender and not
    // the sequencer put it here.
    let (sig, record) = w.msg[1..].split_at(SIG_LEN);
    let r = match Record::decode(record) {
        None | Some(Record::Inbox) => return after(pre.clone()),
        Some(r) => r,
    };
    if !signature_ok(pre, ctx, &r, w, sig)? {
        return after(pre.clone());
    }
    match signed(pre, ctx, &r, w, true)? {
        Valid(s) => after(s),
        Invalid => after(pre.clone()),
    }
}

/// Does `sig` authorise `r` from its sender's account in `pre`?
pub fn signature_ok(
    pre: &State,
    ctx: &Context,
    r: &Record,
    w: &Witness,
    sig: &[u8],
) -> Result<bool, BadWitness> {
    let Some(from) = r.sender() else {
        return Ok(false);
    };
    let from = from as u64;
    if from >= pre.account_count {
        return Ok(false);
    }
    if smt::fold(&w.from.leaf(), from, &w.from_path, TREE_DEPTH) != Some(pre.accounts_root) {
        return Err(BadWitness);
    }
    let a = &w.from;
    Ok(key::verify(
        &a.key,
        &ctx.rollup,
        from,
        a.nonce,
        a.position(),
        &r.encode(),
        sig,
    ))
}

fn open_account(pre: &State, path: &[Hash], key: Hash, amount: u64) -> Result<State, BadWitness> {
    Ok(State {
        accounts_root: update(
            &pre.accounts_root,
            pre.account_count,
            path,
            &empty_leaf(),
            &Account::open(key, amount).leaf(),
        )?,
        account_count: pre.account_count + 1,
        ..pre.clone()
    })
}

/// The sender's account after it sends `r`, or `None` if it may not.
pub fn debit(a: &Account, ctx: &Context, r: &Record, forced: bool) -> Option<Account> {
    let used = if a.window == ctx.batch { a.used } else { 0 };
    if !forced && used >= QUOTA {
        return None;
    }
    let sent = Account {
        nonce: a.nonce + 1,
        window: ctx.batch,
        used: used + 1,
        ..a.clone()
    };
    let last = KEY_SLOTS - 1;
    let amount = match r {
        Record::Inbox => return None,
        Record::Rotate { key, .. } => {
            // Restarting the same key's positions would reuse one-time keys.
            if a.position() > last || *key == a.key {
                return None;
            }
            return Some(Account {
                key: *key,
                key_start: sent.nonce,
                ..sent
            });
        }
        Record::Transfer { amount, .. }
        | Record::Open { amount, .. }
        | Record::Withdraw { amount, .. } => *amount,
    };
    // The last one-time key may only install a new key, so an account can
    // never run out of keys with funds in it.
    if a.position() >= last || amount == 0 || amount > a.balance {
        return None;
    }
    Some(Account {
        balance: a.balance - amount,
        ..sent
    })
}

/// A signed record's effect. Its signature is not looked at here: a batch
/// carries none, and a watcher demands it with a challenge.
fn signed(
    pre: &State,
    ctx: &Context,
    r: &Record,
    w: &Witness,
    forced: bool,
) -> Result<Outcome, BadWitness> {
    let Some(from) = r.sender().map(u64::from) else {
        return Ok(Invalid);
    };
    if from >= pre.account_count {
        return Ok(Invalid);
    }
    // Open the sender before judging anything that depends on it.
    if smt::fold(&w.from.leaf(), from, &w.from_path, TREE_DEPTH) != Some(pre.accounts_root) {
        return Err(BadWitness);
    }
    let Some(b) = debit(&w.from, ctx, r, forced) else {
        return Ok(Invalid);
    };
    let mid = State {
        accounts_root: smt::fold(&b.leaf(), from, &w.from_path, TREE_DEPTH).ok_or(BadWitness)?,
        ..pre.clone()
    };
    match r {
        Record::Inbox | Record::Rotate { .. } => Ok(Valid(mid)),
        Record::Transfer { to, amount, .. } => {
            let to = *to as u64;
            if to >= pre.account_count {
                return Ok(Invalid);
            }
            let old = w.to.leaf();
            if smt::fold(&old, to, &w.to_path, TREE_DEPTH) != Some(mid.accounts_root) {
                return Err(BadWitness);
            }
            let Some(balance) = w.to.balance.checked_add(*amount) else {
                return Ok(Invalid);
            };
            let new = Account {
                balance,
                ..w.to.clone()
            };
            Ok(Valid(State {
                accounts_root: smt::fold(&new.leaf(), to, &w.to_path, TREE_DEPTH)
                    .ok_or(BadWitness)?,
                ..mid
            }))
        }
        Record::Open { key, amount, .. } => {
            if *amount < MIN_AMOUNT || pre.account_count >= HALF_TREE {
                return Ok(Invalid);
            }
            open_account(&mid, &w.to_path, *key, *amount).map(Valid)
        }
        Record::Withdraw {
            chain,
            dest,
            amount,
            ..
        } => {
            let dest_ok = match *chain {
                // A payment key hash is 28 bytes; the rest must be zero.
                CHAIN_CARDANO => dest[28..] == [0; 4],
                CHAIN_MIDNIGHT => true,
                _ => false,
            };
            if !dest_ok || *amount < MIN_AMOUNT || pre.wd_count >> TREE_DEPTH != 0 {
                return Ok(Invalid);
            }
            let crossing = if *chain == CHAIN_MIDNIGHT { *amount } else { 0 };
            let Some(to_midnight) = pre.to_midnight.checked_add(crossing) else {
                return Ok(Invalid);
            };
            Ok(Valid(State {
                wd_root: update(
                    &pre.wd_root,
                    pre.wd_count,
                    &w.to_path,
                    &empty_leaf(),
                    &withdrawal_leaf(pre.wd_count, *chain, dest, *amount),
                )?,
                wd_count: pre.wd_count + 1,
                to_midnight,
                ..mid
            }))
        }
    }
}
