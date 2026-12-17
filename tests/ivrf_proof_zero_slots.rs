//! A zero-slot epoch has no slot a leader proof can be for
//! (`genesis::params_sane` requires `slots_per_epoch > 0`), but a proof
//! carries no index and `depth_for(0) == depth_for(1) == 0`, so the
//! genuine bytes of a one-slot epoch used to decode under zero slots
//! too — standalone and inside a header. Decoder canonicality only:
//! `ivrf::verify` already refuses every index at zero slots, so
//! nothing here was forgeable.

use tesseract::block::{Header, HeaderBody};
use tesseract::ivrf::{IvrfKey, IvrfProof};
use tesseract::params::Params;
use tesseract::wire::{self, WireError};

fn one_slot_proof() -> IvrfProof {
    let k = IvrfKey::generate(&[5; 32], 1, 1);
    k.eval(0, &[6; 32]).1
}

#[test]
fn standalone_ivrf_proof_refuses_zero_slots() {
    let proof = one_slot_proof();
    let bytes = wire::encode_ivrf_proof(&proof).unwrap();
    assert_eq!(wire::decode_ivrf_proof(&bytes, 1).unwrap(), proof);
    assert_eq!(
        wire::decode_ivrf_proof(&bytes, 0).unwrap_err(),
        WireError::OutOfRange("ivrf slots per epoch")
    );
}

#[test]
fn header_refuses_zero_slot_epoch() {
    let header = Header {
        body: HeaderBody {
            scheme_id: 0,
            block_no: 1,
            slot: 0,
            prev: [1; 32],
            body_hash: [2; 32],
            pool_id: [3; 32],
            leader_proof: one_slot_proof(),
            opcert_counter: 0,
        },
        kes_sig: None,
        classical_sig: None,
    };
    let bytes = header.encode();
    let params = |slots_per_epoch| Params {
        slots_per_epoch,
        ..Params::small()
    };
    assert_eq!(wire::decode_header(&bytes, &params(1)).unwrap(), header);
    assert_eq!(
        wire::decode_header(&bytes, &params(0)).unwrap_err(),
        WireError::OutOfRange("ivrf slots per epoch")
    );
}
