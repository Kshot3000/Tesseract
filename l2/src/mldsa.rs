//! Account keys: ML-DSA-44 (FIPS 204), and what the Cardano contract is shown
//! to check a signature. `cardano/lib/tesseract_l2/mldsa.ak` is that check.
//!
//! A key can sign as often as its owner likes, so a wallet needs its seed and
//! nothing else, and an old backup of it is as good as a new one.
//!
//! Cardano has no built-in check, and a contract can follow all of FIPS 204
//! except the matrix `A`: deriving it from the public key would take 80 runs
//! of Keccak and 16 number-theoretic transforms. So an account commits to `A`
//! itself, beside the rest of its public key, and whoever checks a signature
//! off the chain derives `A` and compares ([`signer`]). Someone who commits to
//! another `A` weakens their own account and no other.
//!
//! The check needs two transactions, since `A` takes 12 KB. Each one does two
//! of the four rows of `A z - c t1 2^13`, and the second all the hashing. They
//! leave a token, and its name ([`fact`]) says that a key signed a digest.

use fips204::ml_dsa_44::{self, PrivateKey, PublicKey, KG};
use fips204::traits::{KeyGen, SerDes, Signer, Verifier};
use sha3::digest::{ExtendableOutput, Update, XofReader};
use sha3::{Shake128, Shake256};

use crate::hash::{h, Hash};
use crate::plutus::Data;

pub const PK_LEN: usize = ml_dsa_44::PK_LEN;
/// What a user hands the sequencer: `public key || ML-DSA-44 signature`.
pub const SIG_LEN: usize = PK_LEN + ml_dsa_44::SIG_LEN;
/// Separates these signatures from any others the same key makes.
const CTX: &[u8] = b"tesseract/l2";

const Q: i64 = 8_380_417;
const GAMMA1: i64 = 1 << 17;
const GAMMA2: i64 = (Q - 1) / 88;
/// Half the rows of `A`, at 3 bytes a coefficient, then half of `t1`.
const SIDE_LEN: usize = 8 * 768 + 640;
/// Bytes of a Keccak block of SHAKE256.
const RATE: usize = 136;

type Poly = [i64; 256];

/// The digest signed for `record` as the `nonce`-th transaction of its sender
/// on the rollup `rollup`. The record names the account.
pub fn digest(rollup: &[u8], nonce: u64, record: &[u8]) -> Hash {
    let data = [rollup, &nonce.to_le_bytes(), record].concat();
    h("tesseract/l2/tx", &[&data])
}

/// The name of the token that shows that `key` signed `digest`.
pub fn fact(key: &Hash, digest: &Hash) -> Hash {
    h("tesseract/l2/signed", &[&[*key, *digest].concat()])
}

/// A user's key.
pub struct AccountKey {
    secret: PrivateKey,
    public: [u8; PK_LEN],
    commitment: Hash,
}

impl AccountKey {
    pub fn from_seed(seed: &Hash) -> Self {
        let (public, secret) = KG::keygen_from_seed(&h("tesseract/l2/key-seed", &[seed]));
        let public = public.into_bytes();
        AccountKey {
            secret,
            commitment: Opening::new(&public).commitment(),
            public,
        }
    }

    /// The 32 bytes an account stores for its key.
    pub fn commitment(&self) -> Hash {
        self.commitment
    }

    /// FIPS 204's deterministic variant, so signing the same thing again gives
    /// the same bytes.
    pub fn sign(&self, digest: &Hash) -> Vec<u8> {
        let sig = self
            .secret
            .try_sign_with_seed(&[0; 32], digest, CTX)
            .expect("the context is short");
        [&self.public[..], &sig].concat()
    }
}

/// The commitment of the key that signed `digest` with `sig`, if one did.
pub fn signer(digest: &Hash, sig: &[u8]) -> Option<Hash> {
    let (public, sig) = split(sig)?;
    let ok = PublicKey::try_from_bytes(public)
        .ok()?
        .verify(digest, &sig, CTX);
    ok.then(|| Opening::new(&public).commitment())
}

fn split(sig: &[u8]) -> Option<([u8; PK_LEN], [u8; ml_dsa_44::SIG_LEN])> {
    let (public, sig) = sig.split_at_checked(PK_LEN)?;
    Some((public.try_into().ok()?, sig.try_into().ok()?))
}

/// What a commitment opens to. Everything the contract hashes with Keccak is
/// kept in reverse, since Plutus counts a byte string's bits from its end.
struct Opening {
    /// SHAKE256 of the public key, in reverse.
    tr: Vec<u8>,
    a: [[Poly; 4]; 4],
    sides: [Vec<u8>; 2],
}

impl Opening {
    fn new(public: &[u8; PK_LEN]) -> Self {
        let (rho, t1) = public.split_at(32);
        let a: [[Poly; 4]; 4] = std::array::from_fn(|r| {
            std::array::from_fn(|s| inverse_ntt(sample(rho, s as u8, r as u8)))
        });
        let side = |i: usize| {
            let mut b = Vec::with_capacity(SIDE_LEN);
            for p in a[2 * i..2 * i + 2].iter().flatten() {
                for c in p.iter().rev() {
                    b.extend_from_slice(&(*c as u32).to_be_bytes()[1..]);
                }
            }
            b.extend_from_slice(&t1[640 * i..640 * (i + 1)]);
            b
        };
        Opening {
            tr: reversed(&shake(&[public], 64)),
            sides: [side(0), side(1)],
            a,
        }
    }

    fn side_hash(&self, i: usize) -> Hash {
        h("tesseract/l2/pk-side", &[&self.sides[i]])
    }

    fn commitment(&self) -> Hash {
        let data = [&self.tr[..], &self.side_hash(0), &self.side_hash(1)].concat();
        h("tesseract/l2/account-key", &[&data])
    }
}

/// The two redeemers that make the signature policy mint [`fact`], and the
/// name of the token that the first leaves for the second.
#[derive(Clone, Debug)]
pub struct Proof {
    pub first: Data,
    pub half: Hash,
    pub second: Data,
    pub fact: Hash,
}

impl Proof {
    /// `None` if `sig` does not sign `digest`.
    pub fn new(digest: &Hash, sig: &[u8]) -> Option<Proof> {
        signer(digest, sig)?;
        let (public, sig) = split(sig)?;
        let o = Opening::new(&public);
        let (challenge, tail) = sig.split_at(32);
        let (z, hints) = tail.split_at(2304);
        let c = in_ball(challenge);
        let z: [Poly; 4] = std::array::from_fn(|j| {
            let u = unpack(&z[576 * j..576 * (j + 1)], 18);
            u.map(|x| GAMMA1 - x)
        });
        // One row of w1, packed as FIPS 204 does and then reversed.
        let row = |r: usize| -> Vec<u8> {
            let mut w = [0; 256];
            for (a, z) in o.a[r].iter().zip(&z) {
                add_product(&mut w, a, z);
            }
            let t = unpack(&public[32 + 320 * r..352 + 320 * r], 10);
            add_product(&mut w, &c, &t.map(|x| -x * (1 << 13)));
            let first = if r == 0 { 0 } else { hints[79 + r] };
            let hinted = &hints[first as usize..hints[80 + r] as usize];
            let high: Vec<u8> = (0..256)
                .map(|i| use_hint(w[i], hinted.contains(&(i as u8))))
                .collect();
            high.chunks(4)
                .flat_map(|x| {
                    let n = (0..4).map(|i| u32::from(x[i]) << (6 * i)).sum::<u32>();
                    n.to_le_bytes()[..3].to_vec()
                })
                .rev()
                .collect()
        };
        let w: Vec<Vec<u8>> = (0..4).map(row).collect();
        let (low, high) = ([&w[1][..], &w[0]].concat(), [&w[3][..], &w[2]].concat());

        let head = [0, CTX.len() as u8];
        let tr = reversed(&o.tr);
        let mu = shake(&[&tr, &head, CTX, digest], 64);
        let w1 = reversed(&[&high[..], &low].concat());
        let runs = [
            keccak_runs(&[&tr, &head, CTX, digest]),
            keccak_runs(&[&mu, &w1]),
            keccak_runs(&[challenge]),
        ]
        .concat();
        assert_eq!(runs.len(), 9 * 200);
        assert_eq!(reversed(&runs[7 * 200 + 168..8 * 200]), challenge);

        let digits: Vec<u8> = c.iter().rev().map(|x| (x + 1) as u8).collect();
        let half = [
            &o.side_hash(0)[..],
            &h("tesseract/l2/sig-tail", &[tail]),
            &low,
            &digits,
        ]
        .concat();
        let b = |x: &[u8]| Data::Bytes(x.to_vec());
        Some(Proof {
            half: h("tesseract/l2/half-signed", &[&half]),
            first: Data::Constr(0, vec![b(&o.sides[0]), b(tail), b(&digits)]),
            second: Data::Constr(
                1,
                vec![
                    b(&o.sides[1]),
                    b(tail),
                    b(&o.tr),
                    b(&o.side_hash(0)),
                    b(&low),
                    b(digest),
                    b(&runs),
                ],
            ),
            fact: fact(&o.commitment(), digest),
        })
    }
}

fn reversed(b: &[u8]) -> Vec<u8> {
    b.iter().rev().copied().collect()
}

fn shake(parts: &[&[u8]], len: usize) -> Vec<u8> {
    let mut x = Shake256::default();
    for p in parts {
        x.update(p);
    }
    x.finalize_boxed(len).to_vec()
}

/// The state after each block of `SHAKE256(parts)`, each in reverse.
fn keccak_runs(parts: &[&[u8]]) -> Vec<u8> {
    let mut msg = parts.concat();
    msg.push(0x1f);
    msg.resize(msg.len().next_multiple_of(RATE), 0);
    *msg.last_mut().unwrap() |= 0x80;
    let mut s = [0u64; 25];
    let mut out = vec![];
    for block in msg.chunks(RATE) {
        for (lane, b) in s.iter_mut().zip(block.chunks(8)) {
            *lane ^= u64::from_le_bytes(b.try_into().unwrap());
        }
        keccak::f1600(&mut s);
        out.extend(s.iter().rev().flat_map(|lane| lane.to_be_bytes()));
    }
    out
}

/// FIPS 204's RejNTTPoly.
fn sample(rho: &[u8], s: u8, r: u8) -> Poly {
    let mut x = Shake128::default();
    x.update(rho);
    x.update(&[s, r]);
    let mut x = x.finalize_xof();
    std::array::from_fn(|_| loop {
        let mut b = [0; 4];
        x.read(&mut b[..3]);
        b[2] &= 0x7f;
        let c = i64::from(u32::from_le_bytes(b));
        if c < Q {
            break c;
        }
    })
}

/// FIPS 204's SampleInBall, from the first block alone: 128 draws for 39
/// places, each good more than five times in six.
fn in_ball(challenge: &[u8]) -> Poly {
    let block = shake(&[challenge], RATE);
    let mut signs = u64::from_le_bytes(block[..8].try_into().unwrap());
    let mut draws = block[8..].iter().map(|b| *b as usize);
    let mut c = [0; 256];
    for i in 217..256 {
        let j = draws.find(|j| *j <= i).expect("enough draws");
        c[i] = c[j];
        c[j] = 1 - 2 * (signs & 1) as i64;
        signs >>= 1;
    }
    c
}

fn power(mut b: i64, mut e: u32) -> i64 {
    let mut out = 1;
    while e > 0 {
        if e & 1 == 1 {
            out = out * b % Q;
        }
        b = b * b % Q;
        e >>= 1;
    }
    out
}

/// FIPS 204's inverse NTT.
fn inverse_ntt(mut w: Poly) -> Poly {
    let (mut m, mut len) = (256, 1);
    while len < 256 {
        for start in (0..256).step_by(2 * len) {
            m -= 1;
            let zeta = Q - power(1753, u32::from((m as u8).reverse_bits()));
            for j in start..start + len {
                let (x, y) = (w[j], w[j + len]);
                w[j] = (x + y) % Q;
                w[j + len] = zeta * (x - y + Q) % Q;
            }
        }
        len *= 2;
    }
    let n = power(256, Q as u32 - 2);
    w.map(|x| x * n % Q)
}

/// `w + a b` modulo `X^256 + 1` and `Q`.
fn add_product(w: &mut Poly, a: &Poly, b: &Poly) {
    let mut sum = [0i64; 512];
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            sum[i + j] += x * y;
        }
    }
    for i in 0..256 {
        w[i] = (w[i] + sum[i] - sum[i + 256]).rem_euclid(Q);
    }
}

/// 256 numbers of `width` bits, the first in the lowest bits.
fn unpack(b: &[u8], width: usize) -> Poly {
    let bit = |at: usize| i64::from(b[at / 8] >> (at % 8) & 1);
    std::array::from_fn(|i| (0..width).map(|k| bit(i * width + k) << k).sum())
}

/// FIPS 204's UseHint.
fn use_hint(r: i64, hint: bool) -> u8 {
    let mut high = (r + GAMMA2 - 1) / (2 * GAMMA2);
    let mut low = r - high * 2 * GAMMA2;
    if high == 44 {
        high = 0;
        low -= 1;
    }
    let step = match (hint, low > 0) {
        (false, _) => 0,
        (true, true) => 1,
        (true, false) => 43,
    };
    ((high + step) % 44) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_and_proves() {
        for i in 0..40u8 {
            let k = AccountKey::from_seed(&[i; 32]);
            let d = digest(b"roll", 7, &[i]);
            let sig = k.sign(&d);
            assert_eq!(sig.len(), SIG_LEN);
            assert_eq!(k.sign(&d), sig);
            assert_eq!(signer(&d, &sig), Some(k.commitment()));
            // `Proof::new` finds the challenge again from its own arithmetic.
            let p = Proof::new(&d, &sig).unwrap();
            assert_eq!(p.fact, fact(&k.commitment(), &d));
        }
    }

    #[test]
    fn a_signature_is_for_one_digest_and_one_key() {
        let (a, b) = (
            AccountKey::from_seed(&[1; 32]),
            AccountKey::from_seed(&[2; 32]),
        );
        assert_ne!(a.commitment(), b.commitment());
        let d = digest(b"roll", 7, b"record");
        for other in [
            digest(b"rolm", 7, b"record"),
            digest(b"roll", 8, b"record"),
            digest(b"roll", 7, b"recore"),
        ] {
            assert_eq!(signer(&other, &a.sign(&d)), None);
        }
        let swapped = [&b.public[..], &a.sign(&d)[PK_LEN..]].concat();
        assert_eq!(signer(&d, &swapped), None);
        assert_eq!(signer(&d, &[]), None);
        assert_eq!(signer(&d, &[&a.sign(&d)[..], &[0]].concat()), None);
    }

    #[test]
    fn no_flipped_byte_is_the_same_key() {
        let k = AccountKey::from_seed(&[3; 32]);
        let d = digest(b"roll", 0, b"record");
        let sig = k.sign(&d);
        for i in 0..sig.len() {
            let mut t = sig.clone();
            t[i] ^= 0x40;
            assert_ne!(signer(&d, &t), Some(k.commitment()), "byte {i}");
        }
    }
}
