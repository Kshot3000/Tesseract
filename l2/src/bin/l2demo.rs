//! One run of the layer 2 against the contract model, from deposit to
//! payout, with a thief in the middle.
//!
//!     cargo run --release --bin l2demo

use std::time::Instant;

use tesseract_l2::plutus;
use tesseract_l2::settlement::entry;
use tesseract_l2::sim::{cardano_dest, Rollup, User, MINUTE};
use tesseract_l2::state::{Record, State, CHAIN_CARDANO, QUOTA};
use tesseract_l2::watcher::Built;

const ADA: u64 = 1_000_000;

fn main() {
    let (mut r, mut alice, mut bob) = (
        Rollup::default(),
        User::new("alice", 0),
        User::new("bob", 1),
    );
    r.deposit(alice.key.commitment(), 100 * ADA);
    r.deposit(bob.key.commitment(), 50 * ADA);
    r.commit(&[]);
    r.finalize();
    println!("Alice locks 100 ada on Cardano and Bob 50. Batch 1 is final.");

    let mut l = r.ledger.clone();
    let mut txs = vec![];
    for i in 0..QUOTA {
        for (u, to) in [(&mut alice, 1), (&mut bob, 0)] {
            let rec = Record::Transfer {
                from: u.index,
                to,
                amount: ADA + i,
            };
            txs.push(u.sign(&r.id, &l, &rec));
        }
        l.accounts[0].nonce += 1;
        l.accounts[1].nonce += 1;
    }
    let t = Instant::now();
    let (commit, _) = r.commit_as(&r.env(), &txs).unwrap();
    let took = t.elapsed();
    let b = r.posted.back().unwrap();
    let posted = plutus::action(&commit).cbor().len();
    let sigs: usize = b.sigs.iter().flatten().map(Vec::len).sum();
    println!(
        "They send {} fee-free transfers. The sequencer checks every signature in {:.1} ms.\n  \
         On Cardano: {posted} bytes. Held back unless asked for: {sigs} bytes of signatures.",
        txs.len(),
        took.as_secs_f64() * 1e3
    );
    r.finalize();

    let honest = r.ledger.clone();
    let stolen = Record::Transfer {
        from: 0,
        to: 1,
        amount: 50 * ADA,
    };
    let bad = State {
        accounts_root: [0x66; 32],
        ..r.ledger.state.clone()
    };
    let entries = vec![entry(&bad.root(), &stolen.encode())];
    let b = Built {
        entries,
        ..Built::default()
    };
    r.post_as(&r.env(), b, bad).unwrap();
    println!("The sequencer posts a batch with a made-up state.");
    let proof = r.noticed_proof([0x3a; 28]).unwrap();
    let reward = r.submit(&proof).unwrap();
    println!(
        "A watcher's fraud proof ({} bytes) reverts it, an hour after their notice, \
         and pays them {reward:?}. Pending batches: {}.",
        plutus::action(&proof).cbor().len(),
        r.batches.live.len()
    );

    let out = Record::Withdraw {
        from: 1,
        chain: CHAIN_CARDANO,
        dest: cardano_dest([0xb0; 28]),
        amount: 40 * ADA,
    };
    let (rec, sig) = bob.sign(&r.id, &honest, &out);
    r.force(&rec, &sig);
    r.now += r.l1.params.stale;
    let b = r.build(&[]);
    let mut env = r.env();
    env.signers = vec![[0xb0; 28]];
    r.post_as(&env, b, r.ledger.state.clone()).unwrap();
    println!(
        "The sequencer goes silent. Bob forces his exit on Cardano and, after {} hours, \
         posts the batch himself, with a bond.",
        r.l1.params.stale / (60 * MINUTE)
    );
    r.finalize();
    println!("Cardano pays: {:?}", r.claim(0).unwrap());
    assert_eq!(r.due(), r.locked);
    println!(
        "The contract holds {} lovelace: {} for the layer 2, {} at stake and {} in penalties.",
        r.locked,
        r.owed(),
        r.held(),
        r.forfeited
    );
}
