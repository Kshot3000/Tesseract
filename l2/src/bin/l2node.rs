//! The layer 2 side of a testnet run (`testnet/`): one command per line on
//! stdin, one JSON object per line on stdout. The driver turns each reply
//! into a Cardano transaction.
//!
//! State is only the list of commands, so a run is resumed by replaying the
//! ones whose transactions landed. Users are named; their keys come from the
//! name and a secret, both of which the driver supplies.
//!
//!     init <policy> <sequencer> <attestor> <attestor> <attestor> <quorum>
//!          <window> <response> <stale> <bond> <demand> <notice> <now> <secret>
//!     defaults                           the values for those, before init
//!     bond <from> <to> <lovelace>
//!     unbond <from> <to>
//!     deposit <from> <to> <user> <lovelace>
//!     queue <user> transfer <user> <lovelace>
//!     queue <user> withdraw <cardano|midnight> <dest hex> <lovelace>
//!     force <from> <to> <user> withdraw <cardano|midnight> <dest hex> <lovelace>
//!     prove force <user> withdraw <cardano|midnight> <dest hex> <lovelace>
//!     prove answer <batch> <step> <record>
//!                                        what mints the token that `force` or
//!                                        `answer` has to show, in two halves
//!     commit <from> <to>                 inbox and queue, honestly
//!     step-in <from> <to> <key hash>     the same, for a silent sequencer
//!     commit-false <from> <to> <n> <lovelace>
//!                                        n transfers with made-up roots
//!     notice <from> <to> <key hash> fraud
//!     notice <from> <to> <key hash> demand <batch> <step> <record>
//!                                        of what this key hash is about to do;
//!                                        its next such proof or demand uses it
//!     demand <from> <to> <key hash> <batch> <step> <record>
//!     answer <from> <to> <batch> <step> <record>
//!     fraud <from> <to> <key hash>       against the first wrong pending step
//!     timeout <from> <to> <batch> <step> <record>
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

use tesseract_l2::defaults;
use tesseract_l2::hash::{fixed, h, hex, unhex, Hash};
use tesseract_l2::ledger::Ledger;
use tesseract_l2::mldsa::{AccountKey, Proof};
use tesseract_l2::plutus;
use tesseract_l2::settlement::{
    demand_place, entry, fraud_place, Action, Env, Funds, Notice, Params, Settlement,
};
use tesseract_l2::sim::{cardano_dest, Forced, Rollup, User};
use tesseract_l2::state::{Outcome, Record, State, CHAIN_CARDANO, CHAIN_MIDNIGHT, GROUP};
use tesseract_l2::watcher::Built;

type Res<T> = Result<T, String>;
type Signed = (Vec<u8>, Vec<u8>);

const CORRECT: &str = "every pending batch is correct";

/// What the signature policy is given, and the names of the tokens it makes.
fn proof(digest: &Hash, sig: &[u8]) -> Res<String> {
    let p = Proof::new(digest, sig).ok_or("it does not sign that")?;
    Ok(format!(
        "{{\"first\":\"{}\",\"half\":\"{}\",\"second\":\"{}\",\"fact\":\"{}\"}}",
        hex(&p.first.cbor()),
        hex(&p.half),
        hex(&p.second.cbor()),
        hex(&p.fact)
    ))
}

struct Node {
    r: Rollup,
    secret: String,
    users: HashMap<String, User>,
    names: Vec<String>,
    queue: Vec<Signed>,
    /// The state after the queue, for signing.
    ahead: Ledger,
    /// Notices given, and the batch and place each is about.
    notices: Vec<((u64, u64), Notice)>,
}

fn num(s: &str) -> Res<u64> {
    s.parse().map_err(|_| format!("not a number: {s}"))
}

impl Node {
    fn init(a: &[&str]) -> Res<(Node, String)> {
        let [policy, sequencer, a1, a2, a3, quorum, window, response, stale, bond, demand, notice, now, secret] =
            a
        else {
            return Err("init takes 14 arguments".into());
        };
        let params = Params {
            sequencer: fixed(sequencer)?,
            attestors: [fixed(a1)?, fixed(a2)?, fixed(a3)?],
            quorum: num(quorum)?,
            window: num(window)?,
            response: num(response)?,
            stale: num(stale)?,
            bond: num(bond)?,
            demand: num(demand)?,
            notice: num(notice)?,
        };
        if !params.sane() {
            return Err("unsafe parameters".into());
        }
        let l1 = Settlement::genesis(params, num(now)?);
        let datum = hex(&plutus::settlement(&l1).cbor());
        let r = Rollup {
            id: unhex(policy)?,
            now: num(now)?,
            locked: 0,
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
            notices: vec![],
        };
        Ok((node, format!("{{\"datum\":\"{datum}\"}}")))
    }

    fn env(&self, from: &str, to: &str) -> Res<Env> {
        Ok(Env {
            rollup: self.r.id.clone(),
            from: num(from)?,
            to: num(to)?,
            signers: vec![self.r.l1.params.sequencer],
            shown: self.r.tokens.clone(),
        })
    }

    fn env_of(&self, from: &str, to: &str, signer: &str) -> Res<Env> {
        Ok(Env {
            signers: vec![fixed(signer)?],
            ..self.env(from, to)?
        })
    }

    /// The notice `owner` gave about this place, if any.
    fn given(&self, owner: [u8; 28], at: (u64, u64)) -> Option<Notice> {
        let mut given = self.notices.iter().rev();
        given
            .find(|(about, n)| *about == at && n.owner == owner)
            .map(|(_, n)| n.clone())
    }

    /// Post the inbox and the queue.
    fn commit(&mut self, env: &Env) -> Res<String> {
        let q = std::mem::take(&mut self.queue);
        let (a, dropped) = self.r.commit_as(env, &q).map_err(|e| e.0.to_string())?;
        self.ahead = self.r.ledger.clone();
        if dropped != 0 {
            return Err(format!("{dropped} queued transactions did not fit"));
        }
        Ok(self.reply(&a))
    }

    /// What the driver needs to build the transaction.
    fn reply(&self, a: &Action) -> String {
        let funds = match &self.r.moved {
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
        self.r.submit_as(env, &a).map_err(|e| e.0.to_string())?;
        Ok(self.reply(&a))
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

    /// What `name` wants to send.
    fn wish(&mut self, name: &str, a: &[&str]) -> Res<Record> {
        let from = self.user(name)?.index;
        if self.ahead.accounts.len() <= from as usize {
            return Err(format!("{name}'s deposit is not in a batch yet"));
        }
        self.record(from, a)
    }

    /// Sign as `name` on top of what is queued.
    fn sign(&mut self, name: &str, a: &[&str]) -> Res<Signed> {
        let rec = self.wish(name, a)?;
        let id = self.r.id.clone();
        let ahead = self.ahead.clone();
        Ok(self.user(name)?.sign(&id, &ahead, &rec))
    }

    /// The same, to go through Cardano.
    fn forced(&mut self, name: &str, a: &[&str]) -> Res<Forced> {
        let rec = self.wish(name, a)?;
        let id = self.r.id.clone();
        let ahead = self.ahead.clone();
        Ok(self.user(name)?.force(&id, &ahead, &rec))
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
                Ok(self.reply(&a))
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
                Ok(self.reply(&a))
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
                let t = self.forced(name, rest)?;
                let a = self.r.force_as(&env, &t).map_err(|e| e.0.to_string())?;
                Ok(self.reply(&a))
            }
            ["prove", "force", name, rest @ ..] => {
                let t = self.forced(name, rest)?;
                proof(&t.digest, &t.sig)
            }
            ["prove", "answer", batch, step, record] => {
                let at = (num(step)?, num(record)?);
                let shown = self.r.evidence(num(batch)?, at);
                let (digest, sig) = shown.map_err(|e| e.0.to_string())?;
                proof(&digest, &sig)
            }
            ["commit", from, to] => {
                let env = self.env(from, to)?;
                self.commit(&env)
            }
            ["step-in", from, to, who] => {
                let env = self.env_of(from, to, who)?;
                self.commit(&env)
            }
            ["bond", from, to, amount] => {
                let env = self.env(from, to)?;
                let amount = num(amount)?;
                self.submit(&env, Action::Bond { amount })
            }
            ["unbond", from, to] => {
                let env = self.env(from, to)?;
                self.submit(&env, Action::Unbond)
            }
            ["commit-false", from, to, n, amount] => {
                let env = self.env(from, to)?;
                let n = num(n)? as usize;
                // It gives account 0 everything, in the end.
                let post = State {
                    accounts_root: [0x66; 32],
                    ..self.r.ledger.state.clone()
                };
                let rec = Record::Transfer {
                    from: 1,
                    to: 0,
                    amount: num(amount)?,
                };
                let mut left = n;
                let mut entries = vec![];
                while left > 0 {
                    let k = left.min(GROUP);
                    left -= k;
                    let root = if left == 0 {
                        post.root()
                    } else {
                        h("made-up", &[&(left as u64).to_le_bytes()])
                    };
                    entries.push(entry(&root, &rec.encode().repeat(k)));
                }
                let b = Built {
                    entries,
                    ..Built::default()
                };
                let a = self.r.post_as(&env, b, post);
                Ok(self.reply(&a.map_err(|e| e.0.to_string())?))
            }
            ["notice", from, to, who, what @ ..] => {
                let env = self.env(from, to)?;
                let at = match what {
                    ["fraud"] => {
                        let (n, f) = self.r.fault().ok_or(CORRECT)?;
                        (n, fraud_place(f.step))
                    }
                    ["demand", batch, step, record] => {
                        (num(batch)?, demand_place(num(step)?, num(record)?))
                    }
                    _ => return Err("notice of what?".into()),
                };
                let salt = h(
                    "tesseract/l2/testnet-salt",
                    &[self.secret.as_bytes(), &env.to.to_le_bytes()],
                );
                let given = self.r.notice_as(&env, fixed(who)?, at, salt);
                let (notice, hash) = given.map_err(|e| e.0.to_string())?;
                let token = hex(&Notice::token(notice.at, &hash));
                self.notices.push((at, notice));
                Ok(format!(
                    "{{\"hash\":\"{}\",\"token\":\"{token}\"}}",
                    hex(&hash)
                ))
            }
            ["demand", from, to, who, batch, step, record] => {
                let env = self.env_of(from, to, who)?;
                let (n, at) = (num(batch)?, (num(step)?, num(record)?));
                let notice = self.given(fixed(who)?, (n, demand_place(at.0, at.1)));
                let a = self.r.demand_as(&env, n, at, notice);
                Ok(self.reply(&a.map_err(|e| e.0.to_string())?))
            }
            ["answer", from, to, batch, step, record] => {
                let env = self.env(from, to)?;
                let at = (num(step)?, num(record)?);
                let a = self.r.answer_as(&env, num(batch)?, at);
                Ok(self.reply(&a.map_err(|e| e.0.to_string())?))
            }
            ["fraud", from, to, who] => {
                let env = self.env_of(from, to, who)?;
                let (n, f) = self.r.fault().ok_or(CORRECT)?;
                let notice = self.given(fixed(who)?, (n, fraud_place(f.step)));
                let p = f.proof(&self.r.batches, n, notice);
                self.submit(&env, p.map_err(|e| e.0.to_string())?)
            }
            ["timeout", from, to, batch, step, record] => {
                let env = self.env(from, to)?;
                let at = (num(step)?, num(record)?);
                let a = self.r.batches.timeout(num(batch)?, at);
                self.submit(&env, a.map_err(|e| e.0.to_string())?)
            }
            ["finalize", from, to] => {
                let env = self.env(from, to)?;
                let a = self.r.finalize_as(&env).map_err(|e| e.0.to_string())?;
                Ok(self.reply(&a))
            }
            ["claim", from, to, index] => {
                let env = self.env(from, to)?;
                let i = num(index)?;
                if i >= self.r.final_ledger.withdrawals.len() as u64 {
                    return Err("no such final withdrawal".into());
                }
                let (a, _) = self.r.claim_as(&env, i).map_err(|e| e.0.to_string())?;
                Ok(self.reply(&a))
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
            "{{\"locked\":{},\"owed\":{},\"held\":{},\"forfeited\":{},\"to_midnight\":{},\"returns\":{},\"returned\":{},\"finalized\":{},\"pending\":{},\"wd_root\":\"{}\",\"accounts\":[{}],\"withdrawals\":[{}]}}",
            self.r.locked,
            self.r.owed(),
            self.r.held(),
            self.r.forfeited,
            self.r.l1.finalized.to_midnight,
            self.r.l1.returns,
            self.r.l1.returned,
            self.r.l1.finalized.tip.number,
            self.r.batches.live.len(),
            hex(&self.r.l1.finalized.wd_root),
            accounts.join(","),
            withdrawals.join(",")
        )
    }
}

fn defaults() -> String {
    format!(
        "{{\"window\":{},\"response\":{},\"stale\":{},\"bond\":{},\"demand\":{},\"notice\":{},\"quorum\":{}}}",
        defaults::WINDOW,
        defaults::RESPONSE,
        defaults::STALE,
        defaults::BOND,
        defaults::DEMAND,
        defaults::NOTICE,
        defaults::QUORUM
    )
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
            (_, ["defaults"]) => Ok(defaults()),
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
