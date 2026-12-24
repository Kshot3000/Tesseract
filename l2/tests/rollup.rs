//! The layer 2 end to end against the contract model: honest use, each kind
//! of dishonest sequencer, and what a dishonest challenger cannot do.

use tesseract_l2::hash::{h, Hash};
use tesseract_l2::key::{AccountKey, KEY_SLOTS};
use tesseract_l2::plutus;
use tesseract_l2::settlement::{
    entry, Action, Env, Funds, Rejected, Settlement, StepOpening, INBOX_BATCH, MAX_ENTRY,
    MAX_PENDING, MAX_STEPS,
};
use tesseract_l2::sim::{cardano_dest, Rollup, User, MINUTE, SEQUENCER};
use tesseract_l2::state::*;
use tesseract_l2::watcher::{self, Built};

const ADA: u64 = 1_000_000;

/// Alice (account 0, 100 ada) and Bob (account 1, 50 ada), batch 1 final.
fn two_users() -> (Rollup, User, User) {
    let (mut r, a, b) = (
        Rollup::default(),
        User::new("alice", 0),
        User::new("bob", 1),
    );
    r.deposit(a.key.commitment(), 100 * ADA);
    r.deposit(b.key.commitment(), 50 * ADA);
    r.commit(&[]);
    r.finalize();
    assert_eq!(r.owed(), r.locked);
    (r, a, b)
}

fn transfer(from: &User, to: u32, amount: u64) -> Record {
    Record::Transfer {
        from: from.index,
        to,
        amount,
    }
}

/// Post `entries` as a batch without checking them, as a dishonest
/// sequencer would.
fn post_raw(r: &mut Rollup, entries: Vec<Vec<u8>>, post: State) {
    let b = Built {
        entries,
        ..Built::default()
    };
    r.post_as(&r.env(), b, post)
        .expect("posting is not checked");
}

#[test]
fn deposit_pay_open_withdraw_claim() {
    let (mut r, mut alice, mut bob) = two_users();
    let carol = User::new("carol", 2);
    let t1 = alice.sign(&r.id, &r.ledger, &transfer(&alice, 1, 10 * ADA));
    let t2 = bob.sign(
        &r.id,
        &r.ledger,
        &Record::Open {
            from: 1,
            key: carol.key.commitment(),
            amount: 5 * ADA,
        },
    );
    assert_eq!(r.commit(&[t1, t2]), 0);
    assert_eq!(r.ledger.accounts[0].balance, 90 * ADA);
    assert_eq!(r.ledger.accounts[1].balance, 55 * ADA);
    assert_eq!(r.ledger.accounts[2].balance, 5 * ADA); // Carol paid nothing anywhere

    let out = [7u8; 28];
    let w1 = alice.sign(
        &r.id,
        &r.ledger,
        &Record::Withdraw {
            from: 0,
            chain: CHAIN_CARDANO,
            dest: cardano_dest(out),
            amount: 30 * ADA,
        },
    );
    let w2 = bob.sign(
        &r.id,
        &r.ledger,
        &Record::Withdraw {
            from: 1,
            chain: CHAIN_MIDNIGHT,
            dest: [8; 32],
            amount: 4 * ADA,
        },
    );
    r.commit(&[w1, w2]);
    assert!(r.proof().is_none(), "honest batches");
    r.finalize();
    r.finalize();
    assert_eq!(r.owed(), r.locked);

    assert_eq!(
        r.claim(0),
        Ok(Funds::Out {
            key_hash: out,
            amount: 30 * ADA
        })
    );
    assert_eq!(r.locked, 120 * ADA);
    assert_eq!(r.owed(), r.locked);
    // Not twice, and the Midnight withdrawal stays locked on Cardano.
    assert!(r.claim(0).is_err());
    assert_eq!(r.claim(1), Err(Rejected("withdrawal is not final")));
}

#[test]
fn a_wrong_root_is_reverted_at_every_position() {
    for bad in 0..3 {
        let (mut r, mut alice, _) = two_users();
        let txs: Vec<_> = (0..3)
            .map(|i| {
                let mut l = r.ledger.clone();
                l.accounts[0].nonce = i;
                alice.sign(&r.id, &l, &transfer(&alice, 1, ADA + i))
            })
            .collect();
        // One step each, so that each root can be the first wrong one.
        let ctx = r.next_context();
        let mut b = Built::default();
        for t in txs {
            let one = watcher::build(&mut r.ledger, &ctx, &r.inbox, &[t]);
            b.entries.extend(one.entries);
        }
        // The sequencer credits itself out of thin air from step `bad` on.
        let mut post = r.ledger.state.clone();
        post.accounts_root = [0x66; 32];
        for e in &mut b.entries[bad..] {
            *e = entry(&post.root(), &e[32..]);
        }
        post_raw(&mut r, b.entries, post);
        let proof = r.proof().expect("fraud");
        assert!(matches!(&proof, Action::Fraud { step, .. } if *step == bad as u64));
        r.submit(&proof).expect("the proof stands");
        assert!(r.batches.live.is_empty());
        assert_eq!(r.l1.tip.number, 1);
    }
}

#[test]
fn an_invalid_record_is_fraud() {
    let (r0, alice, _) = two_users();
    let records = [
        transfer(&alice, 1, 101 * ADA).encode(), // more than the balance
        transfer(&alice, 1, 0).encode(),
        transfer(&alice, 2, ADA).encode(), // nobody there
        transfer(&User::new("ghost", 9), 1, ADA).encode(),
        Record::Rotate {
            from: 0,
            key: alice.key.commitment(),
        }
        .encode(),
        Record::Open {
            from: 0,
            key: [1; 32],
            amount: MIN_AMOUNT - 1,
        }
        .encode(),
        Record::Inbox.encode(), // nothing is waiting
        vec![],
        vec![9, 9],
        [transfer(&alice, 1, ADA).encode(), vec![0]].concat(),
    ];
    for record in records {
        let (mut r, _, _) = two_users();
        // The sequencer claims the record did nothing.
        let post = r.ledger.state.clone();
        assert_eq!(post, r0.ledger.state);
        let e = entry(&post.root(), &record);
        if record.is_empty() {
            // The contract itself refuses an entry without a record.
            let a = r.commit_action(&[e], &post);
            assert_eq!(r.submit(&a), Err(Rejected("bad entry length")));
            continue;
        }
        post_raw(&mut r, vec![e], post);
        let proof = r.proof().expect("fraud");
        // Not allowed at all, rather than allowed with another root.
        let Action::Fraud {
            open, witnesses, ..
        } = &proof
        else {
            unreachable!()
        };
        let ctx = Settlement::context(&r.batches.live[0], &r.id);
        assert_eq!(
            step(&open.pre, &ctx, &record, witnesses),
            Ok(Outcome::Invalid)
        );
        r.submit(&proof).expect("the proof stands");
        assert!(r.batches.live.is_empty());
    }
}

#[test]
fn a_theft_without_a_signature_is_reverted() {
    let (mut r, mut alice, bob) = two_users();
    let t0 = alice.sign(&r.id, &r.ledger, &transfer(&alice, 1, ADA));
    let theft = transfer(&bob, 0, 50 * ADA).encode();
    // An honest sequencer leaves out what nobody signed.
    let mut honest = Rollup {
        l1: r.l1.clone(),
        batches: r.batches.clone(),
        ledger: r.ledger.clone(),
        ..Rollup::default()
    };
    honest.inbox = r.inbox.clone();
    assert_eq!(
        honest.commit(&[t0.clone(), (theft.clone(), t0.1.clone())]),
        1
    );
    // This one adds it, as a correct state transition.
    let ctx = r.next_context();
    let mut b = r.build(&[t0]);
    let Outcome::Valid(post) = r.ledger.apply(&ctx, &theft, &r.inbox) else {
        panic!("a consistent transition")
    };
    b.entries.push(entry(&post.root(), &theft));
    b.sigs.push(vec![vec![]]);
    r.post_as(&r.env(), b, post).unwrap();
    // Replaying shows nothing wrong: only the signatures can.
    assert!(r.proof().is_none(), "the state is consistent");
    for step in [0, 1] {
        r.demand(2, (step, 0)).unwrap();
    }
    assert!(r.demand(2, (1, 0)).is_err(), "already demanded");
    let sig = r.posted[0].sigs[0][0].clone();
    let expired = r.batches.timeout(2, (0, 0)).unwrap();
    let env = r.env();
    r.answer_as(&env, 2, (0, 0))
        .expect("the honest step has a signature");
    let borrowed = r.answer_action(2, (1, 0), &sig).unwrap();
    assert_eq!(
        r.submit(&borrowed),
        Err(Rejected("signature does not verify"))
    );
    // Finality waits for the answer, then the batch falls.
    r.now += r.l1.params.window + MINUTE;
    let end = r.batches.finalize().unwrap();
    assert_eq!(r.submit(&end), Err(Rejected("open demand")));
    assert_eq!(r.submit(&expired), Err(Rejected("not the batch")));
    let answered = r.batches.timeout(2, (0, 0)).unwrap();
    assert_eq!(r.submit(&answered), Err(Rejected("not expired")));
    let due = r.batches.timeout(2, (1, 0)).unwrap();
    r.submit(&due).expect("unanswered");
    assert!(r.batches.live.is_empty());
}

#[test]
fn reverting_a_batch_drops_the_ones_built_on_it() {
    let (mut r, mut alice, _) = two_users();
    let bad = State {
        accounts_root: [1; 32],
        ..r.ledger.state.clone()
    };
    post_raw(
        &mut r,
        vec![entry(&bad.root(), &transfer(&alice, 1, ADA).encode())],
        bad.clone(),
    );
    let worse = State {
        accounts_root: [2; 32],
        ..bad
    };
    post_raw(
        &mut r,
        vec![entry(&worse.root(), &transfer(&alice, 1, ADA).encode())],
        worse,
    );
    assert_eq!(r.batches.live.len(), 2);
    let proof = r.proof().expect("fraud");
    r.submit(&proof).unwrap();
    assert!(r.batches.live.is_empty());
    // An honest batch goes on from the last final state.
    let t = alice.sign(&r.id, &r.ledger, &transfer(&alice, 1, ADA));
    r.commit(&[t]);
    assert_eq!(r.l1.tip.number, 2);
    r.finalize();
}

#[test]
fn an_honest_batch_cannot_be_convicted() {
    let (mut r, mut alice, mut bob) = two_users();
    let forced = alice.sign(
        &r.id,
        &r.ledger,
        &Record::Withdraw {
            from: 0,
            chain: 0,
            dest: cardano_dest([1; 28]),
            amount: 5 * ADA,
        },
    );
    r.force(&forced.0, &forced.1);
    r.force(&forced.0, &forced.1); // spent nonce: a no-op
    r.force(&[1, 2, 3], &forced.1); // not a record: a no-op
    r.deposit([3; 32], 9 * ADA);
    let t = bob.sign(&r.id, &r.ledger, &transfer(&bob, 0, ADA));
    let mut l = r.ledger.clone();
    l.accounts[1].nonce += 1;
    let u = bob.sign(&r.id, &l, &transfer(&bob, 1, ADA));
    assert_eq!(r.commit(&[t, u]), 0);
    assert_eq!(r.ledger.accounts[0].balance, 96 * ADA);
    assert!(r.proof().is_none(), "honest");

    let (b, d) = (r.batches.live[0].clone(), r.posted[0].clone());
    assert_eq!(d.entries.len(), 5);
    let ctx = Settlement::context(&b, &r.id);
    let mut l = r.final_ledger.clone();
    let mut tried = 0;
    for (i, e) in d.entries.iter().enumerate() {
        let pre = l.state.clone();
        let (_, ws) = l.apply_step(&ctx, &e[32..], &r.inbox);
        let mut cases = vec![ws.clone(), vec![], vec![Witness::default(); ws.len()]];
        // Every single-field lie about each witness.
        for f in 0..12 * ws.len() {
            let mut all = ws.clone();
            let x = &mut all[f / 12];
            match f % 12 {
                0 => x.from.balance += 1,
                1 => x.from.balance = 0,
                2 => x.from.nonce += 1,
                3 => x.from.key = [0; 32],
                4 => (x.from.window, x.from.used) = (b.tip.number, QUOTA),
                5 => x.to.balance = u64::MAX,
                6 => x.from_path.reverse(),
                7 => x.to_path.reverse(),
                8 => x.to_path.clear(),
                9 => x.from_path.clear(),
                10 => x.msg = deposit_msg(&[4; 32], 99 * ADA),
                _ => x.msg_path.reverse(),
            }
            cases.push(all);
        }
        for witnesses in cases {
            for open_at in 0..d.entries.len() {
                let a = Action::Fraud {
                    batch: r.batches.open(2).unwrap(),
                    before: None,
                    step: i as u64,
                    open: Box::new(StepOpening::new(&d.entries, open_at, pre.clone())),
                    witnesses: witnesses.clone(),
                };
                assert!(r.l1.apply(&r.env(), &a).is_err(), "step {i}");
                tried += 1;
            }
        }
    }
    assert_eq!(tried, (4 * 15 + 27) * 5);
}

#[test]
fn a_censored_user_gets_out() {
    let (mut r, _, mut bob) = two_users();
    let exit = bob.sign(
        &r.id,
        &r.ledger,
        &Record::Withdraw {
            from: 1,
            chain: 0,
            dest: cardano_dest([2; 28]),
            amount: 50 * ADA,
        },
    );
    r.force(&exit.0, &exit.1);
    // The first batch after it may still leave it out, the next may not.
    let (post, junk) = (r.ledger.state.clone(), transfer(&bob, 0, 1).encode());
    let es = [entry(&post.root(), &junk)];
    let skip = r.commit_action(&es, &post);
    r.submit(&skip).expect("allowed once");
    let skip = r.commit_action(&es, &post);
    assert_eq!(r.submit(&skip), Err(Rejected("inbox not consumed")));

    // Start over with a sequencer that stops altogether.
    let (mut r, _, mut bob) = two_users();
    let exit = bob.sign(
        &r.id,
        &r.ledger,
        &Record::Withdraw {
            from: 1,
            chain: 0,
            dest: cardano_dest([2; 28]),
            amount: 50 * ADA,
        },
    );
    r.force(&exit.0, &exit.1);
    let b = r.build(&[]);
    let a = r.commit_action(&b.entries, &r.ledger.state);
    let anyone = |r: &Rollup| Env {
        signers: vec![],
        ..r.env()
    };
    assert!(r.submit_as(&anyone(&r), &a).is_err());
    r.now += r.l1.params.stale;
    r.submit_as(&anyone(&r), &a).expect("anyone may take over");
    r.posted.push_back(b);
    r.finalize();
    assert_eq!(
        r.claim(0),
        Ok(Funds::Out {
            key_hash: [2; 28],
            amount: 50 * ADA
        })
    );
    assert_eq!(r.owed(), r.locked);
}

#[test]
fn a_full_inbox_cannot_block_the_next_batch() {
    let (mut r, _, _) = two_users();
    for i in 0..INBOX_BATCH + 10 {
        r.deposit([i as u8; 32], MIN_AMOUNT);
    }
    r.commit(&[]); // sees all, so the batch after a newer deposit is bound to them
    r.deposit([0xee; 32], MIN_AMOUNT);
    r.commit(&[]);
    assert_eq!(r.ledger.state.inbox_count, INBOX_BATCH + 13);
    // From a tip that saw many and consumed few, INBOX_BATCH is enough.
    let mut s = r.l1.clone();
    s.tip.inbox_len = INBOX_BATCH + 12;
    s.tip.inbox_done = 2;
    for (count, ok) in [(INBOX_BATCH + 1, false), (INBOX_BATCH + 2, true)] {
        let post = State {
            inbox_count: count,
            ..State::genesis()
        };
        let a = r.commit_action(&[entry(&post.root(), &[0])], &post);
        assert_eq!(s.apply(&r.env(), &a).is_ok(), ok);
    }
}

#[test]
fn the_quota_limits_free_transactions_per_batch() {
    let (mut r, mut alice, _) = two_users();
    let mut txs = vec![];
    let mut l = r.ledger.clone();
    for i in 0..QUOTA + 1 {
        l.accounts[0].nonce = i;
        txs.push(alice.sign(&r.id, &l, &transfer(&alice, 1, ADA)));
    }
    assert_eq!(r.commit(&txs), 1); // the 17th is left out
    assert_eq!(r.commit(&txs[QUOTA as usize..]), 0); // and fits in the next batch
    assert_eq!(r.ledger.accounts[0].balance, (100 - 17) * ADA);
}

#[test]
fn the_last_one_time_key_only_rotates() {
    let ctx = Context {
        rollup: vec![],
        batch: 1,
        inbox_root: [0; 32],
        inbox_len: 0,
    };
    let a = |pos| Account {
        nonce: 500 + pos,
        key_start: 500,
        ..Account::open([1; 32], 9 * ADA)
    };
    let pay = Record::Transfer {
        from: 0,
        to: 0,
        amount: ADA,
    };
    let rotate = Record::Rotate {
        from: 0,
        key: [2; 32],
    };
    assert!(debit(&a(KEY_SLOTS - 2), &ctx, &pay, false).is_some());
    assert!(debit(&a(KEY_SLOTS - 1), &ctx, &pay, false).is_none());
    let b = debit(&a(KEY_SLOTS - 1), &ctx, &rotate, false).unwrap();
    assert_eq!(
        (b.key, b.position(), b.nonce),
        ([2; 32], 0, 500 + KEY_SLOTS)
    );
    assert!(debit(&a(KEY_SLOTS), &ctx, &rotate, false).is_none());
}

#[test]
fn a_rotated_key_signs_and_the_old_one_does_not() {
    let (mut r, mut alice, _) = two_users();
    let new = AccountKey::from_seed(&h("t", &[b"new"]));
    let rot = alice.sign(
        &r.id,
        &r.ledger,
        &Record::Rotate {
            from: 0,
            key: new.commitment(),
        },
    );
    r.commit(&[rot]);
    let old = alice.key;
    let mut old = User { key: old, index: 0 };
    let mut now = User { key: new, index: 0 };
    let pay = transfer(&now, 1, ADA);
    let bytes = pay.encode();
    let a = r.ledger.accounts[0].clone();
    assert_eq!((a.nonce, a.position()), (1, 0));
    // The old key has a one-time key left at position 1, not a right to use it.
    let stale = old.key.sign(&r.id, 0, 1, 1, &bytes).unwrap();
    let good = now.sign(&r.id, &r.ledger, &pay);
    let ctx = r.next_context();
    let w = r.ledger.witness(&ctx, &bytes, &r.inbox);
    assert_eq!(
        signed_by(&r.ledger.state, &ctx, &bytes, 0, &w, &good.1),
        Ok(true)
    );
    assert_eq!(
        signed_by(&r.ledger.state, &ctx, &bytes, 0, &w, &stale),
        Ok(false)
    );
}

#[test]
fn time_rules() {
    let (mut r, mut alice, _) = two_users();
    let t = alice.sign(&r.id, &r.ledger, &transfer(&alice, 1, ADA));
    let b = r.build(&[t]);
    let a = r.commit_action(&b.entries, &r.ledger.state);
    let long = Env {
        to: r.now + 61 * MINUTE,
        ..r.env()
    };
    assert_eq!(
        r.submit_as(&long, &a),
        Err(Rejected("validity interval too long"))
    );
    r.submit(&a).unwrap();
    r.posted.push_back(b);
    let end = r.batches.live[0].committed_at + r.l1.params.window;
    let at = |from, to| Env {
        rollup: vec![],
        from,
        to,
        signers: vec![SEQUENCER],
    };
    let c = r.batches.demand(2, (0, 0)).unwrap();
    let fin = r.batches.finalize().unwrap();
    assert!(r.l1.apply(&at(end - 5, end), &c).is_ok());
    assert!(r.l1.apply(&at(end - 5, end + 1), &c).is_err());
    assert!(r.l1.apply(&at(end, end + 1), &fin).is_err());
    assert!(r.l1.apply(&at(end + 1, end + 2), &fin).is_ok());
}

/// Random honest traffic: every batch replays clean, and the contract always
/// holds exactly what it owes. Returns from Midnight mix in, at any amount the
/// attestors care to sign.
#[test]
fn funds_are_conserved() {
    let mut r = Rollup::default();
    let mut users: Vec<User> = (0..4).map(|i| User::new(&format!("u{i}"), i)).collect();
    for u in &users {
        r.deposit(u.key.commitment(), 1000 * ADA);
    }
    r.commit(&[]);
    r.finalize();
    let mut seed: Hash = [42; 32];
    let mut paid = 0;
    let (mut back, mut tried) = (0, [0; 2]);
    let mut answered = 0;
    for _ in 0..12 {
        let mut txs = vec![];
        let mut l = r.ledger.clone();
        for _ in 0..12 {
            seed = h("rng", &[&seed]);
            let i = (seed[0] % 4) as usize;
            let amount = MIN_AMOUNT + u64::from(seed[1]) * 10_000;
            let rec = match seed[2] % 5 {
                0 => Record::Withdraw {
                    from: i as u32,
                    chain: seed[3] % 2,
                    dest: cardano_dest([seed[4]; 28]),
                    amount,
                },
                1 => Record::Open {
                    from: i as u32,
                    key: seed,
                    amount,
                },
                _ => Record::Transfer {
                    from: i as u32,
                    to: u32::from(seed[5] % 4),
                    amount,
                },
            };
            txs.push(users[i].sign(&r.id, &l, &rec));
            l.accounts[i].nonce += 1;
        }
        if seed[6] % 2 == 0 {
            r.deposit(seed, 3 * ADA);
        }
        assert_eq!(r.commit(&txs), 0);
        assert!(r.proof().is_none(), "honest");
        assert_eq!(r.owed(), r.locked);
        // Whatever is demanded of an honest batch, it can answer.
        let n = r.l1.tip.number;
        for (i, j) in [
            (0, 0),
            (0, 5),
            (1, 1),
            (1u64, seed[8] % 6),
            (0, seed[9] % 6),
        ] {
            let at = (i, u64::from(j));
            if at.0 < r.batches.live[0].steps && r.demand(n, at).is_ok() {
                let env = r.env();
                r.answer_as(&env, n, at).expect("answered");
                answered += 1;
            }
        }
        r.finalize();
        for w in paid..r.final_ledger.withdrawals.len() as u64 {
            let cardano = r.final_ledger.withdrawals[w as usize].chain == CHAIN_CARDANO;
            assert_eq!(r.claim(w).is_ok(), cardano);
            assert_eq!(r.owed(), r.locked);
        }
        paid = r.final_ledger.withdrawals.len() as u64;
        let crossed: u64 = r
            .final_ledger
            .withdrawals
            .iter()
            .filter(|w| w.chain == CHAIN_MIDNIGHT)
            .map(|w| w.amount)
            .sum();
        let amount = MIN_AMOUNT + u64::from(seed[7]) * 20_000;
        let fits = back + amount <= crossed;
        let a = r.return_action(seed, amount, &[0, 1, 2]);
        assert_eq!(r.return_as(&r.env(), &a).is_ok(), fits);
        back += if fits { amount } else { 0 };
        tried[usize::from(fits)] += 1;
        assert_eq!(r.owed(), r.locked);
    }
    assert!(paid > 10 && answered > 40);
    assert!(tried[0] > 1 && tried[1] > 1, "{tried:?}");
}

/// Alice sends `amount` to Midnight in a batch of its own, not yet final.
fn cross(r: &mut Rollup, alice: &mut User, amount: u64) {
    let out = Record::Withdraw {
        from: alice.index,
        chain: CHAIN_MIDNIGHT,
        dest: [0x3d; 32],
        amount,
    };
    let tx = alice.sign(&r.id, &r.ledger, &out);
    assert_eq!(r.commit(&[tx]), 0);
}

#[test]
fn a_return_from_midnight_can_be_spent_and_paid_out() {
    let (mut r, mut alice, _) = two_users();
    cross(&mut r, &mut alice, 20 * ADA);
    r.finalize();
    let locked = r.locked;

    // Carol got the tokens on Midnight and has never been on this layer 2.
    let mut carol = User::new("carol", 2);
    let back = r.return_action(carol.key.commitment(), 15 * ADA, &[0, 1]);
    let env = Env {
        signers: vec![],
        ..r.env()
    };
    r.return_as(&env, &back).expect("anyone may submit it");
    assert_eq!((r.locked, r.owed()), (locked, locked));
    r.commit(&[]);
    r.finalize();
    assert_eq!(r.final_ledger.accounts[2].balance, 15 * ADA);
    assert_eq!(r.owed(), r.locked);

    let out = Record::Withdraw {
        from: 2,
        chain: CHAIN_CARDANO,
        dest: cardano_dest([0xca; 28]),
        amount: 15 * ADA,
    };
    let tx = carol.sign(&r.id, &r.ledger, &out);
    r.commit(&[tx]);
    r.finalize();
    r.claim(1).expect("paid");
    assert_eq!(r.locked, locked - 15 * ADA);
    assert_eq!(r.owed(), r.locked);
}

#[test]
fn a_dishonest_quorum_gets_no_more_than_went_to_midnight() {
    let (mut r, mut alice, _) = two_users();
    let all = [0, 1, 2];
    let env = r.env();
    let made_up = r.return_action([1; 32], MIN_AMOUNT, &all);
    assert!(r.return_as(&env, &made_up).is_err(), "nothing went out");

    cross(&mut r, &mut alice, 20 * ADA);
    let early = r.return_action([1; 32], MIN_AMOUNT, &all);
    assert!(r.return_as(&env, &early).is_err(), "not final yet");
    r.finalize();

    // A withdrawal to Cardano does not raise the cap.
    let out = Record::Withdraw {
        from: 0,
        chain: CHAIN_CARDANO,
        dest: cardano_dest([0xa0; 28]),
        amount: 30 * ADA,
    };
    let tx = alice.sign(&r.id, &r.ledger, &out);
    r.commit(&[tx]);
    r.finalize();

    let mut taken = 0;
    for amount in [12 * ADA, 9 * ADA, 8 * ADA, MIN_AMOUNT] {
        let a = r.return_action([taken as u8; 32], amount, &all);
        let env = r.env();
        if r.return_as(&env, &a).is_ok() {
            taken += amount;
        }
    }
    assert_eq!(taken, 20 * ADA);
    r.commit(&[]);
    r.finalize();
    assert_eq!(r.owed(), r.locked, "everyone else is still covered");
}

#[test]
fn a_batch_cannot_overstate_what_went_to_midnight() {
    let (mut r, mut alice, _) = two_users();
    // A withdrawal to Cardano posted as if it had gone to Midnight.
    let out = Record::Withdraw {
        from: 0,
        chain: CHAIN_CARDANO,
        dest: cardano_dest([0xa0; 28]),
        amount: 30 * ADA,
    };
    let (rec, _) = alice.sign(&r.id, &r.ledger, &out);
    let ctx = r.next_context();
    let mut l = r.ledger.clone();
    let Outcome::Valid(mut post) = l.apply(&ctx, &rec, &r.inbox) else {
        panic!("valid");
    };
    post.to_midnight += 30 * ADA;
    post_raw(&mut r, vec![entry(&post.root(), &rec)], post);
    let proof = r.proof().expect("the count is wrong");
    r.submit(&proof).expect("reverted");
    assert!(r.batches.live.is_empty());
}

#[test]
fn records_share_steps_and_newcomers_wait_for_the_next() {
    let (mut r, mut alice, mut bob) = two_users();
    let mut carol = User::new("carol", 2);
    let ctx = r.next_context();
    let mut l = r.ledger.clone();
    let mut txs = vec![];
    let mut sign = |u: &mut User, rec: Record| {
        let t = u.sign(&r.id, &l, &rec);
        assert_ne!(l.apply(&ctx, &t.0, &r.inbox), Outcome::Invalid);
        txs.push(t);
    };
    for i in 0..4 {
        let t = transfer(&alice, 1, ADA + i);
        sign(&mut alice, t);
    }
    sign(
        &mut bob,
        Record::Open {
            from: 1,
            key: carol.key.commitment(),
            amount: 5 * ADA,
        },
    );
    // Five records so far, but Carol had no account when the step began.
    for i in 0..7 {
        let t = transfer(&carol, 0, 1 + i);
        sign(&mut carol, t);
    }
    assert_eq!(r.commit(&txs), 0);
    let sizes: Vec<usize> = r.posted[0].sigs.iter().map(Vec::len).collect();
    assert_eq!(sizes, [5, 6, 1]);
    assert!(r.proof().is_none(), "honest");
    for (i, n) in sizes.iter().enumerate() {
        // Also for records that are not there: nothing can sink an honest batch.
        for j in 0..GROUP {
            let at = (i as u64, j as u64);
            r.demand(2, at).expect("demand");
            let env = r.env();
            let a = r.answer_as(&env, 2, at).expect("answer");
            let Action::Answer { sig, .. } = a else {
                unreachable!()
            };
            assert_eq!(sig.is_empty(), j >= *n);
        }
    }
    r.finalize();
}

#[test]
fn demands_do_not_grow_the_contract() {
    let (mut r, mut alice, _) = two_users();
    let mut l = r.ledger.clone();
    let mut txs = vec![];
    for i in 0..QUOTA {
        l.accounts[0].nonce = i;
        txs.push(alice.sign(&r.id, &l, &transfer(&alice, 1, ADA)));
    }
    assert_eq!(r.commit(&txs), 0);
    let size = |r: &Rollup| plutus::settlement(&r.l1).cbor().len();
    let before = size(&r);
    for i in 0..3 {
        for j in 0..GROUP as u64 {
            r.demand(2, (i, j)).expect("demand");
        }
    }
    assert_eq!(r.batches.live[0].open_demands, 18);
    assert!(size(&r) <= before + 1, "a count, not a list");
}

#[test]
fn a_batch_the_contract_could_not_judge_is_refused() {
    let (mut r, _, _) = two_users();
    let post = r.ledger.state.clone();
    let commit = |r: &Rollup, len: usize, n: usize| {
        let mut entries = vec![entry(&[0; 32], &vec![7; len - 32]); n - 1];
        entries.push(entry(&post.root(), &[0]));
        r.commit_action(&entries, &post)
    };
    for (len, n, ok) in [
        (MAX_ENTRY, MAX_STEPS, true),
        (MAX_ENTRY + 1, 2, false),
        (33, MAX_STEPS + 1, false),
    ] {
        assert_eq!(r.l1.apply(&r.env(), &commit(&r, len, n)).is_ok(), ok);
    }
    // The longest entry it takes is long enough for any valid step.
    let longest = Record::Open {
        from: 0,
        key: [1; 32],
        amount: u64::MAX,
    };
    assert_eq!(longest.encode().len(), MAX_RECORD);
    let a = commit(&r, 33, 2);
    r.submit(&a).unwrap();
}

#[test]
fn records_are_read_back_as_written() {
    let mut seed: Hash = [7; 32];
    let mut parsed = 0;
    for i in 0..4000u32 {
        seed = h("fuzz", &[&seed]);
        let amount = u64::from_le_bytes(seed[..8].try_into().unwrap()) >> (i % 65).min(63);
        let (from, to) = (i & 0xff_ffff, u32::from(seed[9]) << 16 | i);
        for r in [
            Record::Inbox,
            Record::Transfer { from, to, amount },
            Record::Open {
                from,
                key: seed,
                amount,
            },
            Record::Withdraw {
                from,
                chain: CHAIN_CARDANO,
                dest: cardano_dest(seed[..28].try_into().unwrap()),
                amount,
            },
            Record::Withdraw {
                from,
                chain: CHAIN_MIDNIGHT,
                dest: seed,
                amount,
            },
            Record::Rotate { from, key: seed },
        ] {
            let b = r.encode();
            assert_eq!(Record::decode(&b), Some(r.clone()));
            assert_eq!(Record::parse(&[&b[..], &seed].concat()), Some((r, b.len())));
            assert_eq!(Record::decode(&b[..b.len() - 1]), None);
        }
        // Any bytes at all.
        let junk = [&[(i % 256) as u8], &seed[..(i % 33) as usize], &seed].concat();
        if let Some((_, n)) = Record::parse(&junk) {
            assert!(n <= junk.len() && n <= MAX_RECORD);
            parsed += 1;
        }
    }
    assert!(parsed > 500);
}

#[test]
fn a_signature_covers_the_exact_bytes() {
    let (r, mut alice, _) = two_users();
    let pay = transfer(&alice, 1, ADA);
    let (short, sig) = alice.sign(&r.id, &r.ledger, &pay);
    // The same transfer with a needless zero in the amount.
    let mut long = short.clone();
    long[0] += 8;
    long.push(0);
    assert_eq!(Record::decode(&long), Some(pay));
    let ctx = r.next_context();
    let w = r.ledger.witness(&ctx, &short, &r.inbox);
    for (bytes, ok) in [(short, true), (long, false)] {
        assert_eq!(
            signed_by(&r.ledger.state, &ctx, &bytes, 0, &w, &sig),
            Ok(ok)
        );
    }
}

/// Post a batch that moves an ada from Alice to Bob.
fn one_more(r: &mut Rollup, alice: &mut User) {
    let t = alice.sign(&r.id, &r.ledger, &transfer(alice, 1, ADA));
    assert_eq!(r.commit(&[t]), 0);
}

#[test]
fn many_batches_wait_at_once_and_their_places_are_reused() {
    let (mut r, mut alice, _) = two_users();
    // As if the rollup had been running: places wrap around under way.
    r.l1.tip.number = MAX_PENDING - 20;
    r.l1.finalized.tip.number = MAX_PENDING - 20;
    let size = |r: &Rollup| plutus::settlement(&r.l1).cbor().len();
    let before = size(&r);
    for _ in 0..40 {
        one_more(&mut r, &mut alice);
    }
    assert_eq!(r.batches.live.len(), 40);
    assert!(size(&r) <= before + 4, "numbers, not batches");
    assert!(r.proof().is_none(), "honest");
    for _ in 0..40 {
        r.finalize();
        assert_eq!(r.owed(), r.locked);
    }
    assert_eq!(r.l1.finalized.tip, r.l1.tip);
    // The next time round, what is left in a place is replaced.
    r.l1.tip.number += MAX_PENDING - 30;
    r.l1.finalized.tip.number += MAX_PENDING - 30;
    for _ in 0..15 {
        one_more(&mut r, &mut alice);
        r.finalize();
    }
    r.l1.finalized.tip.number = r.l1.tip.number - MAX_PENDING;
    let post = r.ledger.state.clone();
    let a = r.commit_action(&[entry(&post.root(), &[0])], &post);
    assert_eq!(r.submit(&a), Err(Rejected("too many pending batches")));
    r.l1.finalized.tip.number += 1;
    r.submit(&a).expect("one less");
}

#[test]
fn a_dropped_batch_stays_dropped() {
    let (mut r, mut alice, _) = two_users();
    one_more(&mut r, &mut alice);
    let good = r.ledger.clone();
    for i in 1..4 {
        let bad = State {
            accounts_root: [i; 32],
            ..good.state.clone()
        };
        let e = entry(&bad.root(), &transfer(&alice, 1, ADA).encode());
        post_raw(&mut r, vec![e], bad);
    }
    let old = r.batches.clone();
    let proof = r.proof().expect("fraud");
    let Action::Fraud { batch, before, .. } = &proof else {
        unreachable!()
    };
    assert_eq!(batch.batch.tip.number, 3);
    assert_eq!(before.as_ref().unwrap().batch.tip.number, 2);
    // The batch before it must be named, and be the one before.
    for (other, why) in [
        (None, "the batch before is missing"),
        (Some(old.open(3).unwrap()), "not the batch before"),
        (Some(old.open(4).unwrap()), "not the batch before"),
    ] {
        let mut a = proof.clone();
        if let Action::Fraud { before, .. } = &mut a {
            *before = other;
        }
        assert_eq!(r.submit(&a), Err(Rejected(why)));
    }
    r.submit(&proof).expect("the proof stands");
    assert_eq!((r.l1.tip.number, r.batches.live.len()), (2, 1));
    assert_eq!(r.l1.tip.post_root, good.state.root());
    let ask = |n| old.demand(n, (0, 0)).unwrap();
    for n in 3..6 {
        let why = Rejected("no such pending batch");
        assert_eq!(r.submit(&ask(n)), Err(why));
    }
    // Neither when others have taken their numbers.
    for _ in 0..2 {
        one_more(&mut r, &mut alice);
    }
    for n in 3..5 {
        assert_eq!(r.submit(&ask(n)), Err(Rejected("not the batch")));
    }
    r.now += 2 * r.l1.params.window;
    let skip = Action::Finalize {
        batch: r.batches.open(3).unwrap(),
    };
    assert_eq!(r.submit(&skip), Err(Rejected("an older batch is pending")));
    for _ in 0..3 {
        r.finalize();
    }
}
