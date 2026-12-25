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
use tesseract_l2::key;
use tesseract_l2::mldsa::{self, AccountKey, Proof};
use tesseract_l2::plutus;
use tesseract_l2::settlement::{
    demand_place, entry, fraud_place, Action, Asked, Batches, Env, Funds, Notice, Settlement,
    StepOpening, MAX_ENTRY, MAX_PENDING,
};
use tesseract_l2::sim::{cardano_dest, Forced, Rollup, User, MINUTE, SEQUENCER};
use tesseract_l2::state::*;
use tesseract_l2::watcher::{self, Built};

const ADA: u64 = 1_000_000;

/// Transfers in a commit whose redeemer leaves about 2,000 of a Cardano
/// transaction's 16,384 bytes for everything else.
const FULL_BATCH: usize = 820;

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

/// `env`, also showing that `needs` was signed.
fn signed(env: &Env, needs: &Needs) -> Env {
    let mut env = env.clone();
    if let Needs::Signature { key, digest } = needs {
        env.shown.push(mldsa::fact(key, digest));
    }
    env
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
    let b = Built {
        entries,
        ..Built::default()
    };
    r.post_as(&r.env(), b, post)
        .expect("posting is not checked");
    r.proof().expect("a bad batch")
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
    let (mut r, alice, bob) = two_users(&mut c);

    // One batch with every kind of record.
    let exit = bob.force(
        &r.id,
        &r.ledger,
        &withdraw(1, CHAIN_CARDANO, cardano_dest([0xb0; 28]), 7 * ADA),
    );
    let mut q = twin(&r);
    q.inbox = r.inbox.clone();
    let f = q.force_as(&r.env(), &exit).expect("force");
    let env = q.env();
    c.add("force", &r, &env, &f);
    c.add("force_unsigned", &r, &r.env(), &f);
    // Each part of the message is signed.
    for (name, at) in [("key", 1), ("nonce", 33), ("record", FORCED + 1)] {
        let mut t = exit.clone();
        t.msg[at] ^= 1;
        c.add(
            &format!("force_other_{name}"),
            &r,
            &env,
            &r.force_action(&t),
        );
    }
    // Signed all the same, but a deposit in the inbox would make money.
    for (name, kind) in [("as_deposit", 0), ("of_kind_2", 2)] {
        let mut t = exit.clone();
        t.msg[0] = kind;
        c.add(&format!("force_{name}"), &r, &env, &r.force_action(&t));
    }
    for (name, n) in [
        ("nothing", 0),
        ("longest", MAX_RECORD),
        ("too_long", MAX_RECORD + 1),
    ] {
        let t = Forced::new(&bob.key, &r.id, 0, &vec![7; n]);
        let key = bob.key.commitment();
        let env = signed(
            &r.env(),
            &Needs::Signature {
                key,
                digest: t.digest,
            },
        );
        c.add(&format!("force_{name}"), &r, &env, &r.force_action(&t));
    }
    r.force(&exit);
    r.force(&Forced::new(&bob.key, &r.id, 0, &[1, 2, 3])); // junk: a no-op
    r.force(&exit); // spent nonce: a no-op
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
    let b = singly(&mut r, &txs);
    assert_eq!((b.dropped, b.entries.len()), (0, 10));
    let commit = r.commit_action(&b.entries, &r.ledger.state);
    c.run("commit_mixed", &mut r, &commit);
    r.posted.push_back(b.clone());

    // Every step of it, convicted with a true witness: refused, because the
    // step is right. This runs the whole transition for each kind.
    let batch = r.batches.live[0].clone();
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
            batch: r.batches.open(2).unwrap(),
            before: None,
            step: i as u64,
            open: Box::new(StepOpening::new(&b.entries, i, l.state.clone())),
            witnesses: vec![l.witness(&ctx, rec, &r.inbox)],
            notice: None,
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

    // Forced transactions that do nothing: a byte too many, another key than
    // the sender's, a nonce to come, a sender that does not exist, and one that
    // overspends.
    for name in ["longer", "stranger", "early", "ghost", "overspent"] {
        let (mut q, alice, bob) = two_users(&mut c);
        let from = if name == "ghost" { 2 } else { 0 };
        let amount = if name == "overspent" { 200 * ADA } else { ADA };
        let short = Record::Transfer {
            from,
            to: 1,
            amount,
        }
        .encode();
        let mut sent = short.clone();
        if name == "longer" {
            sent.push(0);
        }
        let key = if name == "stranger" {
            &bob.key
        } else {
            &alice.key
        };
        q.force(&Forced::new(key, &q.id, u64::from(name == "early"), &sent));
        let pre = q.ledger.clone();
        q.commit(&[]);
        assert_eq!(q.ledger.accounts, pre.accounts);
        let ctx = Settlement::context(&q.batches.live[0], &q.id);
        // With the accounts it would need opened all the same.
        let mut w = pre.witness(&ctx, &short, &q.inbox);
        let inbox = pre.witness(&ctx, &[0], &q.inbox);
        (w.msg, w.msg_path) = (inbox.msg, inbox.msg_path);
        let a = Action::Fraud {
            batch: q.batches.open(2).unwrap(),
            before: None,
            step: 0,
            open: Box::new(StepOpening::new(&q.posted[0].entries, 0, pre.state.clone())),
            witnesses: vec![w],
            notice: None,
        };
        c.add(&format!("no_fraud_inbox_{name}"), &q, &q.env(), &a);
    }

    // A forced transaction counts even after its sender has used up the quota
    // of the batch.
    {
        let (mut q, alice, _) = two_users(&mut c);
        let pay = Record::Transfer {
            from: 0,
            to: 1,
            amount: ADA,
        };
        let mut l = q.ledger.clone();
        let mut all = vec![];
        for _ in 0..QUOTA {
            all.push(alice.sign(&q.id, &l, &pay));
            l.accounts[0].nonce += 1;
        }
        q.force(&alice.force(&q.id, &l, &pay));
        all.push((Record::Inbox.encode(), vec![]));
        let base = q.ledger.clone();
        let ctx = q.next_context();
        let mut b = Built::default();
        for x in all {
            let one = watcher::build(&mut q.ledger, &ctx, &q.inbox, &[x]);
            b.entries.extend(one.entries);
            b.dropped += one.dropped;
        }
        assert_eq!((b.dropped, b.entries.len()), (0, QUOTA as usize + 1));
        assert_eq!(q.ledger.accounts[0].balance, 100 * ADA - (QUOTA + 1) * ADA);
        let commit = q.commit_action(&b.entries, &q.ledger.state);
        q.submit(&commit).expect("commit");
        // The last transaction the quota allows, then the forced one.
        let mut l = base;
        for i in 0..=QUOTA {
            let rec = &b.entries[i as usize][32..];
            if i + 1 >= QUOTA {
                let honest = Action::Fraud {
                    batch: q.batches.open(2).unwrap(),
                    before: None,
                    step: i,
                    open: Box::new(StepOpening::new(&b.entries, i as usize, l.state.clone())),
                    witnesses: vec![l.witness(&ctx, rec, &q.inbox)],
                    notice: None,
                };
                let name = if i < QUOTA {
                    "quota_last"
                } else {
                    "inbox_past_quota"
                };
                c.add(&format!("no_fraud_{name}"), &q, &q.env(), &honest);
            }
            l.apply(&ctx, rec, &q.inbox);
        }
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
            "small_open",
            Record::Open {
                from: 0,
                key: [1; 32],
                amount: MIN_AMOUNT - 1,
            }
            .encode(),
        ),
        ("empty_inbox", vec![0]),
        ("malformed", vec![1, 2, 3]),
        ("cut_short", far.encode()[..10].to_vec()),
        ("kind_6", vec![6; 36]),
        ("kind_7", vec![7; 36]),
        ("wide_inbox", vec![8, 1]),
        ("wide_rotate", [vec![5 | 8], vec![0; 36]].concat()),
        ("wide_amount", [vec![1 | 9 << 3], vec![0; 15]].concat()),
        ("wide_withdraw", [vec![3 | 9 << 3], vec![0; 40]].concat()),
    ] {
        let (mut q, _, _) = two_users(&mut c);
        let post = q.ledger.state.clone();
        let proof = convict(&mut q, vec![entry(&post.root(), &rec)], post);
        c.run(&format!("fraud_{name}"), &mut q, &proof);
    }
    {
        // The 17th transaction of an account in one batch.
        let (mut q, alice, _) = two_users(&mut c);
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
        witnesses,
        ..
    } =
        &c.0.iter()
            .find(|x| x.name == "no_fraud_transfer")
            .unwrap()
            .action
    else {
        unreachable!()
    };
    let (n, step, open, witness) = (n.clone(), *step, open.clone(), witnesses[0].clone());
    for (name, w) in [
        (
            "poor_sender",
            Witness {
                from: Account {
                    balance: 0,
                    ..witness.from.clone()
                },
                ..witness.clone()
            },
        ),
        (
            "rich_receiver",
            Witness {
                to: Account {
                    balance: u64::MAX,
                    ..witness.to.clone()
                },
                ..witness.clone()
            },
        ),
        (
            "short_path",
            Witness {
                to_path: witness.to_path[1..].to_vec(),
                ..witness.clone()
            },
        ),
    ] {
        let a = Action::Fraud {
            batch: n.clone(),
            before: None,
            step,
            open: open.clone(),
            witnesses: vec![w],
            notice: None,
        };
        c.add(&format!("no_fraud_{name}"), &r, &r.env(), &a);
    }

    // Signatures on demand.
    for step in [4, 7] {
        let a = r.batches.demand(2, (step, 0), None).unwrap();
        let env = r.env();
        c.add(&format!("demand_{step}"), &r, &env, &a);
        r.demand_as(&env, 2, (step, 0), None).expect("demand");
    }
    let env = r.env();
    let d = r.batches.clone();
    let ask = |i, j| d.demand(2, (i, j), None).unwrap();
    c.add("demand_twice", &r, &env, &ask(4, 0));
    c.add("demand_no_such_step", &r, &env, &ask(10, 0));
    c.add("demand_no_such_place", &r, &env, &ask(5, GROUP as u64));
    let ((good, needs), (other, _)) = (
        r.answer_action(2, (4, 0)).unwrap(),
        r.answer_action(2, (7, 0)).unwrap(),
    );
    c.add("answer_unsigned", &r, &env, &good);
    let env = signed(&env, &needs);
    c.add("answer_borrowed", &r, &env, &other);
    let late = Env {
        to: d.asked(2, (4, 0)).unwrap().deadline + 1,
        ..env.clone()
    };
    c.add("answer_late", &r, &late, &good);
    // Another deadline than the one demanded.
    let mut lax = good.clone();
    if let Action::Answer { asked, .. } = &mut lax {
        asked.deadline += 1;
    }
    c.add("answer_lax", &r, &env, &lax);
    c.add("answer", &r, &env, &good);
    let first = d.timeout(2, (4, 0)).unwrap();
    let due = d.asked(2, (7, 0)).unwrap().deadline;
    r.answer_as(&env, 2, (4, 0)).expect("answer");
    c.add("answer_again", &r, &env, &good);
    let after = |t: u64| Env {
        from: t,
        to: t + MINUTE,
        ..env.clone()
    };
    let close = r.batches.live[0].committed_at + r.l1.params.window;
    c.add(
        "finalize_open_challenge",
        &r,
        &after(close + 1),
        &r.batches.finalize().unwrap(),
    );
    let d = r.batches.clone();
    // Only step 7 has an open one, so the others are made up from it.
    let expire = |i| {
        let mut a = d.timeout(2, (7, 0)).unwrap();
        if let Action::Timeout { step, path, .. } = &mut a {
            (*step, *path) = (i, d.place(2, (i, 0)).unwrap());
        }
        a
    };
    c.add("timeout_early", &r, &after(due), &expire(7));
    c.add("timeout_answered", &r, &after(due + 1), &expire(4));
    c.add("timeout_stale_batch", &r, &after(due + 1), &first);
    c.add("timeout_undemanded", &r, &after(due + 1), &expire(5));
    let mut hasty = expire(7);
    if let Action::Timeout { asked, .. } = &mut hasty {
        asked.deadline -= 5;
    }
    c.add("timeout_hasty", &r, &after(due - 1), &hasty);
    c.add("timeout", &r, &after(due + 1), &expire(7));
    let env = r.env();
    let before = r.l1.clone();
    let a = r.answer_as(&env, 2, (7, 0));
    let a = a.expect("answer");
    c.0.push(Case {
        name: "answer_withdraw".into(),
        before,
        env,
        action: a,
    });
    let last = r.batches.clone();
    let end = last.finalize().unwrap();
    c.add("finalize_early", &r, &after(close), &end);
    r.now = close + 1;
    let env = r.env();
    c.add("finalize", &r, &env, &end);
    r.finalize_as(&env).expect("finalise");
    c.add("finalize_again", &r, &env, &end);
    c.add(
        "demand_final",
        &r,
        &after(close - MINUTE),
        &last.demand(2, (5, 0), None).unwrap(),
    );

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

    groups(&mut c);
    pending(&mut c);
    bonds(&mut c);
    largest_proof(&mut c);
    returns(&mut c);

    // As many transfers as fit one Cardano transaction.
    let (q, full) = transfers(FULL_BATCH);
    c.add("commit_full", &q, &q.env(), &full);

    // Who may commit, and the inbox rule.
    let post = r.ledger.state.clone();
    let es = [entry(&post.root(), &[9])];
    let any = r.commit_action(&es, &post);
    let nobody = Env {
        signers: vec![],
        ..r.env()
    };
    let stale = r.l1.progress_at + r.l1.params.stale;
    let early = Env {
        from: stale - 1,
        to: stale + MINUTE,
        signers: vec![STAND_IN],
        ..r.env()
    };
    c.add("commit_stranger", &r, &early, &any);
    let late = Env {
        from: stale,
        to: stale + MINUTE,
        ..nobody
    };
    c.add("commit_unsigned_when_stale", &r, &late, &any);
    let late = Env {
        signers: vec![STAND_IN],
        ..late
    };
    c.add("commit_stranger_when_stale", &r, &late, &any);
    r.deposit([0xcb; 32], 3 * ADA);
    c.run("commit_may_skip_once", &mut r, &any);
    let next = r.commit_action(&es, &post);
    c.add("commit_must_consume", &r, &r.env(), &next);
    let mut wrong = post.clone();
    wrong.wd_count += 1;
    let other = r.commit_action(&es, &wrong);
    c.add("commit_other_post", &r, &r.env(), &other);
    c
}

/// Returns from Midnight: 7 ada went there in a final batch, 6 more in one
/// that is not final yet.
fn returns(c: &mut Cases) {
    let (mut r, alice, _) = two_users(c);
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
    // A path of another length than the attestor's tree has levels.
    let path = |f: &dyn Fn(&mut Vec<u8>)| {
        let mut sigs = sigs.clone();
        f(&mut sigs[2]);
        with(sigs)
    };
    let shorter = path(&|s| s.truncate(s.len() - 16));
    let longer = path(&|s| s.extend([0; 16]));
    let ragged = path(&|s| s.push(0));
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
        ("return_path_shorter", &env, shorter),
        ("return_path_longer", &env, longer),
        ("return_path_ragged", &env, ragged),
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
    let commit = r.commit_action(&b.entries, &r.ledger.state);
    c.run("commit_return", &mut r, &commit);
}

/// `records` as one step each, where `Rollup::build` would share them.
fn singly(r: &mut Rollup, records: &[(Vec<u8>, Vec<u8>)]) -> Built {
    let waiting = r.l1.inbox_len - r.ledger.state.inbox_count;
    let mut all = vec![(Record::Inbox.encode(), vec![]); waiting as usize];
    all.extend_from_slice(records);
    let ctx = r.next_context();
    let mut out = Built::default();
    for x in all {
        let b = watcher::build(&mut r.ledger, &ctx, &r.inbox, &[x]);
        out.entries.extend(b.entries);
        out.sigs.extend(b.sigs);
        out.dropped += b.dropped;
    }
    out
}

/// Steps of several records.
fn groups(c: &mut Cases) {
    let (mut r, mut alice, bob) = two_users(c);
    let new = AccountKey::from_seed(&[0x4e; 32]);
    let pay = |from: u32, amount| Record::Transfer {
        from,
        to: 1 - from,
        amount,
    };
    let recs = [
        pay(0, 10 * ADA),
        pay(1, 55 * ADA), // more than Bob had before Alice's
        Record::Rotate {
            from: 0,
            key: new.commitment(),
        },
        pay(0, 3 * ADA),
        withdraw(1, CHAIN_MIDNIGHT, [0x3d; 32], 2 * ADA),
        Record::Open {
            from: 0,
            key: [0xda; 32],
            amount: 4 * ADA,
        },
    ];
    let ctx = r.next_context();
    let mut l = r.ledger.clone();
    let mut txs = vec![];
    let old_key = alice.key.commitment();
    for (i, rec) in recs.iter().enumerate() {
        let bytes = rec.encode();
        if i == 3 {
            alice.key = AccountKey::from_seed(&[0x4e; 32]);
        }
        let who = if rec.sender() == Some(0) {
            &alice
        } else {
            &bob
        };
        txs.push(who.sign(&r.id, &l, rec));
        assert_ne!(l.apply(&ctx, &bytes, &r.inbox), Outcome::Invalid);
    }
    let raw = |recs: &[Record]| recs.iter().flat_map(Record::encode).collect::<Vec<u8>>();

    // Steps that are not allowed, each posted alone.
    let ghost = [
        recs[5].clone(),
        Record::Transfer {
            from: 2,
            to: 0,
            amount: ADA,
        },
    ];
    let seven = [&[pay(0, ADA)][..], &recs].concat();
    for (name, records) in [
        ("group_overspend_first", raw(&[pay(1, 55 * ADA), pay(0, 9)])),
        (
            "group_overspend_last",
            raw(&[&recs[..5], &[pay(0, 200 * ADA)]].concat()),
        ),
        ("group_of_seven", raw(&seven)),
        ("group_newcomer_sends", raw(&ghost)),
        ("group_inbox_first", raw(&[Record::Inbox, pay(0, ADA)])),
        ("group_inbox_last", raw(&[pay(0, ADA), Record::Inbox])),
        ("group_then_junk", [raw(&recs[..2]), vec![7]].concat()),
    ] {
        let (mut q, _, _) = two_users(c);
        q.deposit([0xcc; 32], 3 * ADA);
        let post = q.ledger.state.clone();
        let proof = convict(&mut q, vec![entry(&post.root(), &records)], post);
        c.run(&format!("fraud_{name}"), &mut q, &proof);
    }
    {
        let (mut q, _, _) = two_users(c);
        let mut post = q.ledger.state.clone();
        post.wd_root = [0x66; 32];
        let proof = convict(&mut q, vec![entry(&post.root(), &raw(&recs))], post);
        c.run("fraud_group", &mut q, &proof);
    }

    let base = r.ledger.clone();
    let b = r.build(&txs);
    assert_eq!((b.dropped, b.entries.len(), b.sigs[0].len()), (0, 1, GROUP));
    let post = r.ledger.state.clone();
    let mut long = b.entries[0].clone();
    long.resize(MAX_ENTRY + 1, 0);
    let over = r.commit_action(&[long, b.entries[0].clone()], &post);
    c.add("commit_long_entry", &r, &r.env(), &over);
    let mut edge = b.entries[0].clone();
    edge.resize(MAX_ENTRY, 0);
    let at = r.commit_action(&[edge, b.entries[0].clone()], &post);
    c.add("commit_longest_entry", &r, &r.env(), &at);
    // A second step, of one record.
    let mut l = r.ledger.clone();
    let one = alice.sign(&r.id, &l, &pay(0, ADA));
    l.apply(&ctx, &one.0, &r.inbox);
    let mut b = b;
    b.entries.push(entry(&l.state.root(), &one.0));
    b.sigs.push(vec![one.1]);
    let commit = r.commit_action(&b.entries, &l.state);
    c.run("commit_group", &mut r, &commit);
    r.ledger = l;
    r.posted.push_back(b.clone());

    let (_, ws) = base.clone().apply_step(&ctx, &b.entries[0][32..], &r.inbox);
    let opened = r.batches.open(2).unwrap();
    let fraud = |ws: Vec<Witness>| Action::Fraud {
        batch: opened.clone(),
        before: None,
        step: 0,
        open: Box::new(StepOpening::new(&b.entries, 0, base.state.clone())),
        witnesses: ws,
        notice: None,
    };
    let env = r.env();
    c.add("no_fraud_group", &r, &env, &fraud(ws.clone()));
    c.add("no_fraud_group_cut", &r, &env, &fraud(ws[..5].to_vec()));
    let mut swapped = ws.clone();
    swapped.swap(0, 3);
    c.add("no_fraud_group_swapped", &r, &env, &fraud(swapped));

    for at in [(0, 0), (0, 1), (0, 3), (0, 5), (1, 3)] {
        r.demand(2, at).expect("demand");
    }
    let env = r.env();
    let answer = |at| r.answer_action(2, at).unwrap();
    let ((_, first), (_, moved)) = (answer((0, 0)), answer((0, 3)));
    let Needs::Signature { digest, .. } = moved else {
        panic!("a payment needs a signature");
    };
    let old = Needs::Signature {
        key: old_key,
        digest,
    };
    for (name, at, other) in [
        ("first", (0, 0), None),
        ("second", (0, 1), None),
        ("after_rotate", (0, 3), None),
        ("last", (0, 5), None),
        ("nothing_there", (1, 3), None),
        ("old_key", (0, 3), Some(&old)),
        ("neighbour", (0, 1), Some(&first)),
        ("earlier_one", (0, 3), Some(&first)),
    ] {
        let (a, needs) = answer(at);
        let env = signed(&env, other.unwrap_or(&needs));
        c.add(&format!("answer_group_{name}"), &r, &env, &a);
    }
    // The right signature for another place than the one demanded.
    let (mut a, needs) = answer((0, 0));
    let there = (0, 5);
    if let Action::Answer { asked, path, .. } = &mut a {
        *asked = r.batches.asked(2, there).unwrap();
        *path = r.batches.place(2, there).unwrap();
    }
    c.add("answer_group_misplaced", &r, &signed(&env, &needs), &a);

    // A demand on a step that is not made of records cannot be met.
    let (mut q, _, _) = two_users(c);
    let post = q.ledger.state.clone();
    let junk = Built {
        entries: vec![entry(&post.root(), &[raw(&recs[..1]), vec![7]].concat())],
        ..Built::default()
    };
    q.post_as(&q.env(), junk, post).unwrap();
    q.demand(2, (0, 1)).unwrap();
    let (a, needs) = q.answer_action(2, (0, 1)).unwrap();
    assert_eq!(needs, Needs::Everything);
    c.add("answer_group_junk", &q, &signed(&q.env(), &first), &a);
}

/// Several batches waiting at once.
fn pending(c: &mut Cases) {
    let (mut r, alice, _) = two_users(c);
    // The next batches take the last place and the first ones.
    r.l1.tip.number = MAX_PENDING - 2;
    r.l1.finalized.tip.number = MAX_PENDING - 2;
    let first = MAX_PENDING - 1;
    let pay = Record::Transfer {
        from: 0,
        to: 1,
        amount: ADA,
    };
    for _ in 0..2 {
        let tx = alice.sign(&r.id, &r.ledger, &pay);
        r.commit(&[tx]);
    }
    let good = r.ledger.state.clone();
    for i in 1..3 {
        let bad = State {
            accounts_root: [i; 32],
            ..good.clone()
        };
        let b = Built {
            entries: vec![entry(&bad.root(), &pay.encode())],
            ..Built::default()
        };
        r.post_as(&r.env(), b, bad).unwrap();
    }
    let proof = r.proof().expect("fraud");
    let with = |a: &Action, other: Option<u64>| {
        let mut a = a.clone();
        if let Action::Fraud { before, .. } | Action::Timeout { before, .. } = &mut a {
            *before = other.map(|n| r.batches.open(n).unwrap());
        }
        a
    };
    let env = r.env();
    c.add("fraud_in_the_middle", &r, &env, &proof);
    for (name, other) in [
        ("fraud_before_missing", None),
        ("fraud_before_too_old", Some(first)),
        ("fraud_before_itself", Some(first + 2)),
    ] {
        c.add(name, &r, &env, &with(&proof, other));
    }
    let mut a = proof.clone();
    if let Action::Fraud { before, .. } = &mut a {
        before.as_mut().unwrap().batch.tip.post_root = [0x66; 32];
    }
    c.add("fraud_before_made_up", &r, &env, &a);
    // The oldest was built on a final batch, not on a pending one.
    let mut q = demanded(&r, first);
    q.now += q.l1.params.response + 2 * MINUTE;
    let due = q.batches.timeout(first, (0, 0)).unwrap();
    c.add("timeout_oldest", &q, &q.env(), &due);
    let named = with(&due, Some(first + 1));
    c.add("timeout_before_named", &q, &q.env(), &named);
    let mut q = demanded(&r, first + 1);
    q.now += q.l1.params.response + 2 * MINUTE;
    let due = q.batches.timeout(first + 1, (0, 0)).unwrap();
    c.add("timeout_second", &q, &q.env(), &due);
    c.add("timeout_before_missing", &q, &q.env(), &with(&due, None));

    let old = r.batches.clone();
    let env = Env {
        from: r.now + r.l1.params.window * 2,
        to: r.now + r.l1.params.window * 2,
        ..r.env()
    };
    let end = |batches: &Batches, n| Action::Finalize {
        batch: batches.open(n).unwrap(),
    };
    c.add("finalize_first", &r, &env, &end(&old, first));
    c.add("finalize_second", &r, &env, &end(&old, first + 1));
    // Another path, and a batch altered on the way.
    let mut a = old.demand(first, (0, 0), None).unwrap();
    if let Action::Demand { batch, .. } = &mut a {
        batch.path = old.open(first + 1).unwrap().path;
    }
    c.add("demand_other_path", &r, &r.env(), &a);
    let mut a = old.demand(first, (0, 0), None).unwrap();
    if let Action::Demand { batch, .. } = &mut a {
        batch.batch.steps += 1;
    }
    c.add("demand_altered_batch", &r, &r.env(), &a);

    // Dropped batches are gone, though their leaves are still there.
    r.submit(&proof).expect("fraud");
    let ask = |n| old.demand(n, (0, 0), None).unwrap();
    c.add("demand_dropped", &r, &r.env(), &ask(first + 2));
    r.ledger.state = good.clone();
    let next = r.commit_action(&[entry(&good.root(), &pay.encode())], &good);
    let mut empty = next.clone();
    if let Action::Commit { old, .. } = &mut empty {
        *old = tesseract_l2::smt::empty_leaf();
    }
    c.add("commit_place_not_empty", &r, &r.env(), &empty);
    r.l1.bond = r.l1.params.bond;
    c.run("commit_over_dropped", &mut r, &next);
    c.add("demand_replaced", &r, &r.env(), &ask(first + 2));

    // Every place taken.
    r.l1.finalized.tip.number = r.l1.tip.number - MAX_PENDING;
    let next = r.commit_action(&[entry(&good.root(), &pay.encode())], &good);
    c.add("commit_no_place", &r, &r.env(), &next);
    r.l1.finalized.tip.number += 1;
    c.add("commit_last_place", &r, &r.env(), &next);
}

const STAND_IN: [u8; 28] = [0x51; 28];
const WATCHER: [u8; 28] = [0x3a; 28];

/// Who loses what, and who gets it.
fn bonds(c: &mut Cases) {
    let (mut r, alice, _) = two_users(c);
    let by = |r: &Rollup, who: &[[u8; 28]]| Env {
        signers: who.to_vec(),
        ..r.env()
    };
    let env = r.env();
    c.add("bond", &r, &env, &Action::Bond { amount: MIN_AMOUNT });
    let less = MIN_AMOUNT - 1;
    c.add("bond_too_small", &r, &env, &Action::Bond { amount: less });
    c.add("unbond", &r, &env, &Action::Unbond);
    c.add("unbond_stranger", &r, &by(&r, &[WATCHER]), &Action::Unbond);
    let pay = Record::Transfer {
        from: 0,
        to: 1,
        amount: ADA,
    };
    let tx = alice.sign(&r.id, &r.ledger, &pay);
    let before = r.ledger.clone();
    let built = r.build(&[tx]);
    let post = r.ledger.state.clone();
    let commit = r.commit_action(&built.entries, &post);
    let bond = r.l1.bond;
    for (name, bond) in [
        ("commit_short_bond", bond - 1),
        ("commit_exact_bond", bond),
        ("commit_large_bond", bond + 1),
    ] {
        r.l1.bond = bond;
        c.add(name, &r, &env, &commit);
    }
    r.l1.bond = 0;
    c.add("unbond_nothing", &r, &env, &Action::Unbond);
    // Short of a whole bond, the reverter gets half of what there is.
    let bad = State {
        accounts_root: [0x66; 32],
        ..post.clone()
    };
    let wrong = Built {
        entries: vec![entry(&bad.root(), &pay.encode())],
        ..Built::default()
    };
    r.l1.bond = bond;
    r.post_as(&env, wrong.clone(), bad.clone()).unwrap();
    c.add("unbond_waiting", &r, &r.env(), &Action::Unbond);
    let proof = r.noticed_proof(WATCHER).expect("fraud");
    for (name, bond) in [
        ("fraud_no_bond_left", 0),
        ("fraud_some_bond_left", bond - 3),
        ("fraud_more_bond_left", bond + 3),
    ] {
        r.l1.bond = bond;
        c.add(name, &r, &by(&r, &[STAND_IN]), &proof);
    }
    r.l1.bond = bond;
    c.add("fraud_unsigned", &r, &by(&r, &[]), &proof);
    notices(c, &r, &proof);

    // The same by someone who steps in for a silent sequencer.
    let (mut r, _, _) = two_users(c);
    r.now += r.l1.params.stale;
    let env = by(&r, &[STAND_IN]);
    r.post_as(&env, wrong, bad).unwrap();
    r.posted[0].sigs = vec![vec![vec![]]];
    let proof = r.noticed_proof(WATCHER).expect("fraud");
    c.add("fraud_stand_in", &r, &by(&r, &[STAND_IN]), &proof);
    r.l1.bond = 0;
    c.add("fraud_stand_in_alone", &r, &by(&r, &[WATCHER]), &proof);
    r.l1.bond = bond;
    c.add(
        "fraud_no_notice_stand_in",
        &r,
        &r.env(),
        &r.proof().unwrap(),
    );
    demand_notices(c, r);

    let (mut r, _, _) = two_users(c);
    r.now += r.l1.params.stale;
    let env = by(&r, &[STAND_IN]);
    r.ledger = before;
    r.ledger
        .apply_step(&r.next_context(), &built.entries[0][32..], &r.inbox);
    c.add("commit_stand_in", &r, &env, &commit);
    r.post_as(&env, built, post).unwrap();
    r.demand(2, (0, 0)).unwrap();
    let env = by(&r, &[WATCHER]);
    let (a, needs) = r.answer_action(2, (0, 0)).unwrap();
    c.add("answer_stand_in", &r, &signed(&env, &needs), &a);
    r.answer_as(&env, 2, (0, 0)).unwrap();
    r.now += r.l1.params.window + MINUTE;
    let end = r.batches.finalize().unwrap();
    c.add("finalize_stand_in", &r, &by(&r, &[WATCHER]), &end);
}

/// What a proof with a notice pays, and which notices are good for nothing.
/// `r` waits with batch 2 wrong in step 0, and `proof` is `WATCHER`'s.
fn notices(c: &mut Cases, r: &Rollup, proof: &Action) {
    let env = r.env();
    let with = |f: &dyn Fn(&mut Notice)| {
        let mut a = proof.clone();
        let Action::Fraud { notice, .. } = &mut a else {
            unreachable!()
        };
        f(notice.as_mut().unwrap());
        (a, notice_of(proof).at + r.l1.params.notice)
    };
    let (same, from) = with(&|_| {});
    let at = |from| Env {
        from,
        to: from + MINUTE,
        ..env.clone()
    };
    c.add("fraud_no_notice", r, &env, &r.proof().unwrap());
    c.add("fraud_notice_just_old_enough", r, &at(from), &same);
    c.add("fraud_notice_too_new", r, &at(from - 1), &same);
    let hidden = Env {
        shown: vec![],
        ..env.clone()
    };
    c.add("fraud_notice_not_shown", r, &hidden, &same);
    // A copier can change none of it.
    c.add(
        "fraud_other_owner",
        r,
        &env,
        &with(&|n| n.owner = STAND_IN).0,
    );
    c.add("fraud_other_time", r, &env, &with(&|n| n.at -= 1).0);
    c.add("fraud_other_salt", r, &env, &with(&|n| n.salt[0] ^= 1).0);
    // One who gives notice on seeing the proof is too late.
    let mut q = twin(r);
    let copied = Notice::hash(
        &STAND_IN,
        &q.batches.live[0].steps_root,
        fraud_place(0),
        &[7; 32],
    );
    let copy = with(&|n| {
        *n = Notice {
            owner: STAND_IN,
            at: env.to,
            salt: [7; 32],
        }
    });
    q.tokens.push(Notice::token(env.to, &copied));
    q.now += MINUTE;
    c.add("fraud_copied", &q, &q.env(), &copy.0);
    // Notice of another step, of a demand, or of another batch.
    for (name, place, root) in [
        ("fraud_notice_other_step", fraud_place(1), None),
        ("fraud_notice_of_demand", demand_place(0, 0), None),
        ("fraud_notice_other_batch", fraud_place(0), Some([1; 32])),
    ] {
        let mut q = twin(r);
        let root = root.unwrap_or(q.batches.live[0].steps_root);
        let n = notice_of(proof);
        let hash = Notice::hash(&n.owner, &root, place, &n.salt);
        q.tokens.push(Notice::token(n.at, &hash));
        q.tokens.remove(0);
        c.add(name, &q, &q.env(), proof);
    }
}

fn notice_of(a: &Action) -> Notice {
    let (Action::Fraud { notice, .. } | Action::Demand { notice, .. }) = a else {
        panic!("no notice goes with this");
    };
    notice.clone().expect("it has one")
}

/// The same for demands. `r` waits with batch 2.
fn demand_notices(c: &mut Cases, mut r: Rollup) {
    let notice = r.notice(WATCHER, (2, demand_place(0, 0)));
    let by = |r: &Rollup, who: &[[u8; 28]]| Env {
        signers: who.to_vec(),
        ..r.env()
    };
    let ask = |r: &Rollup, n: Option<&Notice>| r.batches.demand(2, (0, 0), n.cloned()).unwrap();
    let env = by(&r, &[STAND_IN]);
    c.add("demand_noticed", &r, &env, &ask(&r, Some(&notice)));
    c.add("demand_no_notice", &r, &env, &ask(&r, None));
    c.add("demand_unsigned", &r, &by(&r, &[]), &ask(&r, None));
    let early = Env {
        from: notice.at + r.l1.params.notice - 1,
        to: notice.at + r.l1.params.notice,
        ..env.clone()
    };
    c.add("demand_notice_too_new", &r, &early, &ask(&r, Some(&notice)));
    let other = r.batches.demand(2, (0, 1), Some(notice.clone())).unwrap();
    c.add("demand_notice_other_record", &r, &env, &other);
    let fraud = r.notice(WATCHER, (2, fraud_place(0)));
    c.add(
        "demand_notice_of_fraud",
        &r,
        &r.env(),
        &ask(&r, Some(&fraud)),
    );

    for (name, notice) in [
        ("timeout_noticed", Some(notice)),
        ("timeout_no_notice", None),
    ] {
        let mut q = twin(&r);
        q.demand_as(&by(&r, &[STAND_IN]), 2, (0, 0), notice)
            .unwrap();
        q.now += q.l1.params.response + 2 * MINUTE;
        let due = q.batches.timeout(2, (0, 0)).unwrap();
        c.add(name, &q, &q.env(), &due);
        c.add(&format!("{name}_unsigned"), &q, &by(&q, &[]), &due);
        for (what, f) in [
            ("other_payee", (|a| a.by = SEQUENCER) as fn(&mut Asked)),
            ("other_reward", |a| a.noticed = !a.noticed),
        ] {
            let mut a = due.clone();
            if let Action::Timeout { asked, .. } = &mut a {
                f(asked);
            }
            c.add(&format!("{name}_{what}"), &q, &q.env(), &a);
        }
    }
}

/// `r` again, to go another way from here.
fn twin(r: &Rollup) -> Rollup {
    Rollup {
        now: r.now,
        l1: r.l1.clone(),
        batches: r.batches.clone(),
        tokens: r.tokens.clone(),
        ..Rollup::default()
    }
}

/// `r` after a demand of the first signature of batch `n`.
fn demanded(r: &Rollup, n: u64) -> Rollup {
    let mut q = twin(r);
    q.demand(n, (0, 0)).unwrap();
    q
}

/// The largest fraud proof a step can need: six transfers between accounts
/// with long numbers, deep in a batch built on a pending one.
fn largest_proof(c: &mut Cases) {
    let mut r = Rollup::default();
    let rich = 4_000_000_000_000_000;
    let users: Vec<Hash> = (0..12).map(|i| [i + 1; 32]).collect();
    for k in &users {
        r.deposit(*k, rich);
    }
    r.commit(&[]);
    r.finalize();
    let pay = |i: u32| Record::Transfer {
        from: i,
        to: i + 6,
        amount: 1 << 48,
    };
    let records: Vec<u8> = (0..6).flat_map(|i| pay(i).encode()).collect();
    for n in 0..2 {
        let ctx = r.next_context();
        let steps = if n < 1 { 1 } else { 257 };
        let mut entries = vec![];
        for _ in 0..steps.min(2) {
            r.ledger.apply_step(&ctx, &records, &r.inbox);
            entries.push(entry(&r.ledger.state.root(), &records));
        }
        let mut post = r.ledger.state.clone();
        if n == 1 {
            // Wrong from the second step on.
            post.accounts_root = [0x66; 32];
            entries.truncate(1);
            entries.resize(steps, entry(&post.root(), &records));
        }
        let b = Built {
            entries,
            ..Built::default()
        };
        r.post_as(&r.env(), b, post).unwrap();
    }
    let proof = r.noticed_proof(WATCHER).expect("fraud");
    c.run("fraud_largest", &mut r, &proof);
}

/// A commit of `n` transfers of 25 ada. Their roots are made up: the contract
/// hashes the entries when they are posted and judges them only when
/// challenged.
fn transfers(n: usize) -> (Rollup, Action) {
    let r = Rollup::default();
    let post = State::genesis();
    let rec = |i: usize| Record::Transfer {
        from: i as u32,
        to: i as u32 + 1,
        amount: 25 * ADA,
    };
    let all: Vec<_> = (0..n).map(|i| rec(i).encode()).collect();
    let steps = n.div_ceil(GROUP);
    let entries = all
        .chunks(GROUP)
        .enumerate()
        .map(|(i, records)| {
            let root = if i + 1 == steps {
                post.root()
            } else {
                tesseract_l2::hash::h("t", &[&i.to_le_bytes()])
            };
            entry(&root, &records.concat())
        })
        .collect::<Vec<_>>();
    let commit = r.commit_action(&entries, &post);
    (r, commit)
}

/// The most hash steps a signature can cost its verifier: a digest of zeros.
/// (Raising a message digit saves a step and the checksum digits cannot give
/// more than a few back.) No record is known to have this digest, so the
/// contract's chain walk is called with it directly.
/// Of the tree the signature is under.
const DEPTH: u64 = 10;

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
    for l in 0..DEPTH {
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
        let shown: Vec<String> = x
            .env
            .shown
            .iter()
            .map(|n| format!("#\"{}\"", hex(n)))
            .collect();
        writeln!(
            o,
            "pub fn {}() -> Case {{\n  Case {{\n    before: {},\n    env: Env {{ rollup: #\"{}\", from: {}, to: {}, signers: [{}], shown: [{}] }},\n    action: {},\n    after: {after},\n  }}\n}}\n",
            x.name,
            plutus::settlement(&x.before).aiken(),
            hex(&x.env.rollup),
            x.env.from,
            x.env.to,
            signers.join(", "),
            shown.join(", "),
            plutus::action(&x.action).aiken(),
        )
        .unwrap();
    }
    let w = worst_signature();
    let proofs: Vec<String> = (0..4)
        .map(|i| {
            let key = AccountKey::from_seed(&[i; 32]);
            let digest = mldsa::digest(&[0xa1; 28], i.into(), b"a record");
            let p = Proof::new(&digest, &key.sign(&digest)).expect("it signs");
            format!(
                "Proof {{ first: {}, half: #\"{}\", second: {}, fact: #\"{}\" }}",
                p.first.aiken(),
                hex(&p.half),
                p.second.aiken(),
                hex(&p.fact)
            )
        })
        .collect();
    writeln!(
        o,
        "/// What the signature policy is given for a signature, and the names of\n\
         /// the tokens it makes.\npub type Proof {{\n  first: Data,\n  half: ByteArray,\n  \
         second: Data,\n  fact: ByteArray,\n}}\n\n\
         pub fn proofs() -> List<Proof> {{\n  [{}]\n}}\n",
        proofs.join(", ")
    )
    .unwrap();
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
        witnesses,
        ..
    } = &x.action
    else {
        return None;
    };
    let ctx = Settlement::context(&batch.batch, &x.env.rollup);
    step(&open.pre, &ctx, &open.entry[32..], witnesses).ok()
}

/// A finalised state with withdrawals to both chains, for the Midnight
/// contract.
fn midnight() -> String {
    let mut c = Cases(vec![]);
    let (mut r, alice, _) = two_users(&mut c);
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
        r.l1.finalized.tip.number,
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
        "{}\n  ],\n  \"return\": {{\n    \"index\": 1,\n    \"key\": \"{}\",\n    \"amount\": {amount}\n  }}\n}}\n",
        ws.join(",\n"),
        hex(&key),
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
