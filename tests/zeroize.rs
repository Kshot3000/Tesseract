//! Every type that holds secret key material erases it on drop
//! (`docs/side-channel-review.md` F3, SPEC §12). Compile-time check: a type
//! missing from the list below, or a dependency upgrade that drops
//! zeroize-on-drop, fails to build.
use zeroize::ZeroizeOnDrop;

fn zeroizes_on_drop<T: ZeroizeOnDrop>() {}

#[test]
fn secret_holders_zeroize_on_drop() {
    // This repository's own secrets.
    zeroizes_on_drop::<tesseract::hashkes::HashKesSecret>();
    zeroizes_on_drop::<tesseract::kes::KesSecret>();
    zeroizes_on_drop::<tesseract::ivrf::IvrfKey>();
    zeroizes_on_drop::<tesseract::block::ColdKey>();
    zeroizes_on_drop::<tesseract::forge::Forger>();
    // The dependencies' private keys, which the above rely on.
    zeroizes_on_drop::<ed25519_dalek::SigningKey>();
    zeroizes_on_drop::<fips204::ml_dsa_44::PrivateKey>();
    zeroizes_on_drop::<fips205::slh_dsa_sha2_128s::PrivateKey>();
}

#[test]
fn evolved_keys_still_sign() {
    // Zeroing on evolve must not disturb signing in the new period.
    use tesseract::hashkes::{self, HashKesSecret};
    let mut k = HashKesSecret::generate(&[3; 32], 4, 8);
    let pk = k.public_key();
    assert!(k.evolve_to(2));
    let s = k.sign(1, b"m").unwrap();
    assert!(hashkes::verify(&pk, 4, 8, 2, 1, b"m", &s));
    let mut m = tesseract::kes::KesSecret::generate(&[4; 32], 4);
    let mpk = m.public_key();
    assert!(m.evolve_to(3));
    let sig = m.sign(b"m");
    assert!(tesseract::kes::verify(&mpk, m.depth(), 3, b"m", &sig));
}
