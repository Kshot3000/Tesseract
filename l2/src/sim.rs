//! A rollup in one process: the contract model, the inbox, a sequencer and
//! users, for the tests, the demo and the vector generator.

use std::collections::VecDeque;
use std::sync::{LazyLock, Mutex};

use crate::defaults;
use crate::hash::{h, Hash};
use crate::key::AttestorKey;
use crate::ledger::{Inbox, Ledger};
use crate::mldsa::{self, AccountKey};
use crate::settlement::{
    claimed_leaf, fraud_place, Action, Batches, Env, Funds, Notice, Params, Rejected, Settlement,
    StepOpening,
};
use crate::smt::Smt;
use crate::state::{
    deposit_msg, forced_msg, needs, Context, Needs, Record, State, CHAIN_CARDANO, TREE_DEPTH,
};
use crate::watcher::{self, Built, Fault};

pub const SEQUENCER: [u8; 28] = [0x5e; 28];
pub const MINUTE: u64 = 60_000;

/// The script hash of the simulated rollup.
pub const ROLLUP: [u8; 28] = [0xa1; 28];

/// The attestors, with keys for as many returns as a simulation makes.
static ATTESTORS: LazyLock<Mutex<[AttestorKey; 3]>> = LazyLock::new(|| {
    Mutex::new([0u8, 1, 2].map(|i| {
        let secret = h("tesseract/l2/demo-attestor", &[&[i]]);
        AttestorKey::partial(&secret, &ROLLUP, defaults::ATTESTOR_DEPTH, 256)
    }))
});

pub fn params() -> Params {
    Params {
        sequencer: SEQUENCER,
        attestors: ATTESTORS.lock().unwrap().each_ref().map(|a| a.commitment()),
        quorum: defaults::QUORUM,
        window: defaults::WINDOW,
        response: defaults::RESPONSE,
        stale: defaults::STALE,
        bond: defaults::BOND,
        demand: defaults::DEMAND,
        notice: defaults::NOTICE,
    }
}

pub struct User {
    pub key: AccountKey,
    pub index: u32,
}

impl User {
    pub fn new(name: &str, index: u32) -> Self {
        User {
            key: AccountKey::from_seed(&h("tesseract/l2/demo-user", &[name.as_bytes()])),
            index,
        }
    }

    /// Sign `r` as this account's next transaction in `ledger`.
    pub fn sign(&self, rollup: &[u8], ledger: &Ledger, r: &Record) -> (Vec<u8>, Vec<u8>) {
        let t = self.force(rollup, ledger, r);
        (r.encode(), t.sig)
    }

    /// The same, to go through Cardano.
    pub fn force(&self, rollup: &[u8], ledger: &Ledger, r: &Record) -> Forced {
        let nonce = ledger.accounts[self.index as usize].nonce;
        Forced::new(&self.key, rollup, nonce, &r.encode())
    }
}

/// A transaction to post on Cardano, and what its signature is over.
#[derive(Clone, Debug)]
pub struct Forced {
    pub msg: Vec<u8>,
    pub digest: Hash,
    pub sig: Vec<u8>,
}

impl Forced {
    pub fn new(key: &AccountKey, rollup: &[u8], nonce: u64, record: &[u8]) -> Self {
        let digest = mldsa::digest(rollup, nonce, record);
        Forced {
            msg: forced_msg(&key.commitment(), nonce, record),
            sig: key.sign(&digest),
            digest,
        }
    }
}

pub struct Rollup {
    pub id: Vec<u8>,
    pub now: u64,
    pub l1: Settlement,
    pub batches: Batches,
    /// Lovelace in the contract.
    pub locked: u64,
    /// The part of it that penalties left there for good.
    pub forfeited: u64,
    /// What the last action moved.
    pub moved: Funds,
    pub inbox: Inbox,
    pub claimed: Smt,
    /// The sequencer's state: after every pending batch.
    pub ledger: Ledger,
    /// The state after the last finalised batch.
    pub final_ledger: Ledger,
    /// Data and signatures of the pending batches, oldest first.
    pub posted: VecDeque<Built>,
    /// Names of the notice and signature tokens minted.
    pub tokens: Vec<Hash>,
}

/// Empty, with the sequencer's bond in place.
impl Default for Rollup {
    fn default() -> Self {
        let now = 1_800_000_000_000;
        let mut l1 = Settlement::genesis(params(), now);
        l1.bond = l1.params.bond;
        Rollup {
            id: ROLLUP.to_vec(),
            now,
            locked: l1.bond,
            forfeited: 0,
            moved: Funds::None,
            l1,
            batches: Batches::default(),
            inbox: Inbox::default(),
            claimed: Smt::new(TREE_DEPTH),
            ledger: Ledger::default(),
            final_ledger: Ledger::default(),
            posted: VecDeque::new(),
            tokens: vec![],
        }
    }
}

impl Rollup {
    pub fn env(&self) -> Env {
        Env {
            rollup: self.id.clone(),
            from: self.now,
            to: self.now + MINUTE,
            signers: vec![SEQUENCER],
            shown: self.tokens.clone(),
        }
    }

    /// Mint the token that says who signed `digest`, if `sig` does, and show it
    /// in `env`.
    fn prove(&mut self, env: &mut Env, digest: &Hash, sig: &[u8]) {
        if let Some(key) = mldsa::signer(digest, sig) {
            let fact = mldsa::fact(&key, digest);
            self.tokens.push(fact);
            env.shown.push(fact);
        }
    }

    /// Mint `owner`'s notice about `place` in pending batch `n`. Also what
    /// its policy is told, `Notice::hash`.
    pub fn notice_as(
        &mut self,
        env: &Env,
        owner: [u8; 28],
        (n, place): (u64, u64),
        salt: Hash,
    ) -> Result<(Notice, Hash), Rejected> {
        let b = &self.batches.live[self.batches.find(n)?];
        let hash = Notice::hash(&owner, &b.steps_root, place, &salt);
        self.tokens.push(Notice::token(env.to, &hash));
        self.now += MINUTE;
        let at = env.to;
        Ok((Notice { owner, at, salt }, hash))
    }

    /// The same, and wait until it counts.
    pub fn notice(&mut self, owner: [u8; 28], at: (u64, u64)) -> Notice {
        let salt = h("tesseract/l2/demo-salt", &[&self.now.to_le_bytes()]);
        let given = self.notice_as(&self.env(), owner, at, salt);
        self.now += self.l1.params.notice;
        given.expect("it is pending").0
    }

    /// Submit an action to the contract as the sequencer.
    pub fn submit(&mut self, a: &Action) -> Result<Funds, Rejected> {
        let env = self.env();
        self.submit_as(&env, a)
    }

    pub fn submit_as(&mut self, env: &Env, a: &Action) -> Result<Funds, Rejected> {
        let (next, funds) = self.l1.apply(env, a)?;
        let before = self.held();
        match &funds {
            Funds::None => {}
            Funds::In(x) => self.locked += x,
            Funds::Out { amount, .. } => {
                self.locked = self
                    .locked
                    .checked_sub(*amount)
                    .expect("the contract never pays more than it holds")
            }
        }
        self.batches.follow(&self.l1, &next, env, a);
        self.l1 = next;
        if matches!(a, Action::Fraud { .. } | Action::Timeout { .. }) {
            self.posted.truncate(self.batches.live.len());
            let paid = match &funds {
                Funds::Out { amount, .. } => *amount,
                _ => 0,
            };
            self.forfeited += before - self.held() - paid;
        }
        self.now += MINUTE;
        self.moved = funds.clone();
        Ok(funds)
    }

    pub fn deposit_action(&self, key: Hash, amount: u64) -> Action {
        Action::Deposit {
            key,
            amount,
            path: self.inbox.tree.path(self.inbox.msgs.len() as u64),
        }
    }

    pub fn deposit(&mut self, key: Hash, amount: u64) {
        self.deposit_as(&self.env(), key, amount).expect("deposit");
    }

    pub fn deposit_as(&mut self, env: &Env, key: Hash, amount: u64) -> Result<Action, Rejected> {
        let a = self.deposit_action(key, amount);
        self.submit_as(env, &a)?;
        self.inbox.push(deposit_msg(&key, amount));
        Ok(a)
    }

    /// The next return from Midnight, signed by the attestors in `who`.
    pub fn return_action(&self, key: Hash, amount: u64, who: &[u8]) -> Action {
        let mut attestors = ATTESTORS.lock().unwrap();
        let sigs = (0..)
            .zip(attestors.iter_mut())
            .map(|(i, a)| {
                if who.contains(&i) {
                    a.forget();
                    a.sign(self.l1.returns, &key, amount).expect("a live key")
                } else {
                    vec![]
                }
            })
            .collect();
        self.return_with(key, amount, sigs)
    }

    pub fn return_with(&self, key: Hash, amount: u64, sigs: Vec<Vec<u8>>) -> Action {
        Action::Return {
            key,
            amount,
            path: self.inbox.tree.path(self.inbox.msgs.len() as u64),
            sigs,
        }
    }

    pub fn return_as(&mut self, env: &Env, a: &Action) -> Result<(), Rejected> {
        let Action::Return { key, amount, .. } = a else {
            panic!("not a return");
        };
        self.submit_as(env, a)?;
        self.inbox.push(deposit_msg(key, *amount));
        Ok(())
    }

    pub fn force_action(&self, t: &Forced) -> Action {
        Action::Force {
            msg: t.msg.clone(),
            path: self.inbox.tree.path(self.inbox.msgs.len() as u64),
        }
    }

    pub fn force(&mut self, t: &Forced) {
        self.force_as(&self.env(), t).expect("force");
    }

    /// Prove the signature, then force the transaction.
    pub fn force_as(&mut self, env: &Env, t: &Forced) -> Result<Action, Rejected> {
        let mut env = env.clone();
        self.prove(&mut env, &t.digest, &t.sig);
        let a = self.force_action(t);
        self.submit_as(&env, &a)?;
        self.inbox.push(t.msg.clone());
        Ok(a)
    }

    /// Context of the next batch.
    pub fn next_context(&self) -> Context {
        Context {
            rollup: self.id.clone(),
            batch: self.l1.tip.number + 1,
            inbox_root: self.l1.inbox_root,
            inbox_len: self.l1.inbox_len,
        }
    }

    /// Consume the whole inbox, then `records`.
    pub fn build(&mut self, records: &[(Vec<u8>, Vec<u8>)]) -> Built {
        let waiting = self.l1.inbox_len - self.ledger.state.inbox_count;
        let mut all = vec![(Record::Inbox.encode(), vec![]); waiting as usize];
        all.extend_from_slice(records);
        let ctx = self.next_context();
        watcher::build(&mut self.ledger, &ctx, &self.inbox, &all)
    }

    pub fn commit(&mut self, records: &[(Vec<u8>, Vec<u8>)]) -> usize {
        let (_, dropped) = self.commit_as(&self.env(), records).expect("commit");
        dropped
    }

    /// The commit, and how many records it left out.
    pub fn commit_as(
        &mut self,
        env: &Env,
        records: &[(Vec<u8>, Vec<u8>)],
    ) -> Result<(Action, usize), Rejected> {
        let b = self.build(records);
        let dropped = b.dropped;
        let a = self.post_as(env, b, self.ledger.state.clone())?;
        Ok((a, dropped))
    }

    /// The commit of `entries`, checked by nobody.
    pub fn commit_action(&self, entries: &[Vec<u8>], post: &State) -> Action {
        self.batches
            .commit(&self.l1, entries.to_vec(), post.clone())
    }

    pub fn post_as(&mut self, env: &Env, b: Built, post: State) -> Result<Action, Rejected> {
        let a = self.commit_action(&b.entries, &post);
        self.submit_as(env, &a)?;
        self.posted.push_back(b);
        Ok(a)
    }

    /// The first wrong step of the pending batches, and its batch.
    pub fn fault(&self) -> Option<(u64, Fault)> {
        let mut l = self.final_ledger.clone();
        for (b, d) in self.batches.live.iter().zip(&self.posted) {
            if let Err(f) = watcher::check(&mut l, &self.id, b, &d.entries, &self.inbox) {
                return Some((b.tip.number, f));
            }
        }
        None
    }

    /// A proof of it, which pays nobody.
    pub fn proof(&self) -> Option<Action> {
        let (n, f) = self.fault()?;
        Some(f.proof(&self.batches, n, None).expect("it is pending"))
    }

    /// The same for `owner`, who gives notice of it first and waits.
    pub fn noticed_proof(&mut self, owner: [u8; 28]) -> Option<Action> {
        let (n, f) = self.fault()?;
        let notice = self.notice(owner, (n, fraud_place(f.step)));
        Some(
            f.proof(&self.batches, n, Some(notice))
                .expect("it is pending"),
        )
    }

    /// Demand the signature of record `j` of step `i`.
    pub fn demand_as(
        &mut self,
        env: &Env,
        n: u64,
        at: (u64, u64),
        notice: Option<Notice>,
    ) -> Result<Action, Rejected> {
        let a = self.batches.demand(n, at, notice)?;
        self.submit_as(env, &a)?;
        Ok(a)
    }

    pub fn demand(&mut self, n: u64, at: (u64, u64)) -> Result<Action, Rejected> {
        self.demand_as(&self.env(), n, at, None)
    }

    /// The answer to that demand, and whose signature it has to show.
    pub fn answer_action(&self, n: u64, at: (u64, u64)) -> Result<(Action, Needs), Rejected> {
        let i = self.batches.find(n)?;
        let mut l = self.final_ledger.clone();
        for (b, d) in self.batches.live[..i].iter().zip(&self.posted) {
            watcher::check(&mut l, &self.id, b, &d.entries, &self.inbox)
                .map_err(|_| Rejected("an earlier batch is wrong"))?;
        }
        let batch = self.batches.open(n)?;
        let ctx = Settlement::context(&batch.batch, &self.id);
        let seen = self.inbox.truncated(ctx.inbox_len);
        let entries = &self.posted[i].entries;
        for e in &entries[..at.0 as usize] {
            l.apply_step(&ctx, &e[32..], &seen);
        }
        // Any record of its sender opens the sender's account.
        let mut rest = &entries[at.0 as usize][32..];
        for _ in 0..at.1 {
            rest = &rest[Record::parse(rest).map_or(rest.len(), |(_, n)| n)..];
        }
        let size = Record::parse(rest).map_or(0, |(_, n)| n);
        let witness = Box::new(l.witness(&ctx, &rest[..size], &seen));
        let needs = needs(
            &l.state,
            &ctx,
            &entries[at.0 as usize][32..],
            at.1,
            &witness,
        );
        let a = Action::Answer {
            batch,
            step: at.0,
            record: at.1,
            witness,
            open: Box::new(StepOpening::new(entries, at.0 as usize, l.state)),
            asked: self.batches.asked(n, at)?,
            path: self.batches.place(n, at)?,
        };
        Ok((a, needs.expect("a witness that opens")))
    }

    /// The signature that answer has to show, if it is of the sequencer's
    /// keeping, and what it is over.
    pub fn evidence(&self, n: u64, (i, j): (u64, u64)) -> Result<(Hash, Vec<u8>), Rejected> {
        let sigs = &self.posted[self.batches.find(n)?].sigs;
        let sig = sigs.get(i as usize).and_then(|s| s.get(j as usize));
        match (self.answer_action(n, (i, j))?.1, sig) {
            (Needs::Signature { digest, .. }, Some(sig)) => Ok((digest, sig.clone())),
            _ => Err(Rejected("no signature to show")),
        }
    }

    /// Prove the signature the sequencer kept, if one is needed, and answer.
    pub fn answer_as(&mut self, env: &Env, n: u64, at: (u64, u64)) -> Result<Action, Rejected> {
        let mut env = env.clone();
        if let Ok((digest, sig)) = self.evidence(n, at) {
            self.prove(&mut env, &digest, &sig);
        }
        let (a, _) = self.answer_action(n, at)?;
        self.submit_as(&env, &a)?;
        Ok(a)
    }

    /// Wait out the oldest batch's window and finalise it.
    pub fn finalize(&mut self) {
        self.now += self.l1.params.window + MINUTE;
        self.finalize_as(&self.env()).expect("finalise");
    }

    pub fn finalize_as(&mut self, env: &Env) -> Result<Action, Rejected> {
        let a = self.batches.finalize()?;
        let batch = self.batches.live[0].clone();
        self.submit_as(env, &a)?;
        let b = self.posted.pop_front().expect("a posted batch");
        watcher::check(
            &mut self.final_ledger,
            &self.id,
            &batch,
            &b.entries,
            &self.inbox,
        )
        .expect("a finalised batch is correct");
        Ok(a)
    }

    pub fn claim_action(&self, index: u64) -> Action {
        let w = &self.final_ledger.withdrawals[index as usize];
        Action::Claim {
            index,
            dest: w.dest,
            amount: w.amount,
            path: self.final_ledger.withdrawal_path(index),
            claimed_path: self.claimed.path(index),
        }
    }

    pub fn claim(&mut self, index: u64) -> Result<Funds, Rejected> {
        let env = self.env();
        self.claim_as(&env, index).map(|(_, f)| f)
    }

    pub fn claim_as(&mut self, env: &Env, index: u64) -> Result<(Action, Funds), Rejected> {
        let a = self.claim_action(index);
        let f = self.submit_as(env, &a)?;
        self.claimed.set(index, claimed_leaf());
        Ok((a, f))
    }

    /// Bonds, and what was paid for demands still open.
    pub fn held(&self) -> u64 {
        let p = &self.l1.params;
        let batches: u64 = self
            .batches
            .live
            .iter()
            .map(|b| {
                let bond = if b.by == p.sequencer { 0 } else { p.bond };
                bond + b.open_demands * p.demand
            })
            .sum();
        self.l1.bond + batches
    }

    /// All the contract must hold: what the layer 2 owes, bonds and demands,
    /// and penalties.
    pub fn due(&self) -> u64 {
        self.owed() + self.held() + self.forfeited
    }

    /// What the layer 2 owes: balances, withdrawals not yet paid on Cardano
    /// or not yet back from Midnight, and deposits not yet consumed.
    pub fn owed(&self) -> u64 {
        let balances: u64 = self.ledger.accounts.iter().map(|a| a.balance).sum();
        let withdrawals: u64 = self
            .ledger
            .withdrawals
            .iter()
            .filter(|w| w.chain != CHAIN_CARDANO || self.claimed.is_unset(w.index))
            .map(|w| w.amount)
            .sum();
        let waiting: u64 = self.inbox.msgs[self.ledger.state.inbox_count as usize..]
            .iter()
            .filter(|m| m[0] == 0)
            .map(|m| u64::from_le_bytes(m[33..41].try_into().unwrap()))
            .sum();
        balances + withdrawals + waiting - self.l1.returned
    }
}

/// A Cardano payment key hash as a withdrawal destination.
pub fn cardano_dest(key_hash: [u8; 28]) -> Hash {
    let mut d = [0; 32];
    d[..28].copy_from_slice(&key_hash);
    d
}
