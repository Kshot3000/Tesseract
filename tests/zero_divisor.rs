//! Issue #312: malformed zero divisors / empty authorities: entry points that
//! already carry a refusal channel (`Option` / `bool` / `Result`)
//! must refuse, not panic on division or modulo by zero. The fields
//! are public, so hand-built configs reach these paths even though
//! decoded genesis parameters are sanity-checked and no in-repo
//! caller builds a zero-round committee or an empty AURA session.

use tesseract::aura::{self, AuraChainState, AuraConfig, AuraError, AURA_ENGINE_ID};
use tesseract::grandpa::{DigestItem, SubstrateHeader};
use tesseract::hashkes::HashKesSecret;
use tesseract::params::Params;
use tesseract::profile::demo_chain;
use tesseract::vote::{self, AnchorBook, Committee, ShortVote};

fn committee() -> (Committee, HashKesSecret) {
    let key = HashKesSecret::generate(&[9; 32], 2, 8);
    let c = Committee {
        keys: vec![key.public_key()],
        max_periods: 2,
        rounds_per_period: 8,
        scheme_id: 0x03,
    };
    (c, key)
}

#[test]
fn zero_round_committee_refuses_every_vote_path() {
    let (c, mut key) = committee();
    let block = [7u8; 32];
    let anchor = vote::anchor_for(&mut key, &c, 5).unwrap();
    let mut book = AnchorBook::default();
    book.register(&c, 0, anchor).unwrap();
    let v = vote::cast(&mut key, &c, 0, 5, &block).unwrap();

    let mut zero = c.clone();
    zero.rounds_per_period = 0;
    assert!(!vote::verify_vote(&zero, 5, &block, &v));
    assert!(!vote::verify_short_vote(
        &zero,
        &book,
        5,
        &block,
        &ShortVote::from(&v)
    ));
    assert!(vote::anchor_for(&mut key, &zero, 6).is_none());
    assert!(vote::cast(&mut key, &zero, 0, 6, &block).is_none());
    // The refusal spent no one-time key: round 6 still casts normally.
    assert!(vote::cast(&mut key, &c, 0, 6, &block).is_some());
}

fn aura() -> (AuraConfig, HashKesSecret, SubstrateHeader) {
    let key = HashKesSecret::generate(&[3; 32], 4, 8);
    let cfg = AuraConfig {
        chain: demo_chain("midnight"),
        authorities: vec![key.public_key()],
        first_slot: 1_000,
        turns_per_period: 8,
        max_periods: 4,
        allowed_drift: 2,
    };
    let header = SubstrateHeader {
        parent_hash: [0; 32],
        number: 1,
        state_root: [1; 32],
        extrinsics_root: [2; 32],
        digest: vec![DigestItem::PreRuntime(
            AURA_ENGINE_ID,
            1_000u64.to_le_bytes().to_vec(),
        )],
    };
    (cfg, key, header)
}

#[test]
fn empty_or_zero_turn_aura_session_refuses() {
    let (cfg, mut key, header) = aura();
    let sealed = aura::seal(&cfg, header.clone(), &mut key, false).unwrap();

    let mut empty = cfg.clone();
    empty.authorities.clear();
    let mut zero_turns = cfg.clone();
    zero_turns.turns_per_period = 0;
    assert_eq!(empty.author_of(1_000), None);
    for bad in [&empty, &zero_turns] {
        assert_eq!(bad.key_position(1_000), None);
        assert!(!AuraChainState::default().anchored_for(bad, 1_000));
        assert!(aura::seal(bad, header.clone(), &mut key, false).is_none());
        assert_eq!(
            AuraChainState::default().check_header(bad, &sealed, 1_000),
            Err(AuraError::OutOfKeyRange)
        );
    }
}

#[test]
fn zero_kes_period_length_has_no_period() {
    let mut p = Params::small();
    p.slots_per_kes_period = 0;
    assert_eq!(p.kes_period_of(0), None);
    assert_eq!(p.kes_period_of(u64::MAX), None);
}

#[test]
fn ordinary_configs_are_unchanged() {
    let (c, mut key) = committee();
    let v = vote::cast(&mut key, &c, 0, 5, &[7; 32]).unwrap();
    assert!(vote::verify_vote(&c, 5, &[7; 32], &v));
    let (cfg, _, _) = aura();
    assert_eq!(cfg.author_of(1_000), Some(0));
    assert_eq!(cfg.key_position(1_000), Some((0, 0)));
    assert_eq!(Params::small().kes_period_of(300), Some(1));
}
