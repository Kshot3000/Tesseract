//! The full layer 2 state, kept by a sequencer or a watcher.
//!
//! It never re-implements a rule: it builds the witness for a record, runs
//! [`state::step`] and mirrors the result into its trees.

use crate::hash::Hash;
use crate::key::SIG_LEN;
use crate::smt::Smt;
use crate::state::{
    self, inbox_leaf, withdrawal_leaf, Account, BadWitness, Context, Outcome, Record, State,
    Witness, GROUP, TREE_DEPTH,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Withdrawal {
    pub index: u64,
    pub chain: u8,
    pub dest: Hash,
    pub amount: u64,
}

impl Withdrawal {
    pub fn leaf(&self) -> Hash {
        withdrawal_leaf(self.index, self.chain, &self.dest, self.amount)
    }
}

/// The inbox as anyone can rebuild it from Cardano.
#[derive(Clone)]
pub struct Inbox {
    pub msgs: Vec<Vec<u8>>,
    pub tree: Smt,
}

impl Default for Inbox {
    fn default() -> Self {
        Inbox {
            msgs: Vec::new(),
            tree: Smt::new(TREE_DEPTH),
        }
    }
}

impl Inbox {
    pub fn push(&mut self, msg: Vec<u8>) {
        self.tree.set(self.msgs.len() as u64, inbox_leaf(&msg));
        self.msgs.push(msg);
    }

    /// The inbox after its first `len` messages.
    pub fn truncated(&self, len: u64) -> Inbox {
        let mut i = Inbox::default();
        for m in &self.msgs[..len as usize] {
            i.push(m.clone());
        }
        i
    }
}

#[derive(Clone)]
pub struct Ledger {
    pub state: State,
    pub accounts: Vec<Account>,
    accounts_tree: Smt,
    pub withdrawals: Vec<Withdrawal>,
    wd_tree: Smt,
}

impl Default for Ledger {
    fn default() -> Self {
        Ledger {
            state: State::genesis(),
            accounts: Vec::new(),
            accounts_tree: Smt::new(TREE_DEPTH),
            withdrawals: Vec::new(),
            wd_tree: Smt::new(TREE_DEPTH),
        }
    }
}

impl Ledger {
    pub fn withdrawal_path(&self, index: u64) -> Vec<Hash> {
        self.wd_tree.path(index)
    }

    /// The openings `record` needs from the current state.
    pub fn witness(&self, ctx: &Context, record: &[u8], inbox: &Inbox) -> Witness {
        let mut w = Witness::default();
        let mut forced = false;
        let mut signed = Record::decode(record);
        if signed == Some(Record::Inbox) {
            let i = self.state.inbox_count;
            if i >= ctx.inbox_len {
                return w;
            }
            w.msg = inbox.msgs[i as usize].clone();
            w.msg_path = inbox.tree.path(i);
            if w.msg[0] == 0 {
                w.to_path = self.accounts_tree.path(self.state.account_count);
                return w;
            }
            forced = true;
            signed = Record::decode(&w.msg[1 + SIG_LEN..]);
        }
        let Some((r, from)) = signed.and_then(|r| r.sender().map(|f| (r, f as u64))) else {
            return w;
        };
        if from >= self.state.account_count {
            return w;
        }
        w.from = self.accounts[from as usize].clone();
        w.from_path = self.accounts_tree.path(from);
        let Some(sender) = state::debit(&w.from, ctx, &r, forced) else {
            return w;
        };
        let after = self.accounts_tree.with_leaf(from, sender.leaf());
        match r {
            Record::Transfer { to, .. } if (to as u64) < self.state.account_count => {
                let to = to as u64;
                w.to = if to == from {
                    sender
                } else {
                    self.accounts[to as usize].clone()
                };
                w.to_path = after.path(to);
            }
            Record::Open { .. } if self.state.account_count >> TREE_DEPTH == 0 => {
                w.to_path = after.path(self.state.account_count);
            }
            Record::Withdraw { .. } if self.state.wd_count >> TREE_DEPTH == 0 => {
                w.to_path = self.wd_tree.path(self.state.wd_count);
            }
            _ => {}
        }
        w
    }

    /// Run a whole step, and give the witnesses that prove what it does. An
    /// invalid one leaves the ledger at the record that is not allowed.
    pub fn apply_step(
        &mut self,
        ctx: &Context,
        records: &[u8],
        inbox: &Inbox,
    ) -> (Outcome, Vec<Witness>) {
        let pre = self.state.clone();
        let (mut ws, mut rest) = (vec![], records);
        while let (Some((_, size)), true) = (Record::parse(rest), ws.len() < GROUP) {
            ws.push(self.witness(ctx, &rest[..size], inbox));
            if self.apply(ctx, &rest[..size], inbox) == Outcome::Invalid {
                break;
            }
            rest = &rest[size..];
        }
        let out = state::step(&pre, ctx, records, &ws)
            .unwrap_or_else(|BadWitness| panic!("the ledger built a witness that does not open"));
        if let Outcome::Valid(s) = &out {
            assert_eq!(*s, self.state);
        }
        (out, ws)
    }

    /// Run one record. An invalid one leaves the ledger as it was.
    pub fn apply(&mut self, ctx: &Context, record: &[u8], inbox: &Inbox) -> Outcome {
        let w = self.witness(ctx, record, inbox);
        let out = state::run(&self.state, ctx, record, &w)
            .unwrap_or_else(|BadWitness| panic!("the ledger built a witness that does not open"));
        let Outcome::Valid(next) = &out else {
            return out;
        };
        self.mirror(ctx, record, &w, next);
        assert_eq!(self.accounts_tree.root(), next.accounts_root);
        assert_eq!(self.wd_tree.root(), next.wd_root);
        self.state = next.clone();
        out
    }

    fn mirror(&mut self, ctx: &Context, record: &[u8], w: &Witness, next: &State) {
        if next.accounts_root == self.state.accounts_root {
            return; // a forced transaction that did nothing
        }
        let mut r = Record::decode(record).expect("a valid record decodes");
        let mut forced = false;
        if r == Record::Inbox {
            if w.msg[0] == 0 {
                let amount = u64::from_le_bytes(w.msg[33..41].try_into().unwrap());
                self.push_account(Account::open(w.msg[1..33].try_into().unwrap(), amount));
                return;
            }
            forced = true;
            r = Record::decode(&w.msg[1 + SIG_LEN..]).expect("it had an effect");
        }
        let from = r.sender().expect("signed record") as u64;
        let sender = state::debit(&w.from, ctx, &r, forced).expect("it was valid");
        self.set_account(from, sender);
        match r {
            Record::Transfer { to, amount, .. } => {
                let mut a = self.accounts[to as usize].clone();
                a.balance += amount;
                self.set_account(to as u64, a);
            }
            Record::Open { key, amount, .. } => self.push_account(Account::open(key, amount)),
            Record::Withdraw {
                chain,
                dest,
                amount,
                ..
            } => {
                let x = Withdrawal {
                    index: self.state.wd_count,
                    chain,
                    dest,
                    amount,
                };
                self.wd_tree.set(x.index, x.leaf());
                self.withdrawals.push(x);
            }
            Record::Inbox | Record::Rotate { .. } => {}
        }
    }

    fn set_account(&mut self, i: u64, a: Account) {
        self.accounts_tree.set(i, a.leaf());
        self.accounts[i as usize] = a;
    }

    fn push_account(&mut self, a: Account) {
        self.accounts_tree.set(self.accounts.len() as u64, a.leaf());
        self.accounts.push(a);
    }
}
