//! The layer 2 side of a testnet run (`testnet/`): one command per line on
//! stdin, one JSON object per line on stdout. The driver turns each reply
//! into a Cardano transaction.
//!
//! State is only the list of commands, so a run is resumed by replaying the
//! ones whose transactions landed. Users are named; their keys come from the
//! name and a secret, both of which the driver supplies.
//!
//!     init <policy> <sequencer> <attestor> <attestor> <attestor> <quorum>
//!          <window> <response> <stale> <now> <secret>
//!     deposit <from> <to> <user> <lovelace>
//!     queue <user> transfer <user> <lovelace>
//!     queue <user> withdraw <cardano|midnight> <dest hex> <lovelace>
//!     force <from> <to> <user> withdraw <cardano|midnight> <dest hex> <lovelace>
//!     commit <from> <to>                 inbox and queue, honestly
//!     commit-false <from> <to> <n>       n transfers with made-up roots
//!     demand <from> <to> <batch> <step>
//!     answer <from> <to> <batch> <step>
//!     fraud <from> <to>                  against the first wrong pending step
//!     finalize <from> <to>
//!     claim <from> <to> <index>
//!     key <user>                         a new user's layer 2 key
//!     return <from> <to> <user> <lovelace> <sig> <sig> <sig>
//!                                        `-` for an attestor who did not sign
//!     info
//!
//! Test networks only.

use std::collections::HashMap;
use std::io::{self, BufRead, Write};

use tesseract_l2::hash::{h, hex, Hash};
use tesseract_l2::key::AccountKey;
use tesseract_l2::ledger::Ledger;
use tesseract_l2::plutus;
use tesseract_l2::settlement::{entry, Action, Env, Funds, Params, Settlement};
use tesseract_l2::sim::{cardano_dest, Rollup, User};
use tesseract_l2::state::{Outcome, Record, State, CHAIN_CARDANO, CHAIN_MIDNIGHT};
use tesseract_l2::watcher::{self, Built};

type Res<T> = Result<T, String>;
type Signed = (Vec<u8>, Vec<u8>);

struct Node {
    r: Rollup,
    secret: String,
    users: HashMap<String, User>,
    names: Vec<String>,
    queue: Vec<Signed>,
    /// The state after the queue, for signing.
    ahead: Ledger,
}

fn unhex(s: &str) -> Res<Vec<u8>> {
    if s.len() % 2 != 0 || !s.is_ascii() {
        return Err(format!("not hex: {s}"));
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| e.to_string()))
        .collect()
}

fn fixed<const N: usize>(s: &str) -> Res<[u8; N]> {
    unhex(s)?
        .try_into()
        .map_err(|_| format!("expected {N} bytes: {s}"))
}

fn num(s: &str) -> Res<u64> {
    s.parse().map_err(|_| format!("not a number: {s}"))
}

impl Node {
    fn init(a: &[&str]) -> Res<(Node, String)> {
        let [policy, sequencer, a1, a2, a3, quorum, window, response, stale, now, secret] = a
        else {
            return Err("init takes 11 arguments".into());
        };
        let params = Params {
            sequencer: fixed(sequencer)?,
            attestors: [fixed(a1)?, fixed(a2)?, fixed(a3)?],
            quorum: num(quorum)?,
            window: num(window)?,
            response: num(response)?,
            stale: num(stale)?,
        };
        if !params.sane() {
            return Err("unsafe parameters".into());
        }
        let l1 = Settlement::genesis(params, num(now)?);
        let datum = hex(&plutus::settlement(&l1).cbor());
        let r = Rollup {
            id: unhex(policy)?,
            now: num(now)?,
            l1,
            ..Rollup::default()
        };
        let node = Node {
            ahead: r.ledger.clone(),
            r,
            secret: secret.to_string(),
            users: HashMap::new(),
            names: vec![],
            queue: vec![],
        };
        Ok((node, format!("{{\"datum\":\"{datum}\"}}")))
    }

    fn env(&self, from: &str, to: &str) -> Res<Env> {
        Ok(Env {
            rollup: self.r.id.clone(),
            from: num(from)?,
            to: num(to)?,
            signers: vec![self.r.l1.params.sequencer],
        })
    }

    /// What the driver needs to build the transaction.
    fn reply(&self, a: &Action, f: &Funds) -> String {
        let funds = match f {
            Funds::None => String::new(),
            Funds::In(x) => format!(",\"in\":{x}"),
            Funds::Out { key_hash, amount } => {
                format!(",\"out\":{amount},\"key_hash\":\"{}\"", hex(key_hash))
            }
        };
        format!(
            "{{\"redeemer\":\"{}\",\"datum\":\"{}\"{funds}}}",
            hex(&plutus::action(a).cbor()),
            hex(&plutus::settlement(&self.r.l1).cbor())
        )
    }

    fn submit(&mut self, env: &Env, a: Action) -> Res<String> {
        let f = self.r.submit_as(env, &a).map_err(|e| e.0.to_string())?;
        Ok(self.reply(&a, &f))
    }

    /// The next account's user, before its deposit or return has landed.
    fn newcomer(&self, name: &str) -> Res<User> {
        if self.users.contains_key(name) {
            return Err(format!("{name} has an account"));
        }
        let seed: Hash = h(
            "tesseract/l2/testnet-user",
            &[self.secret.as_bytes(), name.as_bytes()],
        );
        Ok(User {
            key: AccountKey::from_seed(&seed),
            index: self.names.len() as u32,
        })
    }

    fn admit(&mut self, name: &str, user: User) {
        self.names.push(name.to_string());
        self.users.insert(name.to_string(), user);
    }

    fn user(&mut self, name: &str) -> Res<&mut User> {
        self.users
            .get_mut(name)
            .ok_or(format!("no account for {name}"))
    }

    fn record(&self, from: u32, a: &[&str]) -> Res<Record> {
        Ok(match a {
            ["transfer", to, amount] => Record::Transfer {
                from,
                to: self.users.get(*to).ok_or(format!("no {to}"))?.index,
                amount: num(amount)?,
            },
            ["withdraw", "cardano", dest, amount] => Record::Withdraw {
                from,
                chain: CHAIN_CARDANO,
                dest: cardano_dest(fixed(dest)?),
                amount: num(amount)?,
            },
            ["withdraw", "midnight", dest, amount] => Record::Withdraw {
                from,
                chain: CHAIN_MIDNIGHT,
                dest: fixed(dest)?,
                amount: num(amount)?,
            },
            _ => return Err(format!("unknown record: {a:?}")),
        })
    }

    /// Sign as `name` on top of what is queued.
    fn sign(&mut self, name: &str, a: &[&str]) -> Res<Signed> {
        let from = self.user(name)?.index;
        let rec = self.record(from, a)?;
        let id = self.r.id.clone();
        let ahead = self.ahead.clone();
        if ahead.accounts.len() <= from as usize {
            return Err(format!("{name}'s deposit is not in a batch yet"));
        }
        Ok(self.user(name)?.sign(&id, &ahead, &rec))
    }

    /// The first wrong step of the pending batches.
    fn proof(&self) -> Option<Action> {
        let mut l = self.r.final_ledger.clone();
        for (b, d) in self.r.l1.pending.iter().zip(&self.r.posted) {
            if let Err(p) = watcher::check(&mut l, &self.r.id, b, &d.entries, &self.r.inbox) {
                return Some(*p);
            }
        }
        None
    }

    fn run(&mut self, line: &[&str]) -> Res<String> {
        match line {
            ["deposit", from, to, name, amount] => {
                let env = self.env(from, to)?;
                let user = self.newcomer(name)?;
                let amount = num(amount)?;
                let a = self
                    .r
                    .deposit_as(&env, user.key.commitment(), amount)
                    .map_err(|e| e.0.to_string())?;
                self.admit(name, user);
                Ok(self.reply(&a, &Funds::In(amount)))
            }
            ["key", name] => Ok(format!(
                "{{\"key\":\"{}\"}}",
                hex(&self.newcomer(name)?.key.commitment())
            )),
            ["return", from, to, name, amount, sigs @ ..] => {
                let env = self.env(from, to)?;
                let user = self.newcomer(name)?;
                let sigs = sigs
                    .iter()
                    .map(|s| if *s == "-" { Ok(vec![]) } else { unhex(s) })
                    .collect::<Res<_>>()?;
                let a = self
                    .r
                    .return_with(user.key.commitment(), num(amount)?, sigs);
                self.r.return_as(&env, &a).map_err(|e| e.0.to_string())?;
                self.admit(name, user);
                Ok(self.reply(&a, &Funds::None))
            }
            ["queue", name, rest @ ..] => {
                let (rec, sig) = self.sign(name, rest)?;
                let ctx = self.r.next_context();
                match self.ahead.apply(&ctx, &rec, &self.r.inbox) {
                    Outcome::Invalid => Err("not a valid transaction".into()),
                    Outcome::Valid(_) => {
                        self.queue.push((rec, sig));
                        Ok(format!("{{\"queued\":{}}}", self.queue.len()))
                    }
                }
            }
            ["force", from, to, name, rest @ ..] => {
                let env = self.env(from, to)?;
                let (rec, sig) = self.sign(name, rest)?;
                let a = self
                    .r
                    .force_as(&env, &rec, &sig)
                    .map_err(|e| e.0.to_string())?;
                Ok(self.reply(&a, &Funds::None))
            }
            ["commit", from, to] => {
                let env = self.env(from, to)?;
                let q = std::mem::take(&mut self.queue);
                let (a, dropped) = self.r.commit_as(&env, &q).map_err(|e| e.0.to_string())?;
                self.ahead = self.r.ledger.clone();
                if dropped != 0 {
                    return Err(format!("{dropped} queued transactions did not fit"));
                }
                Ok(self.reply(&a, &Funds::None))
            }
            ["commit-false", from, to, n] => {
                let env = self.env(from, to)?;
                let n = num(n)? as usize;
                // It gives account 0 everything, in the end.
                let post = State {
                    accounts_root: [0x66; 32],
                    ..self.r.ledger.state.clone()
                };
                let entries: Vec<_> = (0..n)
                    .map(|i| {
                        let root = if i + 1 == n {
                            post.root()
                        } else {
                            h("made-up", &[&(i as u64).to_le_bytes()])
                        };
                        let rec = Record::Transfer {
                            from: 1,
                            to: 0,
                            amount: 1_000_000,
                        };
                        entry(&root, &rec.encode())
                    })
                    .collect();
                let reply = self.submit(
                    &env,
                    Action::Commit {
                        entries: entries.clone(),
                        post,
                    },
                )?;
                self.r.posted.push_back(Built {
                    sigs: vec![vec![]; n],
                    entries,
                    dropped: 0,
                });
                Ok(reply)
            }
            ["demand", from, to, batch, step] => {
                let env = self.env(from, to)?;
                self.submit(
                    &env,
                    Action::Demand {
                        batch: num(batch)?,
                        step: num(step)?,
                    },
                )
            }
            ["answer", from, to, batch, step] => {
                let env = self.env(from, to)?;
                let (n, i) = (num(batch)?, num(step)? as usize);
                let at = self
                    .r
                    .l1
                    .pending
                    .iter()
                    .position(|b| b.number == n)
                    .ok_or("no such pending batch")?;
                let mut l = self.r.final_ledger.clone();
                for (b, d) in self.r.l1.pending[..at].iter().zip(&self.r.posted) {
                    watcher::check(&mut l, &self.r.id, b, &d.entries, &self.r.inbox)
                        .map_err(|_| "an earlier batch is wrong")?;
                }
                let d = &self.r.posted[at];
                let a = watcher::answer(
                    l,
                    &self.r.id,
                    &self.r.l1.pending[at],
                    &d.entries,
                    &self.r.inbox,
                    i,
                    d.sigs.get(i).ok_or("no such step")?,
                );
                self.submit(&env, a)
            }
            ["fraud", from, to] => {
                let env = self.env(from, to)?;
                let p = self.proof().ok_or("every pending batch is correct")?;
                let reply = self.submit(&env, p)?;
                self.r.posted.truncate(self.r.l1.pending.len());
                Ok(reply)
            }
            ["finalize", from, to] => {
                let env = self.env(from, to)?;
                self.r.finalize_as(&env).map_err(|e| e.0.to_string())?;
                Ok(self.reply(&Action::Finalize, &Funds::None))
            }
            ["claim", from, to, index] => {
                let env = self.env(from, to)?;
                let i = num(index)?;
                if i >= self.r.final_ledger.withdrawals.len() as u64 {
                    return Err("no such final withdrawal".into());
                }
                let (a, f) = self.r.claim_as(&env, i).map_err(|e| e.0.to_string())?;
                Ok(self.reply(&a, &f))
            }
            ["info"] => Ok(self.info()),
            _ => Err(format!("unknown command: {}", line.join(" "))),
        }
    }

    fn info(&self) -> String {
        let accounts: Vec<String> = self
            .r
            .ledger
            .accounts
            .iter()
            .zip(&self.names)
            .map(|(a, n)| {
                format!(
                    "{{\"name\":\"{n}\",\"balance\":{},\"nonce\":{}}}",
                    a.balance, a.nonce
                )
            })
            .collect();
        let withdrawals: Vec<String> = self
            .r
            .final_ledger
            .withdrawals
            .iter()
            .map(|w| {
                let path: Vec<String> = self
                    .r
                    .final_ledger
                    .withdrawal_path(w.index)
                    .iter()
                    .map(|x| format!("\"{}\"", hex(x)))
                    .collect();
                format!(
                    "{{\"index\":{},\"chain\":{},\"dest\":\"{}\",\"amount\":{},\"path\":[{}]}}",
                    w.index,
                    w.chain,
                    hex(&w.dest),
                    w.amount,
                    path.join(",")
                )
            })
            .collect();
        format!(
            "{{\"locked\":{},\"owed\":{},\"to_midnight\":{},\"returns\":{},\"returned\":{},\"finalized\":{},\"pending\":{},\"wd_root\":\"{}\",\"accounts\":[{}],\"withdrawals\":[{}]}}",
            self.r.locked,
            self.r.owed(),
            self.r.l1.finalized.to_midnight,
            self.r.l1.returns,
            self.r.l1.returned,
            self.r.l1.finalized.number,
            self.r.l1.pending.len(),
            hex(&self.r.l1.finalized.wd_root),
            accounts.join(","),
            withdrawals.join(",")
        )
    }
}

fn main() -> io::Result<()> {
    let mut node: Option<Node> = None;
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let line = line?;
        let words: Vec<&str> = line.split_whitespace().collect();
        let reply = match (&mut node, &words[..]) {
            (_, []) => continue,
            (None, ["init", rest @ ..]) => Node::init(rest).map(|(n, reply)| {
                node = Some(n);
                reply
            }),
            (None, _) => Err("init first".into()),
            (Some(n), words) => n.run(words),
        };
        match reply {
            Ok(s) => writeln!(out, "{s}")?,
            Err(e) => writeln!(out, "{{\"error\":{e:?}}}")?,
        }
        out.flush()?;
    }
    Ok(())
}
