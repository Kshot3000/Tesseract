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
/// Most records in one step. Each step carries one 32-byte root, so more
/// records make a batch smaller and a fraud proof larger: a proof re-runs
/// the whole step, and has to fit in one Cardano transaction.
pub const GROUP: usize = 6;
/// Longest record: a key or address, and an amount at full width.
pub const MAX_RECORD: usize = 44;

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

/// Amounts are written without their leading zero bytes.
fn put_amount(b: &mut Vec<u8>, amount: u64) {
    let width = 8 - amount.leading_zeros() as usize / 8;
    b[0] |= (width as u8) << 3;
    b.extend_from_slice(&amount.to_le_bytes()[..width]);
}

impl Record {
    /// The first byte is the kind, plus 8 times the width of the amount.
    pub fn encode(&self) -> Vec<u8> {
        let kind = match self {
            Record::Inbox => 0,
            Record::Transfer { .. } => 1,
            Record::Open { .. } => 2,
            Record::Withdraw { chain, .. } if *chain == CHAIN_CARDANO => 3,
            Record::Withdraw { .. } => 4,
            Record::Rotate { .. } => 5,
        };
        let mut b = vec![kind];
        let account = |b: &mut Vec<u8>, i: u32| {
            assert!(i >> 24 == 0, "no such account can exist");
            b.extend_from_slice(&i.to_le_bytes()[..3]);
        };
        if let Some(from) = self.sender() {
            account(&mut b, from);
        }
        match self {
            Record::Inbox => {}
            Record::Transfer { to, amount, .. } => {
                account(&mut b, *to);
                put_amount(&mut b, *amount);
            }
            Record::Open { key, amount, .. } => {
                b.extend_from_slice(key);
                put_amount(&mut b, *amount);
            }
            Record::Withdraw {
                chain,
                dest,
                amount,
                ..
            } => {
                match *chain {
                    // A payment key hash is 28 bytes.
                    CHAIN_CARDANO => {
                        assert_eq!(dest[28..], [0; 4]);
                        b.extend_from_slice(&dest[..28]);
                    }
                    CHAIN_MIDNIGHT => b.extend_from_slice(dest),
                    _ => panic!("no such chain"),
                }
                put_amount(&mut b, *amount);
            }
            Record::Rotate { key, .. } => b.extend_from_slice(key),
        }
        b
    }

    /// The record `b` starts with, and its size.
    pub fn parse(b: &[u8]) -> Option<(Record, usize)> {
        let (kind, width) = (b.first()? & 7, (b[0] >> 3) as usize);
        let fixed = match (kind, width) {
            (0, 0) => return Some((Record::Inbox, 1)),
            (1, _) => 7,
            (2 | 4, _) | (5, 0) => 36,
            (3, _) => 32,
            _ => return None,
        };
        let size = fixed + width;
        if width > 8 || b.len() < size {
            return None;
        }
        let account = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], 0]);
        let from = account(1);
        let mut amount = [0; 8];
        amount[..width].copy_from_slice(&b[fixed..size]);
        let amount = u64::from_le_bytes(amount);
        let mut hash = [0; 32];
        if kind != 1 {
            hash[..fixed - 4].copy_from_slice(&b[4..fixed]);
        }
        let r = match kind {
            1 => Record::Transfer {
                from,
                to: account(4),
                amount,
            },
            2 => Record::Open {
                from,
                key: hash,
                amount,
            },
            5 => Record::Rotate { from, key: hash },
            _ => Record::Withdraw {
                from,
                chain: kind - 3,
                dest: hash,
                amount,
            },
        };
        Some((r, size))
    }

    /// `None` for any bytes that are not exactly one record.
    pub fn decode(b: &[u8]) -> Option<Record> {
        Record::parse(b)
            .filter(|(_, n)| *n == b.len())
            .map(|(r, _)| r)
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

/// Run one posted step from `pre`: an inbox message, or up to `GROUP` signed
/// records whose senders all had an account in `pre`. (`signed_by` relies on
/// that.) There is one witness per record.
pub fn step(
    pre: &State,
    ctx: &Context,
    records: &[u8],
    ws: &[Witness],
) -> Result<Outcome, BadWitness> {
    if Record::decode(records) == Some(Record::Inbox) {
        return consume_inbox(pre, ctx, ws.first().ok_or(BadWitness)?);
    }
    let (mut s, mut rest, mut ws) = (pre.clone(), records, ws.iter());
    for _ in 0..GROUP {
        let Some((r, size)) = Record::parse(rest) else {
            return Ok(Invalid);
        };
        if r.sender().is_none_or(|i| i as u64 >= pre.account_count) {
            return Ok(Invalid);
        }
        match signed(&s, ctx, &r, ws.next().ok_or(BadWitness)?, false)? {
            Invalid => return Ok(Invalid),
            Valid(next) => s = next,
        }
        rest = &rest[size..];
        if rest.is_empty() {
            return Ok(Valid(s));
        }
    }
    Ok(Invalid)
}

/// Run one record alone.
pub fn run(pre: &State, ctx: &Context, record: &[u8], w: &Witness) -> Result<Outcome, BadWitness> {
    step(pre, ctx, record, std::slice::from_ref(w))
}

/// Is record `i` of a step that starts in `pre` one its sender signed, or one
/// that needs no signature? `w` opens the sender in `pre`. Only the sender's
/// own records change its key and nonce, so the ones before `i` tell the rest.
pub fn signed_by(
    pre: &State,
    ctx: &Context,
    records: &[u8],
    i: u64,
    w: &Witness,
    sig: &[u8],
) -> Result<bool, BadWitness> {
    let (mut rest, mut before) = (records, vec![]);
    let (r, bytes) = loop {
        let (r, size) = match Record::parse(rest) {
            None => return Ok(false),
            // Cardano's own record.
            Some((Record::Inbox, _)) => return Ok(true),
            Some(x) => x,
        };
        if before.len() as u64 == i {
            break (r, &rest[..size]);
        }
        before.push(r);
        rest = &rest[size..];
        if rest.is_empty() {
            return Ok(true); // there is no record `i`
        }
    };
    let Some(from) = open_sender(pre, &r, w)? else {
        return Ok(false);
    };
    let mut a = w.from.clone();
    for b in before.iter().filter(|b| b.sender() == r.sender()) {
        a.nonce += 1;
        if let Record::Rotate { key, .. } = b {
            (a.key, a.key_start) = (*key, a.nonce);
        }
    }
    Ok(verify(&a, from, ctx, bytes, sig))
}

/// The sender's index once `w` opens its account, or `None` if it has none.
fn open_sender(pre: &State, r: &Record, w: &Witness) -> Result<Option<u64>, BadWitness> {
    let Some(from) = r.sender().map(u64::from) else {
        return Ok(None);
    };
    if from >= pre.account_count {
        return Ok(None);
    }
    if smt::fold(&w.from.leaf(), from, &w.from_path, TREE_DEPTH) != Some(pre.accounts_root) {
        return Err(BadWitness);
    }
    Ok(Some(from))
}

fn verify(a: &Account, from: u64, ctx: &Context, record: &[u8], sig: &[u8]) -> bool {
    key::verify(
        &a.key,
        &ctx.rollup,
        from,
        a.nonce,
        a.position(),
        record,
        sig,
    )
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
    let ok = open_sender(pre, &r, w)?.is_some_and(|from| verify(&w.from, from, ctx, record, sig));
    if !ok {
        return after(pre.clone());
    }
    match signed(pre, ctx, &r, w, true)? {
        Valid(s) => after(s),
        Invalid => after(pre.clone()),
    }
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
    // Open the sender before judging anything that depends on it.
    let Some(from) = open_sender(pre, r, w)? else {
        return Ok(Invalid);
    };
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
            if *amount < MIN_AMOUNT || pre.wd_count >> TREE_DEPTH != 0 {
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
