//! Writes the cases that hold the Cardano and Midnight contracts to the
//! Rust reference:
//!
//!     cargo run --release --bin vectors            # rewrite the files
//!     cargo run --release --bin vectors -- check   # fail if they are stale
//!
//! Each Cardano case is one action with the record before it, and the record
//! and funds the reference gives, or `None` where it refuses.

use std::fmt::Write as _;
use std::path::Path;
use std::process::ExitCode;

use tesseract::wots::{self, Sha256};
use tesseract_l2::hash::{hex, Hash};
use tesseract_l2::key::{self, KEY_DEPTH};
use tesseract_l2::plutus;
use tesseract_l2::settlement::{entry, return_digest, Action, Env, Funds, Settlement, StepOpening};
use tesseract_l2::sim::{cardano_dest, Rollup, User, MINUTE};
use tesseract_l2::state::*;
use tesseract_l2::watcher::{self, Built};

const ADA: u64 = 1_000_000;

/// Transfers in a commit whose redeemer leaves about 2,000 of a Cardano
/// transaction's 16,384 bytes for everything else.
const FULL_BATCH: usize = 280;

struct Case {
    name: String,
    before: Settlement,
    env: Env,
    action: Action,
}

struct Cases(Vec<Case>);

impl Cases {
    fn add(&mut self, name: &str, r: &Rollup, env: &Env, action: &Action) {
        self.0.push(Case {
            name: name.into(),
            before: r.l1.clone(),
            env: env.clone(),
            action: action.clone(),
        });
    }

    /// Record `action` as a case, then submit it.
    fn run(&mut self, name: &str, r: &mut Rollup, action: &Action) {
        let env = r.env();
        self.add(name, r, &env, action);
        r.submit(action).expect(name);
    }
}

fn withdraw(from: u32, chain: u8, dest: Hash, amount: u64) -> Record {
    Record::Withdraw {
        from,
        chain,
        dest,
        amount,
    }
}

/// Post `entries` unchecked, and give the watcher's proof against them.
fn convict(r: &mut Rollup, entries: Vec<Vec<u8>>, post: State) -> Action {
    r.submit(&Action::Commit {
        entries: entries.clone(),
        post,
    })
    .expect("posting is not checked");
    let b = r.l1.pending.last().unwrap().clone();
    *watcher::check(&mut r.final_ledger.clone(), &r.id, &b, &entries, &r.inbox)
        .expect_err("a bad batch")
}

fn two_users(c: &mut Cases) -> (Rollup, User, User) {
    let (mut r, a, b) = (
        Rollup::default(),
        User::new("alice", 0),
        User::new("bob", 1),
    );
    let dep = r.deposit_action(a.key.commitment(), 100 * ADA);
    if c.0.is_empty() {
        let env = r.env();
        c.add("deposit", &r, &env, &dep);
        let small = r.deposit_action(a.key.commitment(), MIN_AMOUNT - 1);
        c.add("deposit_too_small", &r, &env, &small);
    }
    r.deposit(a.key.commitment(), 100 * ADA);
    r.deposit(b.key.commitment(), 50 * ADA);
    r.commit(&[]);
    r.finalize();
    (r, a, b)
}

fn cases() -> Cases {
    let mut c = Cases(vec![]);
    let (mut r, mut alice, mut bob) = two_users(&mut c);

    // One batch with every kind of record.
    let exit = bob.sign(
        &r.id,
        &r.ledger,
        &withdraw(1, CHAIN_CARDANO, cardano_dest([0xb0; 28]), 7 * ADA),
    );
    let f = r.force_action(&exit.0, &exit.1);
    c.run("force", &mut r, &f);
    r.inbox.push(forced_msg(&exit.1, &exit.0));
    r.force(&[1, 2, 3], &exit.1); // junk: a no-op
    r.force(&exit.0, &exit.1); // spent nonce: a no-op
    r.deposit([0xca; 32], 3 * ADA);
    let mut l = r.ledger.clone();
    let mut txs = vec![];
    for rec in [
        Record::Transfer {
            from: 0,
            to: 1,
            amount: 10 * ADA,
        },
        Record::Transfer {
            from: 0,
            to: 0,
            amount: ADA,
        },
        Record::Open {
            from: 0,
            key: [0xda; 32],
            amount: 4 * ADA,
        },
        withdraw(0, CHAIN_CARDANO, cardano_dest([0xa0; 28]), 20 * ADA),
        withdraw(0, CHAIN_MIDNIGHT, [0x3d; 32], 5 * ADA),
        Record::Rotate {
            from: 0,
            key: [0xee; 32],
        },
    ] {
        txs.push(alice.sign(&r.id, &l, &rec));
        l.accounts[0].nonce += 1;
    }
    let base = r.ledger.clone();
    let b = r.build(&txs);
    assert_eq!((b.dropped, b.entries.len()), (0, 10));
    let commit = watcher::commit(&b, &r.ledger.state);
    c.run("commit_mixed", &mut r, &commit);
    r.posted.push_back(b.clone());

    // Every step of it, convicted with a true witness: refused, because the
    // step is right. This runs the whole transition for each kind.
    let batch = r.l1.pending[0].clone();
    let ctx = Settlement::context(&batch, &r.id);
    let kinds = [
        "inbox_forced",
        "inbox_junk",
        "inbox_spent",
        "inbox_deposit",
        "transfer",
        "transfer_self",
        "open",
        "withdraw_cardano",
        "withdraw_midnight",
        "rotate",
    ];
    let mut l = base.clone();
    for (i, kind) in kinds.iter().enumerate() {
        let rec = &b.entries[i][32..];
        let honest = Action::Fraud {
            batch: batch.number,
            step: i as u64,
            open: Box::new(StepOpening::new(&b.entries, i, l.state.clone())),
            witness: Box::new(l.witness(&ctx, rec, &r.inbox)),
        };
        c.add(&format!("no_fraud_{kind}"), &r, &r.env(), &honest);
        l.apply(&ctx, rec, &r.inbox);
    }

    // The same batch with every root after a step replaced: convicted.
    for (i, kind) in kinds.iter().enumerate() {
        let (mut q, _, _) = two_users(&mut c);
        q.inbox = r.inbox.clone();
        q.l1.inbox_len = r.l1.inbox_len;
        q.l1.inbox_root = r.l1.inbox_root;
        let mut post = r.ledger.state.clone();
        post.accounts_root = [0x66; 32];
        let mut es = b.entries.clone();
        for e in &mut es[i..] {
            *e = entry(&post.root(), &e[32..]);
        }
        let proof = convict(&mut q, es, post);
        assert!(matches!(proof, Action::Fraud { step, .. } if step == i as u64));
        c.run(&format!("fraud_{kind}"), &mut q, &proof);
    }

    // Records that are not allowed: convicted whatever root they claim.
    let far = Record::Transfer {
        from: 0,
        to: 1,
        amount: 101 * ADA,
    };
    for (name, rec) in [
        ("overspend", far.encode()),
        (
            "nobody",
            Record::Transfer {
                from: 0,
                to: 2,
                amount: ADA,
            }
            .encode(),
        ),
        (
            "ghost",
            Record::Transfer {
                from: 2,
                to: 0,
                amount: ADA,
            }
            .encode(),
        ),
        (
            "zero",
            Record::Transfer {
                from: 0,
                to: 1,
                amount: 0,
            }
            .encode(),
        ),
        (
            "same_key",
            Record::Rotate {
                from: 0,
                key: alice.key.commitment(),
            }
            .encode(),
        ),
        (
            "small_open",
            Record::Open {
                from: 0,
                key: [1; 32],
                amount: MIN_AMOUNT - 1,
            }
            .encode(),
        ),
        ("bad_dest", withdraw(0, 0, [9; 32], 5 * ADA).encode()),
        ("bad_chain", withdraw(0, 2, [0; 32], 5 * ADA).encode()),
        ("empty_inbox", vec![0]),
        ("malformed", vec![1, 2, 3]),
    ] {
        let (mut q, _, _) = two_users(&mut c);
        let post = q.ledger.state.clone();
        let proof = convict(&mut q, vec![entry(&post.root(), &rec)], post);
        c.run(&format!("fraud_{name}"), &mut q, &proof);
    }
    {
        // The 17th transaction of an account in one batch.
        let (mut q, mut alice, _) = two_users(&mut c);
        let mut l = q.ledger.clone();
        let mut txs = vec![];
        for i in 0..QUOTA {
            l.accounts[0].nonce = i;
            let t = Record::Transfer {
                from: 0,
                to: 1,
                amount: ADA,
            };
            txs.push(alice.sign(&q.id, &l, &t));
        }
        let mut b = q.build(&txs);
        let post = q.ledger.state.clone();
        b.entries.push(entry(&post.root(), &txs[0].0));
        let proof = convict(&mut q, b.entries, post);
        c.run("fraud_quota", &mut q, &proof);
    }

    // A witness that lies proves nothing.
    let Action::Fraud {
        batch: n,
        step,
        open,
        witness,
    } =
        &c.0.iter()
            .find(|x| x.name == "no_fraud_transfer")
            .unwrap()
            .action
    else {
        unreachable!()
    };
    let (n, step, open, witness) = (*n, *step, open.clone(), witness.clone());
    for (name, w) in [
        (
            "poor_sender",
            Witness {
                from: Account {
                    balance: 0,
                    ..witness.from.clone()
                },
                ..*witness.clone()
            },
        ),
        (
            "rich_receiver",
            Witness {
                to: Account {
                    balance: u64::MAX,
                    ..witness.to.clone()
                },
                ..*witness.clone()
            },
        ),
        (
            "short_path",
            Witness {
                to_path: witness.to_path[1..].to_vec(),
                ..*witness.clone()
            },
        ),
    ] {
        let a = Action::Fraud {
            batch: n,
            step,
            open: open.clone(),
            witness: Box::new(w),
        };
        c.add(&format!("no_fraud_{name}"), &r, &r.env(), &a);
    }

    // Signatures on demand.
    for step in [4, 7] {
        c.run(
            &format!("demand_{step}"),
            &mut r,
            &Action::Demand { batch: 2, step },
        );
    }
    let env = r.env();
    c.add(
        "demand_twice",
        &r,
        &env,
        &Action::Demand { batch: 2, step: 4 },
    );
    c.add(
        "demand_no_such_step",
        &r,
        &env,
        &Action::Demand { batch: 2, step: 10 },
    );
    let b2 = r.l1.pending[0].clone();
    let ans = |i: usize, sig: &[u8]| {
        watcher::answer(base.clone(), &r.id, &b2, &b.entries, &r.inbox, i, sig)
    };
    let (good, borrowed) = (ans(4, &b.sigs[4]), ans(7, &b.sigs[4]));
    let mut bent = b.sigs[4].clone();
    bent[40] ^= 1;
    let bent = ans(4, &bent);
    c.add("answer_bent", &r, &env, &bent);
    c.add("answer_borrowed", &r, &env, &borrowed);
    let late = Env {
        to: b2.challenges[1].deadline + 1,
        ..env.clone()
    };
    c.add("answer_late", &r, &late, &good);
    c.run("answer", &mut r, &good);
    let after = |t: u64| Env {
        from: t,
        to: t + MINUTE,
        ..env.clone()
    };
    let close = b2.committed_at + r.l1.params.window;
    c.add(
        "finalize_open_challenge",
        &r,
        &after(close + 1),
        &Action::Finalize,
    );
    let due = b2.challenges[0].deadline;
    c.add(
        "timeout_early",
        &r,
        &after(due),
        &Action::Timeout { batch: 2, step: 7 },
    );
    c.add(
        "timeout_answered",
        &r,
        &after(due + 1),
        &Action::Timeout { batch: 2, step: 4 },
    );
    c.add(
        "timeout",
        &r,
        &after(due + 1),
        &Action::Timeout { batch: 2, step: 7 },
    );
    let good = ans_owned(&base, &r, &b, 7);
    c.run("answer_withdraw", &mut r, &good);
    c.add("finalize_early", &r, &after(close), &Action::Finalize);
    r.now = close + 1;
    c.run("finalize", &mut r, &Action::Finalize);
    let done = r.posted.pop_front().unwrap();
    let f2 = r.l1.finalized.clone();
    watcher::check(&mut r.final_ledger, &r.id, &f2, &done.entries, &r.inbox).expect("honest");

    // Withdrawal 0 is Bob's forced exit, 1 Alice's, 2 goes to Midnight.
    let claim = r.claim_action(1);
    c.run("claim", &mut r, &claim);
    r.claimed.set(1, tesseract_l2::settlement::claimed_leaf());
    let env = r.env();
    c.add("claim_twice", &r, &env, &r.claim_action(1));
    c.add("claim_midnight", &r, &env, &r.claim_action(2));
    let Action::Claim {
        index,
        dest,
        amount,
        path,
        claimed_path,
    } = r.claim_action(0)
    else {
        unreachable!()
    };
    c.add(
        "claim_more",
        &r,
        &env,
        &Action::Claim {
            index,
            dest,
            amount: amount + 1,
            path,
            claimed_path,
        },
    );

    returns(&mut c);

    // As many transfers as fit one Cardano transaction.
    let (q, full) = transfers(FULL_BATCH);
    c.add("commit_full", &q, &q.env(), &full);

    // Who may commit, and the inbox rule.
    let post = r.ledger.state.clone();
    let any = Action::Commit {
        entries: vec![entry(&post.root(), &[9])],
        post: post.clone(),
    };
    let nobody = Env {
        signers: vec![],
        ..r.env()
    };
    c.add("commit_stranger", &r, &nobody, &any);
    let stale = r.l1.progress_at + r.l1.params.stale;
    let late = Env {
        from: stale,
        to: stale + MINUTE,
        signers: vec![],
        ..nobody
    };
    c.add("commit_stranger_when_stale", &r, &late, &any);
    r.deposit([0xcb; 32], 3 * ADA);
    c.run("commit_may_skip_once", &mut r, &any);
    c.add("commit_must_consume", &r, &r.env(), &any);
    let mut wrong = post.clone();
    wrong.wd_count += 1;
    c.add(
        "commit_other_post",
        &r,
        &r.env(),
        &Action::Commit {
            entries: vec![entry(&post.root(), &[9])],
            post: wrong,
        },
    );
    c
}

/// Returns from Midnight: 7 ada went there in a final batch, 6 more in one
/// that is not final yet.
fn returns(c: &mut Cases) {
    let (mut r, mut alice, _) = two_users(c);
    for amount in [7 * ADA, 6 * ADA] {
        let out = withdraw(0, CHAIN_MIDNIGHT, [0x3d; 32], amount);
        let tx = alice.sign(&r.id, &r.ledger, &out);
        assert_eq!(r.commit(&[tx]), 0);
        if amount == 7 * ADA {
            r.finalize();
        }
    }
    let key = [0xce; 32];
    let env = r.env();
    let good = r.return_action(key, 3 * ADA, &[0, 2]);
    let Action::Return { sigs, .. } = good.clone() else {
        unreachable!()
    };
    let with = |sigs: Vec<Vec<u8>>| r.return_with(key, 3 * ADA, sigs);
    let blank = Vec::new;
    let mut bent = sigs.clone();
    bent[2][5] ^= 1;
    let mut elsewhere = env.clone();
    elsewhere.rollup = vec![0xa2; 28];
    for (name, env, a) in [
        (
            "return_by_all",
            &env,
            r.return_action(key, 3 * ADA, &[0, 1, 2]),
        ),
        (
            "return_all_of_it",
            &env,
            r.return_action(key, 7 * ADA, &[0, 1]),
        ),
        (
            "return_more_than_final",
            &env,
            r.return_action(key, 7 * ADA + 1, &[0, 1, 2]),
        ),
        (
            "return_too_small",
            &env,
            r.return_action(key, MIN_AMOUNT - 1, &[0, 1]),
        ),
        (
            "return_one_attestor",
            &env,
            r.return_action(key, 3 * ADA, &[1]),
        ),
        (
            "return_unsigned",
            &env,
            with(vec![blank(), blank(), blank()]),
        ),
        (
            "return_one_attestor_twice",
            &env,
            with(vec![sigs[0].clone(), sigs[0].clone(), blank()]),
        ),
        (
            "return_extra_signature",
            &env,
            with([sigs.clone(), vec![sigs[0].clone()]].concat()),
        ),
        (
            "return_missing_blank",
            &env,
            with(vec![sigs[0].clone(), sigs[2].clone()]),
        ),
        ("return_bent", &env, with(bent)),
        (
            "return_other_amount",
            &env,
            r.return_with(key, 4 * ADA, sigs.clone()),
        ),
        (
            "return_other_key",
            &env,
            r.return_with([0xcf; 32], 3 * ADA, sigs.clone()),
        ),
        ("return_other_rollup", &elsewhere, good.clone()),
    ] {
        c.add(name, &r, env, &a);
    }
    c.add("return", &r, &env, &good);
    r.return_as(&env, &good).expect("return");
    let env = r.env();
    let again = r.return_with(key, 3 * ADA, sigs);
    c.add("return_replayed", &r, &env, &again);
    let rest = r.return_action(key, 4 * ADA + 1, &[0, 1]);
    c.add("return_past_the_cap", &r, &env, &rest);
    let rest = r.return_action(key, 4 * ADA, &[1, 2]);
    c.add("return_up_to_the_cap", &r, &env, &rest);
    // The batch that takes it in.
    let b = r.build(&[]);
    let commit = watcher::commit(&b, &r.ledger.state);
    c.run("commit_return", &mut r, &commit);
}

fn ans_owned(base: &tesseract_l2::ledger::Ledger, r: &Rollup, b: &Built, i: usize) -> Action {
    watcher::answer(
        base.clone(),
        &r.id,
        &r.l1.pending[0],
        &b.entries,
        &r.inbox,
        i,
        &b.sigs[i],
    )
}

/// A commit of `n` transfers. Their roots are made up: the contract hashes the
/// entries when they are posted and judges them only when challenged.
fn transfers(n: usize) -> (Rollup, Action) {
    let r = Rollup::default();
    let post = State::genesis();
    let rec = |i: usize| Record::Transfer {
        from: i as u32,
        to: i as u32 + 1,
        amount: ADA,
    };
    let entries = (0..n)
        .map(|i| {
            let root = if i + 1 == n {
                post.root()
            } else {
                tesseract_l2::hash::h("t", &[&i.to_le_bytes()])
            };
            entry(&root, &rec(i).encode())
        })
        .collect();
    (r, Action::Commit { entries, post })
}

/// The most hash steps a signature can cost its verifier: a digest of zeros.
/// (Raising a message digit saves a step and the checksum digits cannot give
/// more than a few back.) No record is known to have this digest, so the
/// contract's chain walk is called with it directly.
struct Worst {
    key: Hash,
    sig: Vec<u8>,
}

fn worst_signature() -> Worst {
    let ps = [3u8; 16];
    let addr = [2, 0, 0];
    let secret = [7u8; 32];
    let sig = wots::sign::<Sha256>(&secret, &ps, &addr, &[0; 16]);
    let leaf = wots::pk_from_sig::<Sha256>(&sig, &ps, &addr, &[0; 16]).unwrap();
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&ps);
    bytes.extend_from_slice(&[0; 16]);
    for x in &sig {
        bytes.extend_from_slice(x);
    }
    let mut acc = leaf;
    for l in 0..KEY_DEPTH as u64 {
        bytes.extend_from_slice(&[0; 16]);
        acc = wots::th::<Sha256>("tesseract/l2/key-node", &ps, &[l + 1, 0], &[&acc, &[0; 16]]);
    }
    Worst {
        key: key::commitment(&ps, &acc),
        sig: bytes,
    }
}

const HEADER: &str = "//// GENERATED by `cargo run --release --bin vectors`. Do not edit.\n";

fn aiken(cases: &Cases) -> String {
    let mut o = String::from(HEADER);
    o.push_str(
        "////\n//// One value per case: the record before the action, the action, and what the\n\
         //// Rust reference makes of it. `None`: it refuses.\n\n\
         use aiken/builtin.{b_data, constr_data, i_data, list_data}\n\
         use tesseract_l2/settlement.{Env, Funds, In, Out, Still}\n\n\
         pub type Case {\n  before: Data,\n  env: Env,\n  action: Data,\n  after: Option<(Data, Funds)>,\n}\n\n\
         fn c(tag: Int, fields: List<Data>) -> Data {\n  constr_data(tag, fields)\n}\n\n\
         fn l(xs: List<Data>) -> Data {\n  list_data(xs)\n}\n\n\
         fn i(n: Int) -> Data {\n  i_data(n)\n}\n\n\
         fn b(x: ByteArray) -> Data {\n  b_data(x)\n}\n\n",
    );
    for x in &cases.0 {
        let after = match x.before.apply(&x.env, &x.action) {
            Err(_) => "None".into(),
            Ok((s, f)) => {
                let f = match f {
                    Funds::None => "Still".into(),
                    Funds::In(n) => format!("In({n})"),
                    Funds::Out { key_hash, amount } => {
                        format!(
                            "Out {{ key_hash: #\"{}\", amount: {amount} }}",
                            hex(&key_hash)
                        )
                    }
                };
                format!("Some(({}, {f}))", plutus::settlement(&s).aiken())
            }
        };
        let signers: Vec<String> = x
            .env
            .signers
            .iter()
            .map(|s| format!("#\"{}\"", hex(s)))
            .collect();
        writeln!(
            o,
            "pub fn {}() -> Case {{\n  Case {{\n    before: {},\n    env: Env {{ rollup: #\"{}\", from: {}, to: {}, signers: [{}] }},\n    action: {},\n    after: {after},\n  }}\n}}\n",
            x.name,
            plutus::settlement(&x.before).aiken(),
            hex(&x.env.rollup),
            x.env.from,
            x.env.to,
            signers.join(", "),
            plutus::action(&x.action).aiken(),
        )
        .unwrap();
    }
    let w = worst_signature();
    writeln!(
        o,
        "/// A signature over a digest of zeros, the most work a verifier can meet.\npub const worst_key: ByteArray = #\"{}\"\n\npub const worst_sig: ByteArray = #\"{}\"\n",
        hex(&w.key),
        hex(&w.sig)
    )
    .unwrap();
    writeln!(
        o,
        "/// The first case's record as the bytes a node would store.\npub const deposit_before_cbor: ByteArray = #\"{}\"",
        hex(&plutus::settlement(&cases.0[0].before).cbor())
    )
    .unwrap();
    o
}

/// One test per case, so each has its own measured cost.
fn aiken_tests(cases: &Cases) -> String {
    let mut o = String::from(HEADER);
    o.push_str(
        "\nuse tesseract_l2/harness.{accepts, is_invalid, refuses}\nuse tesseract_l2/vectors\n\n",
    );
    for x in &cases.0 {
        let ok = x.before.apply(&x.env, &x.action).is_ok();
        let f = if ok { "accepts" } else { "refuses" };
        let fail = if ok { "" } else { " fail" };
        writeln!(
            o,
            "test {}(){fail} {{\n  {f}(vectors.{}())\n}}\n",
            x.name, x.name
        )
        .unwrap();
    }
    // A proof against a disallowed record also passes if the contract missed
    // the rule and merely got another root. These pin the verdict itself.
    for x in &cases.0 {
        if verdict(x) == Some(Outcome::Invalid) {
            writeln!(
                o,
                "test invalid_{}() {{\n  is_invalid(vectors.{}())\n}}\n",
                x.name.trim_start_matches("fraud_"),
                x.name
            )
            .unwrap();
        }
    }
    o.pop(); // no blank line at the end
    o
}

/// What the reference makes of the record a fraud proof is about.
fn verdict(x: &Case) -> Option<Outcome> {
    let Action::Fraud {
        batch,
        open,
        witness,
        ..
    } = &x.action
    else {
        return None;
    };
    let b = x.before.pending.iter().find(|b| b.number == *batch)?;
    let ctx = Settlement::context(b, &x.env.rollup);
    step(&open.pre, &ctx, &open.entry[32..], witness).ok()
}

/// A finalised state with withdrawals to both chains, for the Midnight
/// contract.
fn midnight() -> String {
    let mut c = Cases(vec![]);
    let (mut r, mut alice, _) = two_users(&mut c);
    let mut l = r.ledger.clone();
    let mut txs = vec![];
    for (chain, dest, amount) in [
        (CHAIN_MIDNIGHT, [0x3d; 32], 5 * ADA),
        (CHAIN_CARDANO, cardano_dest([0xa0; 28]), 6 * ADA),
        (CHAIN_MIDNIGHT, [0x3e; 32], 7 * ADA),
    ] {
        txs.push(alice.sign(&r.id, &l, &withdraw(0, chain, dest, amount)));
        l.accounts[0].nonce += 1;
    }
    r.commit(&txs);
    r.finalize();
    let s = &r.final_ledger.state;
    let mut o = String::from("{\n");
    write!(
        o,
        "  \"generated_by\": \"cargo run --release --bin vectors\",\n  \"batch\": {},\n  \"state_root\": \"{}\",\n  \"state\": {{\n    \"accounts_root\": \"{}\",\n    \"account_count\": {},\n    \"wd_root\": \"{}\",\n    \"wd_count\": {},\n    \"inbox_count\": {},\n    \"to_midnight\": {}\n  }},\n  \"withdrawals\": [\n",
        r.l1.finalized.number,
        hex(&s.root()),
        hex(&s.accounts_root),
        s.account_count,
        hex(&s.wd_root),
        s.wd_count,
        s.inbox_count,
        s.to_midnight
    )
    .unwrap();
    let ws: Vec<String> = r
        .final_ledger
        .withdrawals
        .iter()
        .map(|w| {
            let path: Vec<String> = r
                .final_ledger
                .withdrawal_path(w.index)
                .iter()
                .map(|h| format!("\"{}\"", hex(h)))
                .collect();
            format!(
                "    {{\n      \"index\": {},\n      \"chain\": {},\n      \"dest\": \"{}\",\n      \"amount\": {},\n      \"leaf\": \"{}\",\n      \"path\": [\n        {}\n      ]\n    }}",
                w.index,
                w.chain,
                hex(&w.dest),
                w.amount,
                hex(&w.leaf()),
                path.join(",\n        ")
            )
        })
        .collect();
    let (key, amount) = ([0xce; 32], 3 * ADA);
    write!(
        o,
        "{}\n  ],\n  \"return\": {{\n    \"rollup\": \"{}\",\n    \"index\": 1,\n    \"key\": \"{}\",\n    \"amount\": {amount},\n    \"digest\": \"{}\"\n  }}\n}}\n",
        ws.join(",\n"),
        hex(&r.id),
        hex(&key),
        hex(&return_digest(&r.id, 1, &key, amount)),
    )
    .unwrap();
    o
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let check = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => false,
        ["check"] => true,
        _ => {
            eprintln!("usage: vectors [check]");
            return ExitCode::from(2);
        }
    };
    let cases = cases();
    let steps: u32 = wots::digits(&[0; 16]).iter().map(|d| 15 - d).sum();
    println!("worst-case WOTS+ verification: {steps} chain steps");
    println!("redeemer bytes:");
    for x in &cases.0 {
        if x.before.apply(&x.env, &x.action).is_ok() {
            println!(
                "  {:28} {:6}  record {:5}",
                x.name,
                plutus::action(&x.action).cbor().len(),
                plutus::settlement(&x.before).cbor().len()
            );
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut stale = false;
    for (file, text) in [
        ("cardano/lib/tesseract_l2/vectors.ak", aiken(&cases)),
        ("cardano/lib/tesseract_l2/cases.ak", aiken_tests(&cases)),
        ("midnight/vectors/exit.json", midnight()),
    ] {
        let p = root.join(file);
        if check {
            if std::fs::read_to_string(&p).ok().as_deref() != Some(&text) {
                eprintln!("{file} is stale: run `cargo run --release --bin vectors`");
                stale = true;
            }
        } else {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
        }
    }
    if stale {
        return ExitCode::FAILURE;
    }
    println!("{} cases", cases.0.len());
    ExitCode::SUCCESS
}
