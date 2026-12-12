//! Issue #349: a signing wrapper must refuse a key that is not the
//! named seat/author, or whose tree shape the declared committee
//! cannot verify, before touching the forward-only hash-KES key.
//! Issue #341 closed the unknown-seat case; the in-range wrong seat
//! still returned a vote every verifier refuses while evolving away
//! earlier periods, and a wider declared period evolved the key
//! before `sign` refused the offset. AURA sealing had the same
//! external-key pattern.

use tesseract::aura::{self, AuraConfig, AURA_ENGINE_ID};
use tesseract::grandpa::{sign_precommit, DigestItem, Precommit, SubstrateHeader, VoterSet};
use tesseract::hashkes::HashKesSecret;
use tesseract::peras::{cast_vote, PerasCommittee, Point};
use tesseract::profile::demo_chain;
use tesseract::vote::{cast, verify_vote, Committee};

const B: [u8; 32] = [7; 32];

fn key(i: u64, periods: u32, slots: u64) -> HashKesSecret {
    let mut seed = [0u8; 32];
    seed[..8].copy_from_slice(&i.to_le_bytes());
    HashKesSecret::generate(&seed, periods, slots)
}

fn committee(keys: &[HashKesSecret], max_periods: u32, rounds: u64) -> Committee {
    Committee {
        keys: keys.iter().map(HashKesSecret::public_key).collect(),
        max_periods,
        rounds_per_period: rounds,
        scheme_id: 0x03,
    }
}

#[test]
fn wrong_in_range_seat_keeps_the_key() {
    let mut ks = vec![key(0, 4, 8), key(1, 4, 8)];
    let c = committee(&ks, 4, 8);
    // Round 20 is period 2: pre-fix this returned Some (unverifiable
    // under seat 1) and erased periods 0-1 of key 0.
    assert!(cast(&mut ks[0], &c, 1, 20, &B).is_none());
    assert_eq!(ks[0].period(), 0);
    let v = cast(&mut ks[0], &c, 0, 3, &B).unwrap();
    assert!(verify_vote(&c, 3, &B, &v));
}

#[test]
fn mismatched_shape_refusal_keeps_the_key() {
    // Declared period wider than the key's: round 24 is period 1,
    // offset 8, which an 8-slot key cannot sign. Pre-fix the key
    // evolved to period 1 before the offset was refused.
    let mut k = key(0, 4, 8);
    let wide = Committee {
        keys: vec![k.public_key()],
        max_periods: 4,
        rounds_per_period: 16,
        scheme_id: 0x03,
    };
    assert!(cast(&mut k, &wide, 0, 24, &B).is_none());
    assert_eq!(k.period(), 0);
    let c = Committee {
        rounds_per_period: 8,
        ..wide
    };
    let v = cast(&mut k, &c, 0, 3, &B).unwrap();
    assert!(verify_vote(&c, 3, &B, &v));

    // Top-tree depth mismatch: an 8-period key under a 4-period
    // committee signs paths the verifier refuses on length.
    let mut k = key(2, 8, 8);
    let short = Committee {
        keys: vec![k.public_key()],
        max_periods: 4,
        rounds_per_period: 8,
        scheme_id: 0x03,
    };
    assert!(cast(&mut k, &short, 0, 20, &B).is_none());
    assert_eq!(k.period(), 0);
    // Same depth, truncated lifetime (5 and 8 periods share depth
    // 3) is what the verifier intentionally accepts in range, so
    // the preflight must not demand exact parameter equality.
    let truncated = Committee {
        max_periods: 5,
        ..short
    };
    let v = cast(&mut k, &truncated, 0, 3, &B).unwrap();
    assert!(verify_vote(&truncated, 3, &B, &v));
}

#[test]
fn peras_and_grandpa_wrong_seat_keep_the_key() {
    let mut ks = vec![key(0, 4, 8), key(1, 4, 8)];
    let c = committee(&ks, 4, 8);
    let pc = PerasCommittee {
        chain: demo_chain("cardano"),
        committee: c.clone(),
        weights: vec![1, 1],
    };
    let p = Point { slot: 10, hash: B };
    assert!(cast_vote(&mut ks[0], &pc, 1, 20, &p).is_none());
    assert_eq!(ks[0].period(), 0);
    let voters = VoterSet {
        chain: demo_chain("midnight"),
        set_id: 1,
        committee: c,
        weights: vec![1, 1],
    };
    let pre = Precommit {
        target_hash: B,
        target_number: 5,
    };
    assert!(sign_precommit(&mut ks[0], &voters, 1, 20, pre).is_none());
    assert_eq!(ks[0].period(), 0);
    assert!(sign_precommit(&mut ks[0], &voters, 0, 3, pre).is_some());
}

fn unsealed(slot: u64) -> SubstrateHeader {
    SubstrateHeader {
        parent_hash: [0; 32],
        number: 1,
        state_root: [1; 32],
        extrinsics_root: [2; 32],
        digest: vec![DigestItem::PreRuntime(
            AURA_ENGINE_ID,
            slot.to_le_bytes().to_vec(),
        )],
    }
}

fn aura_cfg(keys: &[HashKesSecret], turns: u64) -> AuraConfig {
    AuraConfig {
        chain: demo_chain("midnight"),
        authorities: keys.iter().map(HashKesSecret::public_key).collect(),
        first_slot: 1_000,
        turns_per_period: turns,
        max_periods: 4,
        allowed_drift: 2,
    }
}

#[test]
fn aura_wrong_author_and_shape_keep_the_key() {
    let mut ks = vec![key(0, 4, 8), key(1, 4, 8)];
    let cfg = aura_cfg(&ks, 8);
    // Slot 1,032 belongs to authority 0, in period 2.
    assert!(aura::seal(&cfg, unsealed(1_032), &mut ks[1], false).is_none());
    assert_eq!(ks[1].period(), 0);
    assert!(aura::seal(&cfg, unsealed(1_001), &mut ks[1], false).is_some());

    // Declared turns wider than the key's slots: period 1, offset 8.
    let mut k = vec![key(3, 4, 8)];
    let wide = aura_cfg(&k, 16);
    assert!(aura::seal(&wide, unsealed(1_024), &mut k[0], false).is_none());
    assert_eq!(k[0].period(), 0);
    let cfg = aura_cfg(&k, 8);
    assert!(aura::seal(&cfg, unsealed(1_003), &mut k[0], false).is_some());
}
