//! Post-quantum AURA seals for Midnight (SPEC §9, `src/aura.rs`).

use tesseract::aura::{self, AuraChainState, AuraConfig, AuraError, AuraSeal, AURA_ENGINE_ID};
use tesseract::grandpa::{DigestItem, SubstrateHeader};
use tesseract::hashkes::HashKesSecret;
use tesseract::profile::{demo_chain, vote_key_seed, Protocol};
use tesseract::wire;

const N: usize = 4;
const TURNS: u64 = 8;
const PERIODS: u32 = 4;

fn setup(chain_name: &str) -> (AuraConfig, Vec<HashKesSecret>) {
    let chain = demo_chain(chain_name);
    let keys: Vec<HashKesSecret> = (0..N)
        .map(|i| {
            HashKesSecret::generate(
                &vote_key_seed(&[i as u8 + 1; 32], &chain, Protocol::MidnightAura, 0),
                PERIODS,
                TURNS,
            )
        })
        .collect();
    let cfg = AuraConfig {
        chain,
        authorities: keys.iter().map(|k| k.public_key()).collect(),
        first_slot: 1_000,
        turns_per_period: TURNS,
        max_periods: PERIODS,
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

fn genesis() -> SubstrateHeader {
    SubstrateHeader {
        parent_hash: [0; 32],
        number: 0,
        state_root: [1; 32],
        extrinsics_root: [2; 32],
        digest: vec![],
    }
}

/// Author and import `count` blocks in consecutive slots from `slot`.
fn extend(
    cfg: &AuraConfig,
    keys: &mut [HashKesSecret],
    state: &mut AuraChainState,
    tip: &mut SubstrateHeader,
    slot: u64,
    count: u64,
) -> Vec<SubstrateHeader> {
    let mut out = Vec::new();
    for s in slot..slot + count {
        let a = cfg.author_of(s).unwrap();
        let h = aura::seal(
            cfg,
            unsealed(tip, s),
            &mut keys[a],
            state.anchored_for(cfg, s),
        )
        .unwrap();
        assert_eq!(state.check_header(cfg, &h, s), Ok((s, a)));
        *tip = h.clone();
        out.push(h);
    }
    out
}

fn seal_of(h: &SubstrateHeader, cfg: &AuraConfig) -> AuraSeal {
    match h.digest.last() {
        Some(DigestItem::Seal(_, b)) => {
            wire::decode_aura_seal(b, cfg.max_periods, cfg.turns_per_period).unwrap()
        }
        _ => panic!("no seal"),
    }
}

#[test]
fn an_honest_chain_seals_full_once_per_author_and_period() {
    let (cfg, mut keys) = setup("midnight");
    let mut st = AuraChainState::default();
    let mut tip = genesis();
    // Three periods' worth of turns for every author.
    let blocks = extend(
        &cfg,
        &mut keys,
        &mut st,
        &mut tip,
        1_000,
        N as u64 * TURNS * 3,
    );
    let full = blocks
        .iter()
        .filter(|h| matches!(seal_of(h, &cfg), AuraSeal::Full(_)))
        .count();
    assert_eq!(full, N * 3, "one full seal per author per period");
    let size = |i: usize| blocks[i].encode().len();
    // The first block of each author is full, its next is short and smaller.
    assert!(size(0) > size(N) + 600, "{} vs {}", size(0), size(N));
}

#[test]
fn a_seal_by_the_wrong_author_or_over_changed_bytes_fails() {
    let (cfg, mut keys) = setup("midnight");
    let g = genesis();
    // Slot 1,001 belongs to authority 1; authority 2 seals it.
    // Sealed under a session naming key 2 as that author (issue
    // #349: `seal` itself now refuses the wrong key), then checked
    // against the real session.
    let mut swapped = cfg.clone();
    swapped.authorities.swap(1, 2);
    let wrong = aura::seal(&swapped, unsealed(&g, 1_001), &mut keys[2], false).unwrap();
    let mut st = AuraChainState::default();
    assert_eq!(
        st.check_header(&cfg, &wrong, 1_001),
        Err(AuraError::BadSignature)
    );
    // The right author, then a changed state root under the same seal.
    let mut h = aura::seal(&cfg, unsealed(&g, 1_001), &mut keys[1], false).unwrap();
    h.state_root[0] ^= 1;
    assert_eq!(
        st.check_header(&cfg, &h, 1_001),
        Err(AuraError::BadSignature)
    );
    // A changed slot digest moves the slot to another author's turn.
    let mut h = aura::seal(&cfg, unsealed(&g, 1_005), &mut keys[1], false).unwrap();
    h.digest[0] = DigestItem::PreRuntime(AURA_ENGINE_ID, 1_009u64.to_le_bytes().to_vec());
    assert_eq!(
        st.check_header(&cfg, &h, 1_009),
        Err(AuraError::BadSignature)
    );
}

#[test]
fn a_seal_for_one_chain_does_not_verify_on_another() {
    let (cfg, mut keys) = setup("midnight");
    let h = aura::seal(&cfg, unsealed(&genesis(), 1_000), &mut keys[0], false).unwrap();
    let mut other = cfg.clone();
    other.chain = demo_chain("midnight-testnet");
    let mut st = AuraChainState::default();
    assert_eq!(
        st.check_header(&other, &h, 1_000),
        Err(AuraError::BadSignature)
    );
    assert!(st.check_header(&cfg, &h, 1_000).is_ok());
}

#[test]
fn slots_must_increase_and_not_run_ahead_of_the_clock() {
    let (cfg, mut keys) = setup("midnight");
    let mut st = AuraChainState::default();
    let mut tip = genesis();
    extend(&cfg, &mut keys, &mut st, &mut tip, 1_000, 4);
    // Slot 1,003 again (a second block for an imported slot).
    let mut k3 = HashKesSecret::generate(
        &vote_key_seed(&[4; 32], &cfg.chain, Protocol::MidnightAura, 0),
        PERIODS,
        TURNS,
    );
    let again = aura::seal(&cfg, unsealed(&tip, 1_003), &mut k3, true).unwrap();
    assert_eq!(
        st.check_header(&cfg, &again, 1_010),
        Err(AuraError::SlotNotIncreasing {
            slot: 1_003,
            parent: 1_003
        })
    );
    let ahead = aura::seal(&cfg, unsealed(&tip, 1_008), &mut keys[0], true).unwrap();
    assert_eq!(
        st.check_header(&cfg, &ahead, 1_005),
        Err(AuraError::SlotInFuture {
            slot: 1_008,
            now: 1_005
        })
    );
    assert!(st.check_header(&cfg, &ahead, 1_006).is_ok());
}

#[test]
fn the_key_signs_each_turn_once() {
    let (cfg, mut keys) = setup("midnight");
    let g = genesis();
    assert!(aura::seal(&cfg, unsealed(&g, 1_000), &mut keys[0], false).is_some());
    // A second block for the same slot (AURA equivocation): refused.
    let mut other = unsealed(&g, 1_000);
    other.state_root = [77; 32];
    assert!(aura::seal(&cfg, other, &mut keys[0], false).is_none());
}

#[test]
fn each_header_has_one_valid_seal_form_per_branch() {
    let (cfg, mut keys) = setup("midnight");
    let mut st = AuraChainState::default();
    let mut tip = genesis();
    extend(&cfg, &mut keys, &mut st, &mut tip, 1_000, N as u64);
    // Author 0's anchor for period 0 is on the branch: a full seal for its
    // next turn is refused, the short one is accepted.
    let mut twin = HashKesSecret::generate(
        &vote_key_seed(&[1; 32], &cfg.chain, Protocol::MidnightAura, 0),
        PERIODS,
        TURNS,
    );
    let full = aura::seal(&cfg, unsealed(&tip, 1_004), &mut twin, false).unwrap();
    assert_eq!(
        st.check_header(&cfg, &full, 1_004),
        Err(AuraError::AnchorAlreadyOnChain {
            author: 0,
            period: 0
        })
    );
    let short = aura::seal(&cfg, unsealed(&tip, 1_004), &mut keys[0], true).unwrap();
    assert!(st.check_header(&cfg, &short, 1_004).is_ok());
    // On a branch that never saw author 0's anchor, a short seal is refused.
    let mut fresh = AuraChainState::default();
    assert_eq!(
        fresh.check_header(&cfg, &short, 1_004),
        Err(AuraError::NoAnchor {
            author: 0,
            period: 0
        })
    );
}

#[test]
fn malformed_headers_are_refused() {
    let (cfg, mut keys) = setup("midnight");
    let g = genesis();
    let h = aura::seal(&cfg, unsealed(&g, 1_000), &mut keys[0], false).unwrap();
    let mut st = AuraChainState::default();
    // No seal, or a seal that is not last.
    let mut no_seal = h.clone();
    no_seal.digest.pop();
    assert_eq!(
        st.check_header(&cfg, &no_seal, 1_000),
        Err(AuraError::NoSeal)
    );
    let mut moved = h.clone();
    moved.digest.push(DigestItem::Other(vec![1]));
    assert_eq!(st.check_header(&cfg, &moved, 1_000), Err(AuraError::NoSeal));
    // Two slot digests.
    let mut two = h.clone();
    two.digest.insert(
        0,
        DigestItem::PreRuntime(AURA_ENGINE_ID, 1_000u64.to_le_bytes().to_vec()),
    );
    assert_eq!(
        st.check_header(&cfg, &two, 1_000),
        Err(AuraError::MultipleSlots)
    );
    // Truncated and padded seal bytes.
    let DigestItem::Seal(id, bytes) = h.digest.last().unwrap().clone() else {
        unreachable!()
    };
    for bad in [
        bytes[..bytes.len() - 1].to_vec(),
        [bytes.clone(), vec![0]].concat(),
    ] {
        let mut m = h.clone();
        *m.digest.last_mut().unwrap() = DigestItem::Seal(id, bad);
        assert!(matches!(
            st.check_header(&cfg, &m, 1_000),
            Err(AuraError::BadSeal(_))
        ));
    }
    // Before the session or past the key's last period.
    let early = aura::seal(&cfg, unsealed(&g, 999), &mut keys[3], false);
    assert!(early.is_none());
    assert!(st.check_header(&cfg, &h, 1_000).is_ok());
}
