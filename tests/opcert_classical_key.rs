//! A classical operational certificate must meet the strict header
//! verifier's necessary Ed25519 key conditions. An undecodable point or a weak
//! (small-order) key is refused at registration, before its counter or an
//! activation slot is consumed.

use ed25519_dalek::SigningKey;
use tesseract::block::ColdKey;
use tesseract::ledger::{Error, Ledger};
use tesseract::params::Params;

#[test]
fn registration_refuses_undecodable_and_weak_classical_keys() {
    let cold = ColdKey::from_seed(&[0xa6; 32]);
    let mut ledger = Ledger::new(Params::small(), [3; 32]);
    let pool = ledger.register_pool(cold.vk.clone(), 100, None).unwrap();

    // [2; 32] does not decompress as an Edwards point. [0; 32] and the
    // identity encoding do, but both are small-order keys, which
    // `verify_strict` rejects for every signature.
    let mut identity = [0u8; 32];
    identity[0] = 1;
    for scheme_id in [0x01, 0x02, 0x04, 0x06] {
        for (name, key) in [
            ("undecodable", [2u8; 32]),
            ("weak", [0u8; 32]),
            ("identity", identity),
        ] {
            let oc = cold.issue_opcert(scheme_id, Some(key), [6; 32], 7, 0);
            assert_eq!(
                ledger.register_opcert(&pool, oc, None),
                Err(Error::BadOpCert),
                "scheme {scheme_id:#04x}, {name}"
            );
        }
    }

    // None of those refusals consumed counter 7: a real Ed25519 verifying
    // key still registers under every scheme that requires one.
    let hot = SigningKey::from_bytes(&[42; 32]).verifying_key().to_bytes();
    for scheme_id in [0x01, 0x02, 0x04, 0x06] {
        let oc = cold.issue_opcert(scheme_id, Some(hot), [6; 32], 7, 0);
        assert_eq!(
            ledger.register_opcert(&pool, oc, None),
            Ok(()),
            "scheme {scheme_id:#04x}"
        );
    }

    // The post-quantum-only form has no classical key to validate.
    let oc = cold.issue_opcert(0x03, None, [6; 32], 7, 0);
    assert_eq!(ledger.register_opcert(&pool, oc, None), Ok(()));
}
