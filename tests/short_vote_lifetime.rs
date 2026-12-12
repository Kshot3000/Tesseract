//! Issue #325: the short-vote path missed issue #317's lifetime
//! bound. An `AnchorBook` records neither the committee nor the
//! lifetime an anchor was registered under, so an anchor accepted
//! under an eight-period committee must not let a period-7 short
//! vote verify under a five-period committee holding the same key.

use tesseract::hashkes::HashKesSecret;
use tesseract::vote::{
    anchor_for, cast, verify_short_vote, verify_vote, AnchorBook, Committee, ShortVote,
};

#[test]
fn short_vote_past_the_verifying_committee_lifetime_is_refused() {
    let mut key = HashKesSecret::generate(&[18; 32], 8, 8);
    let long = Committee {
        keys: vec![key.public_key()],
        max_periods: 8,
        rounds_per_period: 8,
        scheme_id: 1,
    };
    let block = [9; 32];
    let round = 56; // period 7, offset 0
    let mut book = AnchorBook::default();
    book.register(&long, 0, anchor_for(&mut key, &long, round).unwrap())
        .unwrap();
    let vote = cast(&mut key, &long, 0, round, &block).unwrap();
    let short = ShortVote::from(&vote);

    // Genuine under the lifetime it was registered and cast for.
    assert!(verify_short_vote(&long, &book, round, &block, &short));

    let short_lived = Committee {
        max_periods: 5,
        ..long.clone()
    };
    // The full vote was already refused (issue #317); the short
    // vote against the carried-over book must be refused too.
    assert!(!verify_vote(&short_lived, round, &block, &vote));
    assert!(!verify_short_vote(
        &short_lived,
        &book,
        round,
        &block,
        &short
    ));
}

#[test]
fn short_vote_in_the_last_declared_period_still_verifies() {
    let mut key = HashKesSecret::generate(&[21; 32], 5, 8);
    let committee = Committee {
        keys: vec![key.public_key()],
        max_periods: 5,
        rounds_per_period: 8,
        scheme_id: 1,
    };
    let block = [9; 32];
    let round = 39; // period 4 (the last), offset 7
    let mut book = AnchorBook::default();
    book.register(
        &committee,
        0,
        anchor_for(&mut key, &committee, round).unwrap(),
    )
    .unwrap();
    let vote = cast(&mut key, &committee, 0, round, &block).unwrap();

    assert!(verify_short_vote(
        &committee,
        &book,
        round,
        &block,
        &ShortVote::from(&vote)
    ));
}
