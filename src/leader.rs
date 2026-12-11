//! Deterministic fixed-point leader check.
//!
//! A pool with relative stake `σ` leads a slot iff its leader output `y`
//! (read as `p = y / 2^256`) satisfies `p < 1 - (1 - f)^σ`. Every node must
//! reach the same answer for every block, so this cannot use floating point:
//! two platforms rounding differently near the boundary would fork the chain.
//!
//! Following Cardano's `checkLeaderValue`, we rewrite the condition as
//!
//! ```text
//!     q = 1 / (1 - p)  <  exp(σ · c),   where c = -ln(1 - f)
//! ```
//!
//! and evaluate it in fixed point with 10^34 scale using big integers. The
//! Taylor series for `exp` is summed term by term with an error allowance, and
//! we stop as soon as the allowance decides the comparison. The result depends
//! only on integer arithmetic, so it is identical on every machine.
//!
//! This is not the real-number predicate to the last digit: `c` and `σ·c` are
//! truncated to 34 digits first, and each term is truncated twice. The
//! deviation is around 10^-32 relative. What matters for consensus is that the
//! procedure is fully specified and deterministic, so it *is* the rule.

use num_bigint::BigInt;
use num_traits::{One, Signed, Zero};

/// Fixed-point scale: 34 decimal digits, as in Cardano's ledger.
fn scale() -> BigInt {
    BigInt::from(10u8).pow(34)
}

fn mul(a: &BigInt, b: &BigInt, s: &BigInt) -> BigInt {
    a * b / s
}

/// Is `f = num / den` in `(0, 1/2]`? The one coefficient predicate
/// (issue #298): `neg_ln_one_minus`, decoded-genesis sanity, and the
/// FFI leader check all call it. Checked doubling — the old unchecked
/// `2 * num` in `neg_ln_one_minus` overflowed in debug and, in
/// release, wrapped `2^63` to 0 (admitting `f` past 1/2) and
/// `u64::MAX` to `MAX - 1` (admitting `f = 1`, whose series never
/// decays, so the call never returned).
pub fn valid_active_slot_coeff(num: u64, den: u64) -> bool {
    num > 0 && num.checked_mul(2).is_some_and(|d| d <= den)
}

/// `-ln(1 - f)` in fixed point, for `f = num / den` with `0 < f ≤ 1/2`.
///
/// Uses `-ln(1 - f) = Σ_{k≥1} f^k / k`. Each term is truncated toward zero,
/// and for `f ≤ 1/2` the tail after term `k` is below `2 f^k`, so summing
/// until the term is zero leaves an error of a few units in the last place.
/// That error is part of the protocol definition, like Cardano's own rounding,
/// so all nodes agree on it.
pub fn neg_ln_one_minus(num: u64, den: u64) -> BigInt {
    assert!(
        valid_active_slot_coeff(num, den),
        "active slot coefficient must be in (0, 1/2]"
    );
    let s = scale();
    let f = BigInt::from(num) * &s / BigInt::from(den);
    let mut pow = f.clone();
    let mut sum = BigInt::zero();
    let mut k = 1u32;
    while !pow.is_zero() {
        sum += &pow / BigInt::from(k);
        pow = mul(&pow, &f, &s);
        k += 1;
    }
    sum
}

/// Compare `q` with `exp(x)` (both in fixed point, `0 ≤ x < 1`).
/// Returns `Some(true)` if `q < exp(x)`, `Some(false)` if `q > exp(x)`, and
/// `None` if 1,000 terms could not separate them (treated as "not leader").
fn lt_exp(q: &BigInt, x: &BigInt, s: &BigInt) -> Option<bool> {
    debug_assert!(!x.is_negative() && x < s);
    let mut sum = s.clone(); // term 0 = 1
    let mut term = s.clone();
    for n in 1..1000u32 {
        term = mul(&term, x, s) / BigInt::from(n);
        sum += &term;
        // For 0 ≤ x < 1 the remaining tail is at most term·x/(n+1)·1/(1-x/(n+2))
        // ≤ 2·term·x/(n+1). Each term so far was truncated twice (in `mul`
        // and in the division by n), so allow 2(n + 1) ulps for that.
        let err =
            BigInt::from(2u8) * mul(&term, x, s) / BigInt::from(n + 1) + BigInt::from(2 * (n + 1));
        if q < &(&sum - &err) {
            return Some(true);
        }
        if q > &(&sum + &err) {
            return Some(false);
        }
        if term.is_zero() {
            break;
        }
    }
    None
}

/// Deterministic fixed-point leader check.
///
/// * `output`: the 32-byte iVRF leader output, read as a big-endian integer.
/// * `c`: `neg_ln_one_minus(f)`, computed once per epoch.
/// * `stake / total`: the pool's relative stake.
pub fn is_leader_exact(output: &[u8; 32], c: &BigInt, stake: u64, total: u64) -> bool {
    let s = scale();
    // `c` is `neg_ln_one_minus(f)`, so `0 < c < 10^34`; past that
    // `lt_exp`'s `x < 1` precondition is a debug_assert only, and a
    // huge `c` made outputs leaders in release (issue #298). Fail
    // closed, like `stake > total` (#292).
    if stake == 0 || total == 0 || stake > total || c.is_zero() || c.is_negative() || *c >= s {
        return false;
    }
    let two256 = BigInt::one() << 256;
    let y = BigInt::from_bytes_be(num_bigint::Sign::Plus, output);
    // q = 1 / (1 - y/2^256) = 2^256 / (2^256 - y), in fixed point.
    let q = &two256 * &s / (&two256 - &y);
    // x = σ · c
    let x = c * BigInt::from(stake) / BigInt::from(total);
    lt_exp(&q, &x, &s).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn float_threshold(f: f64, sigma: f64) -> f64 {
        1.0 - (1.0 - f).powf(sigma)
    }

    /// Output whose value is `p · 2^256`, for p in [0, 1).
    fn output_at(p: f64) -> [u8; 32] {
        let hi = (p * 2f64.powi(64)) as u64;
        let mut o = [0u8; 32];
        o[..8].copy_from_slice(&hi.to_be_bytes());
        o
    }

    #[test]
    fn ln_matches_float() {
        let c = neg_ln_one_minus(1, 20);
        let approx = c.to_string().parse::<f64>().unwrap() / 1e34;
        assert!((approx - -(0.95f64).ln()).abs() < 1e-15);
    }

    #[test]
    fn agrees_with_float_away_from_boundary() {
        let c = neg_ln_one_minus(1, 20);
        for &(stake, total) in &[(1u64, 1000u64), (1, 10), (1, 2), (1, 1), (37, 1234)] {
            let t = float_threshold(0.05, stake as f64 / total as f64);
            for k in [0.0, 0.5, 0.9, 0.99, 1.01, 1.1, 2.0, 10.0] {
                let p = t * k;
                if p >= 1.0 {
                    continue;
                }
                let expected = k < 1.0;
                assert_eq!(
                    is_leader_exact(&output_at(p), &c, stake, total),
                    expected,
                    "stake {stake}/{total}, p = {k} x threshold"
                );
            }
        }
    }

    #[test]
    fn decides_a_hair_from_the_boundary() {
        // Threshold for σ = 1, f = 1/20 is exactly 1/20. Outputs 1e45 (about
        // 1e-32 relative) either side of 2^256/20 must split cleanly. f64,
        // with 53 bits of precision, can't tell them apart.
        let c = neg_ln_one_minus(1, 20);
        let boundary = (BigInt::one() << 256) / BigInt::from(20u8);
        let to_bytes = |v: &BigInt| -> [u8; 32] {
            let (_, b) = v.to_bytes_be();
            let mut o = [0u8; 32];
            o[32 - b.len()..].copy_from_slice(&b);
            o
        };
        let below = &boundary - BigInt::from(10u8).pow(45);
        let above = &boundary + BigInt::from(10u8).pow(45);
        assert!(is_leader_exact(&to_bytes(&below), &c, 7, 7));
        assert!(!is_leader_exact(&to_bytes(&above), &c, 7, 7));
    }

    #[test]
    fn zero_stake_never_leads() {
        let c = neg_ln_one_minus(1, 20);
        assert!(!is_leader_exact(&[0; 32], &c, 0, 100));
    }
}
