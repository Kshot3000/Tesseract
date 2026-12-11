//! Restore-exposure pins for the three hash-KES signing paths SPEC §12
//! records as "not wired to an anchor" (issue #223): the Peras vote, the
//! AURA seal, and the GRANDPA precommit.
//!
//! As coded, each path carries only the in-memory `last_signed` guard
//! inside `HashKesSecret::sign`; no checkpoint or anchor state is
//! consulted. The restore these paths can experience as coded is a fresh
//! key from the same seed (deterministic derivation), which resets that
//! guard. Each test pins, per path: the live key releases a signature at
//! (period, offset) and refuses a different message there; a fresh key
//! from the same seed releases a different message at the same
//! (period, offset); and both signatures verify under that path's real
//! verifier.
//!
//! Measurement only — no anchor or checkpoint wiring is adopted here.
//! Step-1 model frozen before these tests were written:
//! `bench/results/kes-restore-exposure-223.md`. Adjacent lanes untouched:
//! #158 (cross-period checkpoint rollback), #219/#222 (anchored forger),
//! #214/#218 (wire sweeps/fuzz).

use tesseract::aura::{self, AuraChainState, AuraConfig, AuraError, AuraSeal, AURA_ENGINE_ID};
use tesseract::grandpa::{self, DigestItem, Precommit, SubstrateHeader};
use tesseract::hash::Hash;
use tesseract::hashkes::{self, HashKesSecret, HashKesSignature};
use tesseract::profile::{demo_chain, vote_key_seed, Protocol};
use tesseract::vote::{self, Committee};
use tesseract::wire;

const ROUNDS: u64 = 8;

// ------------------------------------------------------------- vote path

fn vote_seed() -> Hash {
    [7u8; 32]
}

fn vote_committee(pk: Hash) -> Committee {
    Committee {
        keys: vec![pk],
        max_periods: 2,
        rounds_per_period: ROUNDS,
        scheme_id: 0x03,
    }
}

/// The vote path (`vote::cast`): a seed-only restore re-opens a released
/// round, and both votes verify.
#[test]
fn vote_path_seed_restore_reopens_a_released_round() {
    let mut k1 = HashKesSecret::generate(&vote_seed(), 2, ROUNDS);
    let c = vote_committee(k1.public_key());
    let round = 3; // period 0, offset 3
    let b1 = [1u8; 32];
    let b2 = [2u8; 32];

    // The live key releases the first vote for this round.
    let v1 = vote::cast(&mut k1, &c, 0, round, &b1).expect("first vote released");
    assert!(vote::verify_vote(&c, round, &b1, &v1));

    // Control: the same live key refuses a different block in the same
    // round (the in-memory guard works in-process).
    assert!(
        vote::cast(&mut k1, &c, 0, round, &b2).is_none(),
        "live key must refuse the same round"
    );

    // Restore as coded for this path: a fresh key from the same seed.
    let mut k2 = HashKesSecret::generate(&vote_seed(), 2, ROUNDS);
    let v2 = vote::cast(&mut k2, &c, 0, round, &b2);
    assert!(
        v2.is_some(),
        "seed-only restore must re-open (period 0, offset 3)"
    );
    let v2 = v2.unwrap();

    // Both signatures verify under the path's real verifier.
    assert!(vote::verify_vote(&c, round, &b1, &v1), "original verifies");
    assert!(vote::verify_vote(&c, round, &b2, &v2), "re-signed verifies");
}

// ------------------------------------------------------------- AURA path

fn aura_config(chain: tesseract::profile::ChainId, pk: Hash) -> AuraConfig {
    AuraConfig {
        chain,
        authorities: vec![pk],
        first_slot: 1_000,
        turns_per_period: ROUNDS,
        max_periods: 4,
        allowed_drift: 2,
    }
}

fn unsealed(parent: &SubstrateHeader, slot: u64, state_root: [u8; 32]) -> SubstrateHeader {
    SubstrateHeader {
        parent_hash: parent.hash(),
        number: parent.number + 1,
        state_root,
        extrinsics_root: [3; 32],
        digest: vec![DigestItem::PreRuntime(
            AURA_ENGINE_ID,
            slot.to_le_bytes().to_vec(),
        )],
    }
}

fn genesis() -> SubstrateHeader {
    SubstrateHeader {
        parent_hash: [0; 32],
        number: 0,
        state_root: [1; 32],
        extrinsics_root: [2; 32],
        digest: vec![],
    }
}

/// The full seal of `h` and the point it signs (the header minus the seal).
fn full_seal(cfg: &AuraConfig, h: &SubstrateHeader) -> (Hash, HashKesSignature) {
    let DigestItem::Seal(_, bytes) = h.digest.last().unwrap().clone() else {
        panic!("no seal");
    };
    let seal = wire::decode_aura_seal(&bytes, cfg.max_periods, cfg.turns_per_period)
        .expect("seal decodes");
    let AuraSeal::Full(sig) = seal else {
        panic!("expected the full form");
    };
    let mut pre = h.clone();
    pre.digest.pop();
    let slot = aura::slot_of(h).unwrap();
    (aura::seal_point(&cfg.chain, &pre.hash(), slot), sig)
}

/// The AURA path (`aura::seal`): a seed-only restore re-opens a released
/// turn; both full seals verify under the author key, and on a branch that
/// never saw the first, the re-signed seal imports.
#[test]
fn aura_path_seed_restore_reopens_a_released_turn() {
    let chain = demo_chain("midnight");
    let seed = vote_key_seed(&[1; 32], &chain, Protocol::MidnightAura, 0);
    let mut k1 = HashKesSecret::generate(&seed, 4, ROUNDS);
    let cfg = aura_config(chain, k1.public_key());
    let slot = 1_000; // turn 0: period 0, offset 0
    let g = genesis();

    // The live key releases the first seal for this slot (full form: no
    // anchor on the branch yet).
    let h1 = aura::seal(&cfg, unsealed(&g, slot, [10; 32]), &mut k1, false)
        .expect("first seal released");

    // Control: the same live key refuses a different block for the same
    // slot (an AURA equivocation the honest signer refuses).
    assert!(
        aura::seal(&cfg, unsealed(&g, slot, [77; 32]), &mut k1, false).is_none(),
        "live key must refuse the same turn"
    );

    // Restore as coded for this path: a fresh key from the same seed.
    let mut k2 = HashKesSecret::generate(&seed, 4, ROUNDS);
    let h2 = aura::seal(&cfg, unsealed(&g, slot, [77; 32]), &mut k2, false);
    assert!(h2.is_some(), "seed-only restore must re-open turn 0");
    let h2 = h2.unwrap();

    // Both full seals verify under the path's KES verifier (the same call
    // `AuraChainState::check_header` makes for a full seal).
    let (p1, s1) = full_seal(&cfg, &h1);
    let (p2, s2) = full_seal(&cfg, &h2);
    assert!(
        hashkes::verify_and_anchor(
            &cfg.authorities[0],
            cfg.max_periods,
            cfg.turns_per_period,
            0,
            0,
            &p1,
            &s1
        )
        .is_some(),
        "original seal verifies"
    );
    assert!(
        hashkes::verify_and_anchor(
            &cfg.authorities[0],
            cfg.max_periods,
            cfg.turns_per_period,
            0,
            0,
            &p2,
            &s2
        )
        .is_some(),
        "re-signed seal verifies"
    );

    // Via the real import verifier: the branch that imported the first
    // seal refuses the second by slot order (branch state, not the key's
    // no-reuse guard), while a fresh branch state accepts it.
    let mut st = AuraChainState::default();
    assert_eq!(st.check_header(&cfg, &h1, slot), Ok((slot, 0)));
    assert_eq!(
        st.check_header(&cfg, &h2, slot),
        Err(AuraError::SlotNotIncreasing { slot, parent: slot })
    );
    let mut fresh = AuraChainState::default();
    assert_eq!(
        fresh.check_header(&cfg, &h2, slot),
        Ok((slot, 0)),
        "a fresh branch state accepts the re-signed seal"
    );
}

// ---------------------------------------------------------- GRANDPA path

fn grandpa_voters(pk: Hash) -> grandpa::VoterSet {
    let chain = demo_chain("midnight");
    grandpa::VoterSet {
        chain,
        set_id: 4,
        committee: Committee {
            keys: vec![pk],
            max_periods: 2,
            rounds_per_period: ROUNDS,
            scheme_id: 3,
        },
        weights: vec![1],
    }
}

/// The GRANDPA path (`grandpa::sign_precommit`, delegating to
/// `vote::cast`): a seed-only restore re-opens a released round with a
/// different target, and both signatures verify through the exact closure
/// `GrandpaJustification::verify` uses.
#[test]
fn grandpa_path_seed_restore_reopens_a_released_round() {
    let chain = demo_chain("midnight");
    let seed = vote_key_seed(&[1; 32], &chain, Protocol::MidnightPrecommit, 4);
    let mut k1 = HashKesSecret::generate(&seed, 2, ROUNDS);
    let vs = grandpa_voters(k1.public_key());
    let round = 3; // period 0, offset 3
    let p1 = Precommit {
        target_hash: [11; 32],
        target_number: 5,
    };
    let p2 = Precommit {
        target_hash: [22; 32],
        target_number: 6,
    };

    // The live key releases the first precommit for this round.
    let sp1 =
        grandpa::sign_precommit(&mut k1, &vs, 0, round, p1).expect("first precommit released");

    // Control: the same live key refuses a different target in the same
    // round.
    assert!(
        grandpa::sign_precommit(&mut k1, &vs, 0, round, p2).is_none(),
        "live key must refuse the same round"
    );

    // Restore as coded for this path: a fresh key from the same seed.
    let mut k2 = HashKesSecret::generate(&seed, 2, ROUNDS);
    let sp2 = grandpa::sign_precommit(&mut k2, &vs, 0, round, p2);
    assert!(
        sp2.is_some(),
        "seed-only restore must re-open (period 0, offset 3)"
    );
    let sp2 = sp2.unwrap();

    // Both signatures verify through the exact closure
    // `GrandpaJustification::verify` passes as `check`.
    let pt1 = grandpa::precommit_point(&vs.chain, vs.set_id, &sp1.precommit);
    let pt2 = grandpa::precommit_point(&vs.chain, vs.set_id, &sp2.precommit);
    assert!(vote::verify_vote(&vs.committee, round, &pt1, &sp1.vote));
    assert!(vote::verify_vote(&vs.committee, round, &pt2, &sp2.vote));
}
