//! Issue #345: publishing a future period's vote anchor must not
//! evolve the key:
//! `HashKesSecret::anchor_at` exists precisely so next period's anchor
//! can be registered ahead of time, but `vote::anchor_for` called
//! `evolve_to`, irreversibly destroying every earlier period — a seat
//! that pre-registered next period's anchor could no longer vote in
//! the current one.

use tesseract::hashkes::HashKesSecret;
use tesseract::vote::{
    anchor_for, cast, verify_short_vote, verify_vote, AnchorBook, Committee, ShortVote,
};

fn committee(key: &HashKesSecret) -> Committee {
    Committee {
        keys: vec![key.public_key()],
        max_periods: 3,
        rounds_per_period: 8,
        scheme_id: 0x03,
    }
}

#[test]
fn future_anchor_preserves_current_period_voting() {
    let mut key = HashKesSecret::generate(&[7; 32], 3, 8);
    let c = committee(&key);
    let b = [5u8; 32];
    // Pre-register period 2's anchor while period 0 is still active.
    let mut book = AnchorBook::default();
    let a = anchor_for(&mut key, &c, 17).unwrap();
    assert_eq!(a.period, 2);
    book.register(&c, 0, a).unwrap();
    assert_eq!(key.period(), 0, "anchor publication must not evolve");
    // Current and next periods still vote.
    let v0 = cast(&mut key, &c, 0, 2, &b).expect("current period survives");
    assert!(verify_vote(&c, 2, &b, &v0));
    let v1 = cast(&mut key, &c, 0, 9, &b).expect("period 1 survives");
    assert!(verify_vote(&c, 9, &b, &v1));
    // And the advance-registered anchor is the genuine period-2 one.
    let v2 = cast(&mut key, &c, 0, 17, &b).unwrap();
    assert!(verify_short_vote(&c, &book, 17, &b, &ShortVote::from(&v2)));
}

#[test]
fn past_period_anchor_refused_without_touching_key() {
    let mut key = HashKesSecret::generate(&[8; 32], 3, 8);
    let c = committee(&key);
    let b = [5u8; 32];
    cast(&mut key, &c, 0, 9, &b).unwrap(); // now in period 1
    assert!(anchor_for(&mut key, &c, 2).is_none(), "period 0 is gone");
    assert_eq!(key.period(), 1);
    assert!(cast(&mut key, &c, 0, 10, &b).is_some());
}

#[test]
fn current_period_anchor_still_verifies() {
    let mut key = HashKesSecret::generate(&[9; 32], 3, 8);
    let c = committee(&key);
    let b = [5u8; 32];
    let mut book = AnchorBook::default();
    book.register(&c, 0, anchor_for(&mut key, &c, 2).unwrap())
        .unwrap();
    let v = cast(&mut key, &c, 0, 2, &b).unwrap();
    assert!(verify_short_vote(&c, &book, 2, &b, &ShortVote::from(&v)));
}
