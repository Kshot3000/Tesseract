//! A zero-slot KES period is not a period any key can have
//! (`HashKesSecret::generate` requires slots > 0), but a slot half
//! carries no offset and `depth(0) == depth(1) == 0`, so the genuine
//! bytes of a one-slot period used to decode under zero slots too.
//! Decoder canonicality only: `verify_slot` already refuses every
//! offset at zero slots, so nothing here was forgeable.

use tesseract::aura::AuraSeal;
use tesseract::hashkes::HashKesSecret;
use tesseract::vote::{Committee, ShortVote};
use tesseract::wire::{self, WireError};

fn one_slot() -> tesseract::hashkes::SlotSig {
    let mut k = HashKesSecret::generate(&[9; 32], 1, 1);
    k.sign(0, b"m").unwrap().slot_part()
}

#[test]
fn standalone_slot_half_refuses_zero_slots() {
    let slot = one_slot();
    let mut bytes = Vec::new();
    slot.encode(&mut bytes).unwrap();
    assert_eq!(wire::decode_slot_sig(&bytes, 1).unwrap(), slot);
    assert_eq!(
        wire::decode_slot_sig(&bytes, 0).unwrap_err(),
        WireError::OutOfRange("kes slots per period")
    );
}

#[test]
fn short_vote_and_aura_seal_refuse_zero_periods() {
    let slot = one_slot();
    let vote = ShortVote {
        seat: 0,
        sig: slot.clone(),
    };
    let mut bytes = Vec::new();
    vote.encode(&mut bytes).unwrap();
    let committee = |rounds_per_period| Committee {
        keys: vec![[1; 32]],
        max_periods: 1,
        rounds_per_period,
        scheme_id: 0,
    };
    assert_eq!(
        wire::decode_short_vote(&bytes, &committee(1)).unwrap(),
        vote
    );
    assert_eq!(
        wire::decode_short_vote(&bytes, &committee(0)).unwrap_err(),
        WireError::OutOfRange("kes slots per period")
    );

    let seal = AuraSeal::Short(slot);
    let bytes = seal.encode().unwrap();
    assert_eq!(wire::decode_aura_seal(&bytes, 1, 1).unwrap(), seal);
    assert_eq!(
        wire::decode_aura_seal(&bytes, 1, 0).unwrap_err(),
        WireError::OutOfRange("kes slots per period")
    );
}
