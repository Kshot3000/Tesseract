//! The layer 2 end to end against the contract model: honest use, each kind
//! of dishonest sequencer, and what a dishonest challenger cannot do.

use tesseract_l2::defaults::{BOND, DEMAND};
use tesseract_l2::hash::{h, Hash};
use tesseract_l2::mldsa::{self, AccountKey};
use tesseract_l2::plutus;
use tesseract_l2::settlement::{
    demand_place, entry, fraud_place, Action, Env, Funds, Rejected, Settlement, StepOpening,
    INBOX_BATCH, MAX_ENTRY, MAX_PENDING, MAX_STEPS,
};
use tesseract_l2::sim::{cardano_dest, Forced, Rollup, User, MINUTE, SEQUENCER};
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
    assert_eq!(r.due(), r.locked);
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
    let (mut r, alice, bob) = two_users();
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
    assert_eq!(r.due(), r.locked);

    assert_eq!(
        r.claim(0),
        Ok(Funds::Out {
            key_hash: out,
            amount: 30 * ADA
        })
    );
    assert_eq!(r.locked - r.l1.bond, 120 * ADA);
    assert_eq!(r.due(), r.locked);
    // Not twice, and the Midnight withdrawal stays locked on Cardano.
    assert!(r.claim(0).is_err());
    assert_eq!(r.claim(1), Err(Rejected("withdrawal is not final")));
}

#[test]
fn a_wrong_root_is_reverted_at_every_position() {
    for bad in 0..3 {
        let (mut r, alice, _) = two_users();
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
    let (mut r, alice, bob) = two_users();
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
    let expired = r.batches.timeout(2, (0, 0)).unwrap();
    let env = r.env();
    r.answer_as(&env, 2, (0, 0))
        .expect("the honest step has a signature");
    // Every signature shown so far, and a theft is still a theft.
    assert_eq!(r.tokens.len(), 1);
    let (borrowed, _) = r.answer_action(2, (1, 0)).unwrap();
    assert_eq!(r.submit(&borrowed), Err(Rejected("no such signature")));
    // Finality waits for the answer, then the batch falls.
    r.now += r.l1.params.window + MINUTE;
    let end = r.batches.finalize().unwrap();
    assert_eq!(r.submit(&end), Err(Rejected("open demand")));
    assert_eq!(r.submit(&expired), Err(Rejected("not the batch")));
    let due = r.batches.timeout(2, (1, 0)).unwrap();
    let mut answered = due.clone();
    if let Action::Timeout { step, path, .. } = &mut answered {
        (*step, *path) = (0, r.batches.place(2, (0, 0)).unwrap());
    }
    assert_eq!(r.submit(&answered), Err(Rejected("no such open demand")));
    r.submit(&due).expect("unanswered");
    assert!(r.batches.live.is_empty());
}

#[test]
fn reverting_a_batch_drops_the_ones_built_on_it() {
    let (mut r, alice, _) = two_users();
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
    // An honest batch goes on from the last final state, with a new bond.
    r.submit(&Action::Bond { amount: BOND }).unwrap();
    let t = alice.sign(&r.id, &r.ledger, &transfer(&alice, 1, ADA));
    r.commit(&[t]);
    assert_eq!(r.l1.tip.number, 2);
    r.finalize();
}

#[test]
fn an_honest_batch_cannot_be_convicted() {
    let (mut r, alice, bob) = two_users();
    let forced = alice.force(
        &r.id,
        &r.ledger,
        &Record::Withdraw {
            from: 0,
            chain: 0,
            dest: cardano_dest([1; 28]),
            amount: 5 * ADA,
        },
    );
    r.force(&forced);
    r.force(&forced); // spent nonce: a no-op
    r.force(&Forced::new(&alice.key, &r.id, 0, &[1, 2, 3])); // not a record: a no-op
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
                    notice: None,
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
    let (mut r, _, bob) = two_users();
    let exit = bob.force(
        &r.id,
        &r.ledger,
        &Record::Withdraw {
            from: 1,
            chain: 0,
            dest: cardano_dest([2; 28]),
            amount: 50 * ADA,
        },
    );
    r.force(&exit);
    // The first batch after it may still leave it out, the next may not.
    let (post, junk) = (r.ledger.state.clone(), transfer(&bob, 0, 1).encode());
    let es = [entry(&post.root(), &junk)];
    let skip = r.commit_action(&es, &post);
    r.submit(&skip).expect("allowed once");
    let skip = r.commit_action(&es, &post);
    assert_eq!(r.submit(&skip), Err(Rejected("inbox not consumed")));

    // Start over with a sequencer that stops altogether.
    let (mut r, _, bob) = two_users();
    let exit = bob.force(
        &r.id,
        &r.ledger,
        &Record::Withdraw {
            from: 1,
            chain: 0,
            dest: cardano_dest([2; 28]),
            amount: 50 * ADA,
        },
    );
    r.force(&exit);
    let b = r.build(&[]);
    let a = r.commit_action(&b.entries, &r.ledger.state);
    let anyone = |r: &Rollup| Env {
        signers: vec![[2; 28]],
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
    assert_eq!(r.due(), r.locked);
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
    let (mut r, alice, _) = two_users();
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
fn an_account_can_go_back_to_a_key_it_had() {
    let (mut r, alice, _) = two_users();
    let (first, second) = (alice.key, AccountKey::from_seed(&h("t", &[b"new"])));
    let user = |seed: &AccountKey| seed.commitment();
    let (a, b) = (user(&first), user(&second));
    let mut who = [
        User {
            key: first,
            index: 0,
        },
        User {
            key: second,
            index: 0,
        },
    ];
    // What Alice signs with a key while it is hers does not work later, though
    // the key is hers again: the nonce never comes back.
    let pay = transfer(&who[0], 1, ADA);
    let early = who[0].sign(&r.id, &r.ledger, &pay);
    for to in [b, a] {
        let rot = who[0].sign(&r.id, &r.ledger, &Record::Rotate { from: 0, key: to });
        // The other key cannot sign for it.
        let other = who[1].sign(&r.id, &r.ledger, &pay);
        assert_eq!(r.commit(&[other, rot]), 1);
        assert_eq!(r.ledger.accounts[0].key, to);
        who.swap(0, 1);
    }
    let now = who[0].sign(&r.id, &r.ledger, &pay);
    assert_ne!(now.1, early.1);
    assert_eq!(r.commit(&[early, now]), 1);
    assert_eq!(r.ledger.accounts[0].nonce, 3);
}

#[test]
fn a_restored_backup_is_safe() {
    // Two copies of one wallet sign different payments for the same place.
    // Either can land, not both, and nobody can sign a third.
    let (mut r, alice, _) = two_users();
    let copy = User::new("alice", 0);
    let x = alice.sign(&r.id, &r.ledger, &transfer(&alice, 1, ADA));
    let y = copy.sign(&r.id, &r.ledger, &transfer(&copy, 1, 2 * ADA));
    let mut third = (transfer(&alice, 1, 3 * ADA).encode(), x.1.clone());
    assert_eq!(r.build(&[third.clone()]).dropped, 1);
    third.1 = y.1.clone();
    assert_eq!(r.commit(&[third, y, x]), 2);
    assert_eq!(r.ledger.accounts[0].nonce, 1);
}

#[test]
fn a_forced_transaction_needs_its_signature() {
    let (mut r, alice, bob) = two_users();
    let out = |amount| Record::Withdraw {
        from: 0,
        chain: 0,
        dest: cardano_dest([1; 28]),
        amount,
    };
    let refused = Err(Rejected("no such signature"));
    let mut t = alice.force(&r.id, &r.ledger, &out(5 * ADA));
    // Bob changes where it goes, or signs it himself.
    let good = t.clone();
    t.msg[45] ^= 1;
    let env = r.env();
    assert_eq!(r.force_as(&env, &t).map(|_| ()), refused);
    // Under his own key it gets in, and does nothing.
    let his = Forced::new(&bob.key, &r.id, 0, &out(5 * ADA).encode());
    r.force(&his);
    r.commit(&[]);
    assert_eq!(r.ledger.accounts[0].nonce, 0);
    // One that fails can be sent again by anyone, but has one effect at most.
    r.force(&alice.force(&r.id, &r.ledger, &out(500 * ADA)));
    r.force(&good);
    r.force(&good);
    r.commit(&[]);
    assert_eq!(r.ledger.accounts[0].nonce, 1);
    assert_eq!(r.ledger.withdrawals.len(), 1);
}

#[test]
fn time_rules() {
    let (mut r, alice, _) = two_users();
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
        shown: vec![],
    };
    let c = r.batches.demand(2, (0, 0), None).unwrap();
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
    let users: Vec<User> = (0..4).map(|i| User::new(&format!("u{i}"), i)).collect();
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
        assert_eq!(r.due(), r.locked);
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
            assert_eq!(r.due(), r.locked);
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
        assert_eq!(r.due(), r.locked);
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
    let carol = User::new("carol", 2);
    let back = r.return_action(carol.key.commitment(), 15 * ADA, &[0, 1]);
    let env = Env {
        signers: vec![],
        ..r.env()
    };
    r.return_as(&env, &back).expect("anyone may submit it");
    assert_eq!((r.locked, r.due()), (locked, locked));
    r.commit(&[]);
    r.finalize();
    assert_eq!(r.final_ledger.accounts[2].balance, 15 * ADA);
    assert_eq!(r.due(), r.locked);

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
    assert_eq!(r.due(), r.locked);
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
    assert_eq!(r.due(), r.locked, "everyone else is still covered");
}

#[test]
fn a_batch_cannot_overstate_what_went_to_midnight() {
    let (mut r, alice, _) = two_users();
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
            let shown = r.tokens.len();
            r.answer_as(&env, 2, at).expect("answer");
            assert_eq!(r.tokens.len() == shown, j >= *n);
        }
    }
    r.finalize();
}

#[test]
fn demands_do_not_grow_the_contract() {
    let (mut r, alice, _) = two_users();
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
    let (r, alice, _) = two_users();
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
        let Ok(Needs::Signature { key, digest }) = needs(&r.ledger.state, &ctx, &bytes, 0, &w)
        else {
            panic!("a payment needs a signature");
        };
        assert_eq!(mldsa::signer(&digest, &sig) == Some(key), ok);
    }
}

/// Post a batch in which Alice pays Bob.
fn one_more(r: &mut Rollup, alice: &mut User) {
    let t = alice.sign(&r.id, &r.ledger, &transfer(alice, 1, 1000));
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
        assert_eq!(r.due(), r.locked);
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
    let ask = |n| old.demand(n, (0, 0), None).unwrap();
    for n in 3..6 {
        let why = Rejected("no such pending batch");
        assert_eq!(r.submit(&ask(n)), Err(why));
    }
    // Neither when others have taken their numbers.
    r.submit(&Action::Bond { amount: BOND }).unwrap();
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

const WATCHER: [u8; 28] = [0x3a; 28];
const COPIER: [u8; 28] = [0xc0; 28];

/// `r`'s next transaction, signed by `who` alone.
fn as_(r: &Rollup, who: [u8; 28]) -> Env {
    Env {
        signers: vec![who],
        ..r.env()
    }
}

/// A batch that gives account 0 a balance out of thin air.
fn false_batch(r: &Rollup, i: u8) -> (Built, State) {
    let post = State {
        accounts_root: [i; 32],
        ..r.ledger.state.clone()
    };
    let rec = Record::Transfer {
        from: 1,
        to: 0,
        amount: ADA,
    };
    let b = Built {
        entries: vec![entry(&post.root(), &rec.encode())],
        ..Built::default()
    };
    (b, post)
}

fn paid(key_hash: [u8; 28], amount: u64) -> Result<Funds, Rejected> {
    Ok(Funds::Out { key_hash, amount })
}

#[test]
fn a_wrong_batch_costs_its_author_a_bond_and_pays_the_watcher() {
    let (mut r, _, _) = two_users();
    for i in 1..4 {
        let (b, post) = false_batch(&r, i);
        r.post_as(&r.env(), b, post).unwrap();
    }
    // The last batch first: that takes the bond, and the rest still fall.
    let third = r.batches.open(4).unwrap();
    let mut l = r.final_ledger.clone();
    let fault = watcher::check(&mut l, &r.id, &third.batch, &r.posted[2].entries, &r.inbox);
    assert!(fault.is_err());
    let notice = r.notice(WATCHER, (4, demand_place(0, 0)));
    r.demand_as(&as_(&r, WATCHER), 4, (0, 0), Some(notice))
        .unwrap();
    r.now += r.l1.params.response + 2 * MINUTE;
    let expired = r.batches.timeout(4, (0, 0)).unwrap();
    let got = r.submit_as(&as_(&r, COPIER), &expired);
    assert_eq!(got, paid(WATCHER, BOND / 2 + DEMAND));
    assert_eq!((r.l1.bond, r.forfeited), (0, BOND / 2));
    let proof = r.noticed_proof(WATCHER).expect("fraud");
    let env = as_(&r, WATCHER);
    assert_eq!(r.submit_as(&env, &proof), Ok(Funds::None), "nothing left");
    assert_eq!(r.l1.tip.number, 1);
    assert_eq!(r.due(), r.locked);

    // No bond, no batch. More than one bond, and only one is lost.
    let (b, post) = false_batch(&r, 9);
    let a = r.post_as(&r.env(), b.clone(), post.clone());
    assert_eq!(a, Err(Rejected("no bond")));
    r.submit(&Action::Bond { amount: BOND - 1 }).unwrap();
    let a = r.post_as(&r.env(), b.clone(), post.clone());
    assert_eq!(a, Err(Rejected("no bond")));
    r.submit(&Action::Bond { amount: BOND }).unwrap();
    r.post_as(&r.env(), b, post).unwrap();
    let proof = r.noticed_proof(WATCHER).expect("fraud");
    let env = as_(&r, COPIER);
    assert_eq!(r.submit_as(&env, &proof), paid(WATCHER, BOND / 2));
    assert_eq!(r.l1.bond, BOND - 1);
    assert_eq!(r.due(), r.locked);
}

/// Everything in a waiting proof is there for a copier to use, but not the
/// time at which the watcher gave notice.
#[test]
fn a_copied_proof_pays_only_the_watcher() {
    let (mut r, _, _) = two_users();
    let (b, post) = false_batch(&r, 1);
    r.post_as(&r.env(), b, post).unwrap();
    let proof = r.noticed_proof(WATCHER).expect("fraud");
    // The copier sees it now, and gives notice of the same at once.
    let (n, fault) = r.fault().expect("fraud");
    let place = (n, fraud_place(fault.step));
    let seen = as_(&r, COPIER);
    let (notice, _) = r.notice_as(&seen, COPIER, place, [1; 32]).unwrap();
    let mine = fault.proof(&r.batches, n, Some(notice.clone())).unwrap();
    let take = |r: &Rollup, a: &Action| r.l1.apply(&as_(r, COPIER), a).map(|(_, f)| f);
    let late = Err(Rejected("the notice is too new"));
    assert_eq!(take(&r, &mine), late);
    // It counts from when the notice's own transaction may at the latest
    // have landed.
    r.now = notice.at + r.l1.params.notice - 1;
    assert_eq!(take(&r, &mine), late);
    // Until then, all the copier can do is spoil the reward for both.
    assert_eq!(take(&r, &r.proof().unwrap()), Ok(Funds::None));
    // To put their own name to the watcher's notice changes its token.
    let mut stolen = proof.clone();
    if let Action::Fraud { notice, .. } = &mut stolen {
        notice.as_mut().unwrap().owner = COPIER;
    }
    assert_eq!(take(&r, &stolen), Err(Rejected("no such notice")));
    // Whoever sends the watcher's proof, the watcher is paid.
    assert_eq!(take(&r, &proof), paid(WATCHER, BOND / 2));
    // Had the watcher waited that long to send it, the copier's would do.
    r.now += 1;
    assert_eq!(take(&r, &mine), paid(COPIER, BOND / 2));
}

/// A demand without notice gets its price back, and the reward stays.
#[test]
fn a_demand_is_rewarded_only_with_notice() {
    let (mut r, _, _) = two_users();
    let (b, post) = false_batch(&r, 1);
    r.post_as(&r.env(), b, post).unwrap();
    let place = (2, demand_place(0, 0));
    let env = as_(&r, COPIER);
    let (early, _) = r.notice_as(&env, COPIER, place, [1; 32]).unwrap();
    let env = as_(&r, COPIER);
    let a = r.demand_as(&env, 2, (0, 0), Some(early));
    assert_eq!(a, Err(Rejected("the notice is too new")));
    r.demand_as(&env, 2, (0, 0), None).unwrap();
    r.now += r.l1.params.response + 2 * MINUTE;
    let expired = r.batches.timeout(2, (0, 0)).unwrap();
    let env = as_(&r, WATCHER);
    assert_eq!(r.submit_as(&env, &expired), paid(COPIER, DEMAND));
    assert_eq!((r.l1.bond, r.forfeited), (0, BOND));
    assert_eq!(r.due(), r.locked);
}

#[test]
fn whoever_steps_in_risks_their_own_bond() {
    let (mut r, _, _) = two_users();
    r.now += r.l1.params.stale;
    let bond = r.l1.bond;
    let post = |r: &mut Rollup, (b, s): (Built, State)| {
        r.post_as(&as_(r, [7; 28]), b, s).unwrap();
        assert_eq!(r.moved, Funds::In(BOND));
        assert_eq!(r.due(), r.locked);
    };
    let bad = false_batch(&r, 1);
    post(&mut r, bad);
    let proof = r.noticed_proof(WATCHER).expect("fraud");
    let env = as_(&r, WATCHER);
    assert_eq!(r.submit_as(&env, &proof), paid(WATCHER, BOND / 2));
    assert_eq!((r.l1.bond, r.forfeited), (bond, BOND / 2));
    // An honest one gets it back, whoever finalises.
    r.deposit([5; 32], 3 * ADA);
    let good = (r.build(&[]), r.ledger.state.clone());
    post(&mut r, good);
    r.finalize();
    assert_eq!(r.moved, paid([7; 28], BOND).unwrap());
    assert_eq!(r.due(), r.locked);
    // Then the sequencer has its turn again.
    let (b, s) = false_batch(&r, 2);
    let a = r.post_as(&as_(&r, [7; 28]), b, s);
    let why = "not the sequencer's turn to be replaced";
    assert_eq!(a, Err(Rejected(why)));
}

#[test]
fn a_demand_pays_whoever_answers_it() {
    let (mut r, mut alice, _) = two_users();
    one_more(&mut r, &mut alice);
    let ask = r.batches.demand(2, (0, 0), None).unwrap();
    let env = as_(&r, WATCHER);
    assert_eq!(r.submit_as(&env, &ask), Ok(Funds::In(DEMAND)));
    let env = as_(&r, WATCHER);
    r.answer_as(&env, 2, (0, 0)).expect("anyone may bring it");
    assert_eq!(r.moved, paid(SEQUENCER, DEMAND).unwrap());
    r.finalize();
    assert_eq!(r.moved, Funds::None);
    assert_eq!(r.due(), r.locked);
}

#[test]
fn the_bond_comes_back_when_nothing_is_waiting() {
    let (mut r, mut alice, _) = two_users();
    one_more(&mut r, &mut alice);
    assert_eq!(
        r.submit(&Action::Unbond),
        Err(Rejected("a batch is waiting"))
    );
    r.finalize();
    let env = as_(&r, WATCHER);
    let a = r.submit_as(&env, &Action::Unbond);
    assert_eq!(a, Err(Rejected("not the sequencer")));
    assert_eq!(r.submit(&Action::Unbond), paid(SEQUENCER, BOND));
    assert_eq!(r.submit(&Action::Unbond), Err(Rejected("no bond")));
    let less = MIN_AMOUNT - 1;
    let a = r.submit(&Action::Bond { amount: less });
    assert_eq!(a, Err(Rejected("bond too small")));
    assert_eq!(r.due(), r.locked);
}

#[test]
fn parameters_that_cannot_work_are_refused() {
    use tesseract_l2::settlement::Params;
    let ok = tesseract_l2::sim::params();
    assert!(ok.sane());
    let changes: [fn(&mut Params); 9] = [
        |p| p.bond = 2 * MIN_AMOUNT - 1,
        |p| p.demand = MIN_AMOUNT - 1,
        |p| p.window = 0,
        |p| p.response = 0,
        |p| p.stale = p.window + p.response,
        |p| p.quorum = 1,
        |p| p.notice = 0,
        |p| p.notice = p.window,
        |p| p.attestors[0] = p.attestors[2],
    ];
    for f in changes {
        let mut p = ok.clone();
        f(&mut p);
        assert!(!p.sane());
    }
}

/// Honest and false batches, by the sequencer and by others, in any order:
/// the contract always holds what it owes, what is at stake and the
/// penalties, and every false batch falls.
#[test]
fn bonds_and_demands_always_add_up() {
    let (mut r, mut alice, _) = two_users();
    let mut seed: Hash = [9; 32];
    let mut seen = [0; 7];
    for _ in 0..1500 {
        seed = h("rng", &[&seed]);
        let who = [seed[1] % 3 + 1; 28];
        let honest = r.proof().is_none();
        match seed[0] % 8 {
            0 | 1 if honest && r.batches.live.len() < 5 => {
                if r.l1.bond < BOND {
                    r.submit(&Action::Bond { amount: BOND }).unwrap();
                }
                one_more(&mut r, &mut alice);
                seen[0] += 1;
            }
            2 if honest && seed[6] % 6 == 0 => {
                let stale = r.l1.progress_at + r.l1.params.stale;
                let (b, s) = false_batch(&r, seed[2]);
                let env = if r.now >= stale {
                    as_(&r, who)
                } else {
                    r.env()
                };
                if r.post_as(&env, b, s).is_ok() {
                    seen[1] += 1;
                    seen[6] += u32::from(matches!(r.moved, Funds::In(_)));
                }
            }
            3 | 4 if !r.batches.live.is_empty() => {
                let i = seed[3] as usize % r.batches.live.len();
                let n = r.batches.live[i].tip.number;
                let record = u64::from(seed[4]) % GROUP as u64;
                let env = as_(&r, who);
                let notice = (seed[7] % 2 == 0).then(|| {
                    // Not waiting would make it useless.
                    r.notice(who, (n, demand_place(0, record)))
                });
                let env = Env {
                    from: r.now,
                    to: r.now + MINUTE,
                    shown: r.tokens.clone(),
                    ..env
                };
                seen[2] += u32::from(r.demand_as(&env, n, (0, record), notice).is_ok());
            }
            5 => {
                let p = if seed[7] % 2 == 0 {
                    r.proof()
                } else {
                    r.noticed_proof(who)
                };
                if let Some(p) = p {
                    let env = as_(&r, COPIER);
                    r.submit_as(&env, &p).expect("the proof stands");
                    seen[3] += 1;
                }
            }
            _ => {
                // Every demand that can be answered is, before time passes.
                let open: Vec<u64> = r.batches.live.iter().map(|b| b.tip.number).collect();
                for (n, j) in open
                    .iter()
                    .flat_map(|n| (0..GROUP as u64).map(move |j| (*n, j)))
                {
                    if r.batches.asked(n, (0, j)).is_ok() {
                        let env = as_(&r, who);
                        seen[4] += u32::from(r.answer_as(&env, n, (0, j)).is_ok());
                    }
                }
                r.now += u64::from(seed[5]) * 10 * MINUTE;
                let env = as_(&r, who);
                if honest && r.finalize_as(&env).is_ok() {
                    seen[5] += 1;
                }
            }
        }
        assert_eq!(r.due(), r.locked);
    }
    assert!(seen.iter().all(|n| *n > 3), "{seen:?}");
}
