//! Issue #319: cached period anchors must be keyed by the public key
//! they were verified under, not by seat/author index. A book or chain
//! state that outlives a rotation must neither accept the retired key
//! nor lock out its successor (the ledger's header anchors already
//! key by public key).

use tesseract::aura::{self, AuraChainState, AuraConfig, AURA_ENGINE_ID};
use tesseract::grandpa::{DigestItem, SubstrateHeader};
use tesseract::hashkes::HashKesSecret;
use tesseract::profile::demo_chain;
use tesseract::vote::{
    anchor_for, cast, verify_short_vote, verify_vote, AnchorBook, Committee, ShortVote,
};

// ---------------------------------------------------------------- votes

/// A 3-seat committee, seat 0's anchor for period 1 registered, and
/// the same committee with seat 0 rotated to a fresh key.
fn rotated_committee() -> (
    Committee,
    Committee,
    Vec<HashKesSecret>,
    HashKesSecret,
    AnchorBook,
) {
    let mut keys: Vec<HashKesSecret> = (0..3u8)
        .map(|i| HashKesSecret::generate(&[i + 10; 32], 2, 8))
        .collect();
    let c = Committee {
        keys: keys.iter().map(HashKesSecret::public_key).collect(),
        max_periods: 2,
        rounds_per_period: 8,
        scheme_id: 0x03,
    };
    let mut book = AnchorBook::default();
    let a = anchor_for(&mut keys[0], &c, 9).unwrap();
    book.register(&c, 0, a).unwrap();
    let successor = HashKesSecret::generate(&[99; 32], 2, 8);
    let mut c2 = c.clone();
    c2.keys[0] = successor.public_key();
    (c, c2, keys, successor, book)
}

#[test]
fn retired_seat_key_short_vote_refused_after_rotation() {
    let (c, c2, mut keys, _s, book) = rotated_committee();
    let b = [5u8; 32];
    let v = cast(&mut keys[0], &c, 0, 9, &b).unwrap();
    assert!(verify_short_vote(&c, &book, 9, &b, &ShortVote::from(&v)));
    assert!(!verify_vote(&c2, 9, &b, &v), "full form already refused");
    assert!(
        !verify_short_vote(&c2, &book, 9, &b, &ShortVote::from(&v)),
        "short form must not verify a retired key under the new committee"
    );
}

#[test]
fn successor_anchor_registers_and_verifies() {
    let (_c, c2, _keys, mut successor, mut book) = rotated_committee();
    let b = [5u8; 32];
    let a = anchor_for(&mut successor, &c2, 9).unwrap();
    assert_eq!(book.register(&c2, 0, a), Ok(()), "no Conflict lockout");
    let v = cast(&mut successor, &c2, 0, 9, &b).unwrap();
    assert!(verify_short_vote(&c2, &book, 9, &b, &ShortVote::from(&v)));
}

// ----------------------------------------------------------------- AURA

fn session(seed_base: u8, first_slot: u64) -> (AuraConfig, Vec<HashKesSecret>) {
    let keys: Vec<HashKesSecret> = (0..4u8)
        .map(|i| HashKesSecret::generate(&[seed_base + i; 32], 4, 8))
        .collect();
    let cfg = AuraConfig {
        chain: demo_chain("midnight"),
        authorities: keys.iter().map(HashKesSecret::public_key).collect(),
        first_slot,
        turns_per_period: 8,
        max_periods: 4,
        allowed_drift: 2,
    };
    (cfg, keys)
}

fn unsealed(parent: &SubstrateHeader, slot: u64) -> SubstrateHeader {
    SubstrateHeader {
        parent_hash: parent.hash(),
        number: parent.number + 1,
        state_root: [slot as u8; 32],
        extrinsics_root: [3; 32],
        digest: vec![DigestItem::PreRuntime(
            AURA_ENGINE_ID,
            slot.to_le_bytes().to_vec(),
        )],
    }
}

/// Session 0 imported slot 1000 (author 0, period 0, full seal);
/// session 1 starts at 1004 with fresh per-session keys, so slot 1008
/// is author 0, period 0 again. The state must carry over: it alone
/// holds the slot-must-increase check.
fn carried_state() -> (
    AuraConfig,
    Vec<HashKesSecret>,
    Vec<HashKesSecret>,
    AuraChainState,
    SubstrateHeader,
) {
    let (cfg, mut keys) = session(1, 1_000);
    let genesis = SubstrateHeader {
        parent_hash: [0; 32],
        number: 0,
        state_root: [1; 32],
        extrinsics_root: [2; 32],
        digest: vec![],
    };
    let mut state = AuraChainState::default();
    let h = aura::seal(&cfg, unsealed(&genesis, 1_000), &mut keys[0], false).unwrap();
    assert_eq!(state.check_header(&cfg, &h, 1_000), Ok((1_000, 0)));
    let (cfg2, keys2) = session(50, 1_004);
    (cfg2, keys, keys2, state, h)
}

#[test]
fn retired_session_key_short_seal_refused() {
    let (cfg2, mut old, _new, mut state, tip) = carried_state();
    // Sealed under a session still naming the retired key (issue
    // #349: `seal` itself now refuses it under the new session),
    // then checked against the new session.
    let mut stale = cfg2.clone();
    stale.authorities[0] = old[0].public_key();
    let h = aura::seal(&stale, unsealed(&tip, 1_008), &mut old[0], true).unwrap();
    assert!(
        state.check_header(&cfg2, &h, 1_008).is_err(),
        "retired session key must not seal under the new session"
    );
}

#[test]
fn successor_session_full_seal_accepted() {
    let (cfg2, _old, mut new, mut state, tip) = carried_state();
    assert!(
        !state.anchored_for(&cfg2, 1_008),
        "stale anchor not current"
    );
    let h = aura::seal(&cfg2, unsealed(&tip, 1_008), &mut new[0], false).unwrap();
    assert_eq!(state.check_header(&cfg2, &h, 1_008), Ok((1_008, 0)));
    assert!(state.anchored_for(&cfg2, 1_012));
}
