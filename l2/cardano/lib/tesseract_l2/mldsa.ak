//// An ML-DSA-44 (FIPS 204) signature check, as `l2/src/mldsa.rs`, for the
//// policy whose tokens say that a key signed a digest.
////
//// Two things make it fit. All nine runs of Keccak happen at once, on byte
//// strings that hold one bit of sixteen states in each two bytes, so turning a
//// lane is cutting a string. And a polynomial is one large integer with 7
//// bytes for each coefficient, so a product is one multiplication.
////
//// The matrix `A` is taken from the key's commitment and not derived from the
//// public key. Only the key's owner could have put another one there.

use aiken/builtin.{
  and_bytearray, append_bytearray, bytearray_to_integer, complement_bytearray,
  cons_bytearray, index_bytearray, integer_to_bytearray, length_of_bytearray,
  or_bytearray, replicate_byte, shift_bytearray, slice_bytearray, xor_bytearray,
}
use tesseract_l2/hash.{h1, prefix, u64}

const q: Int = 8380417

/// 2 * gamma2, the width of what one value of `w1` stands for.
const width: Int = 190464

const msg_prefix: ByteArray = prefix("tesseract/l2/tx")

const fact_prefix: ByteArray = prefix("tesseract/l2/signed")

const half_prefix: ByteArray = prefix("tesseract/l2/half-signed")

const side_prefix: ByteArray = prefix("tesseract/l2/pk-side")

const tail_prefix: ByteArray = prefix("tesseract/l2/sig-tail")

const key_prefix: ByteArray = prefix("tesseract/l2/account-key")

/// What stands between the digest and `tr`: 0, the length of the context and
/// the context "tesseract/l2", in reverse.
const context: ByteArray = #"326c2f7463617265737365740c00"

/// The digest an account signs for its transaction number `nonce`. `rollup` is
/// a policy, so the parts have fixed places.
pub fn digest(rollup: ByteArray, nonce: Int, record: ByteArray) -> ByteArray {
  signed_digest(append_bytearray(rollup, append_bytearray(u64(nonce), record)))
}

/// The same, of these parts together.
pub fn signed_digest(parts: ByteArray) -> ByteArray {
  h1(msg_prefix, parts)
}

/// The name of the token that shows that `key` signed `digest`.
pub fn fact(key: ByteArray, digest: ByteArray) -> ByteArray {
  h1(fact_prefix, append_bytearray(key, digest))
}

/// What the signature policy is given: half of a check each. A `side` is two
/// rows of `A`, 3 bytes a coefficient, and those of `t1`. `tail` is the
/// signature after its challenge, `z` and the hints.
pub type Half {
  /// `c` has a byte for each coefficient, plus 1, the last one first.
  First { side: ByteArray, tail: ByteArray, c: ByteArray }
  /// `tr` and `runs`, the Keccak state after each run, are in reverse. `other`
  /// is the hash of the side that the first half used, and `low` what it found.
  Second {
    side: ByteArray,
    tail: ByteArray,
    tr: ByteArray,
    other: ByteArray,
    low: ByteArray,
    digest: ByteArray,
    runs: ByteArray,
  }
}

/// The name of the token this half earns, and the one it needs to be shown.
pub fn check(half: Half) -> (ByteArray, Option<ByteArray>) {
  when half is {
    First { side, tail, c } -> {
      let low = rows(side, tail, c, 80)
      (first_name(h1(side_prefix, side), tail, low, c), None)
    }
    Second { side, tail, tr, other, low, digest, runs } -> {
      // Everything of unknown width that is hashed next to something else.
      expect length_of_bytearray(tr) == 64
      expect length_of_bytearray(low) == 384
      expect length_of_bytearray(digest) == 32
      expect length_of_bytearray(runs) == 1800
      let c = challenge(slice_bytearray(1600, 200, runs))
      expect
        hashed(tr, digest, append_bytearray(rows(side, tail, c, 82), low), runs)
      let key = h1(
        key_prefix,
        append_bytearray(tr, append_bytearray(other, h1(side_prefix, side))),
      )
      (fact(key, digest), Some(first_name(other, tail, low, c)))
    }
  }
}

fn first_name(
  side_hash: ByteArray,
  tail: ByteArray,
  low: ByteArray,
  c: ByteArray,
) -> ByteArray {
  h1(
    half_prefix,
    side_hash
      |> append_bytearray(h1(tail_prefix, tail))
      |> append_bytearray(low)
      |> append_bytearray(c),
  )
}

// ---- Polynomials ----

fn int(b: ByteArray) -> Int {
  bytearray_to_integer(True, b)
}

/// `n` numbered bytes of `b`, whose first is the lowest, as an integer.
fn low_first(b: ByteArray, at: Int, n: Int) -> Int {
  bytearray_to_integer(False, slice_bytearray(at, n, b))
}

fn repeat(s: ByteArray, doublings: Int) -> ByteArray {
  if doublings == 0 {
    s
  } else {
    repeat(append_bytearray(s, s), doublings - 1)
  }
}

/// Each polynomial in `x` is 256 fields of `w` bits at the end of its 1,792
/// bytes. Move them 56 bits apart. `n` is how often 1 doubles to give the
/// number of polynomials.
fn spread(x: ByteArray, w: Int, n: Int) -> ByteArray {
  // Move the upper half of each run of 2 * s fields into place.
  let widen = fn(x, s, k) {
    let bits = s * w
    let ones = bits / 8
    let rest = bits % 8
    let field = if rest == 0 {
      append_bytearray(
        replicate_byte(s * 7 - ones, 0),
        replicate_byte(ones, 255),
      )
    } else {
      let edge = if rest == 2 {
        3
      } else {
        15
      }
      append_bytearray(
        replicate_byte(s * 7 - ones - 1, 0),
        cons_bytearray(edge, replicate_byte(ones, 255)),
      )
    }
    and_bytearray(
      False,
      or_bytearray(False, x, shift_bytearray(x, s * ( 56 - w ))),
      repeat(field, k + n),
    )
  }
  x
    |> widen(128, 1)
    |> widen(64, 2)
    |> widen(32, 3)
    |> widen(16, 4)
    |> widen(8, 5)
    |> widen(4, 6)
    |> widen(2, 7)
    |> widen(1, 8)
}

fn poly(s: ByteArray, i: Int) -> Int {
  int(slice_bytearray(i * 1792, 1792, s))
}

/// Two rows of `w1`, the second first, each packed as FIPS 204 does and then
/// reversed. `ends` is where `tail` counts the hints of the first of them.
fn rows(side: ByteArray, tail: ByteArray, c: ByteArray, ends: Int) -> ByteArray {
  let hints = slice_bytearray(2304, 84, tail)
  let ones = int(repeat(#"00000000000001", 8))
  // The signature holds gamma1 - z. Every |z| is below gamma1 - beta when both
  // sums have bit 20 set in every place.
  let flag = integer_to_bytearray(True, 1792, ones * 1048576)
  let least = ones * ( 1048576 - 79 )
  let most = ones * ( 1048576 + 262144 - 79 )
  let gamma1 = ones * 131072
  let packed = fn(j) {
    integer_to_bytearray(True, 1792, low_first(tail, j * 576, 576))
  }
  let us = spread(
    packed(0)
      |> append_bytearray(packed(1))
      |> append_bytearray(packed(2))
      |> append_bytearray(packed(3)),
    18,
    2,
  )
  let z = fn(j) {
    let u = poly(us, j)
    expect
      and_bytearray(
        False,
        and_bytearray(
          False,
          integer_to_bytearray(True, 1792, u + least),
          integer_to_bytearray(True, 1792, most - u),
        ),
        flag,
      ) == flag
    gamma1 - u
  }
  let z0 = z(0)
  let z1 = z(1)
  let z2 = z(2)
  let z3 = z(3)
  let gap = replicate_byte(1024, 0)
  let entry = fn(k) {
    append_bytearray(gap, slice_bytearray(k * 768, 768, side))
  }
  let pair = fn(k) { append_bytearray(entry(k), entry(k + 1)) }
  let a = spread(
    append_bytearray(
      append_bytearray(pair(0), pair(2)),
      append_bytearray(pair(4), pair(6)),
    ),
    24,
    3,
  )
  let t = fn(r) {
    integer_to_bytearray(True, 1792, low_first(side, 6144 + r * 320, 320))
  }
  let t = spread(append_bytearray(t(0), t(1)), 10, 1)
  let c = (
    int(spread(append_bytearray(replicate_byte(1536, 0), c), 8, 0)) - ones
  ) * 8192
  // Large enough to keep every place positive, and the second a multiple of q.
  let lift = int(repeat(#"10000000000000", 9))
  let lift_q = ones * q * 536870912
  let row = fn(r) {
    let k = 4 * r
    let w = integer_to_bytearray(
      True,
      3584,
      poly(a, k) * z0 + poly(a, k + 1) * z1 + poly(a, k + 2) * z2 + poly(
        a,
        k + 3,
      ) * z3 - c * poly(t, r) + lift,
    )
    // X^256 is -1.
    let w = integer_to_bytearray(True, 1792, poly(w, 1) - poly(w, 0) + lift_q)
    let end = index_bytearray(hints, ends + r)
    let start = if ends + r == 80 {
      0
    } else {
      index_bytearray(hints, ends + r - 1)
    }
    expect start <= end && end <= 80
    integer_to_bytearray(True, 192, high(w, hints, start, end, 256, 255, 0))
  }
  append_bytearray(row(1), row(0))
}

/// The hinted high part of each coefficient of `w` from `i` down, 6 bits each
/// after `acc`. The hints between `start` and `end` are places, and go up.
/// `last` is the place of the hint after `end`.
fn high(
  w: ByteArray,
  hints: ByteArray,
  start: Int,
  end: Int,
  last: Int,
  i: Int,
  acc: Int,
) -> Int {
  let next = if start == end {
    -1
  } else {
    index_bytearray(hints, end - 1)
  }
  expect next < last
  plain(w, hints, start, end, next, i, acc)
}

/// The same when `next` is the place of the highest hint left.
fn plain(
  w: ByteArray,
  hints: ByteArray,
  start: Int,
  end: Int,
  next: Int,
  i: Int,
  acc: Int,
) -> Int {
  if next + 3 < i {
    // No hint for the next four.
    let four = int(slice_bytearray(1785 - i * 7, 28, w))
    let upper = four / 0x10000000000000000000000000000
    let lower = four % 0x10000000000000000000000000000
    let acc = acc * 16777216 + near(upper / 0x100000000000000) * 262144 + near(
      upper % 0x100000000000000,
    ) * 4096 + near(lower / 0x100000000000000) * 64 + near(
      lower % 0x100000000000000,
    )
    if i == 3 {
      acc
    } else {
      plain(w, hints, start, end, next, i - 4, acc)
    }
  } else {
    let r = int(slice_bytearray(1785 - i * 7, 7, w))
    if i != next {
      let acc = acc * 64 + near(r)
      if i == 0 {
        acc
      } else {
        plain(w, hints, start, end, next, i - 1, acc)
      }
    } else {
      let r = r % q
      let v = ( r + 95231 ) / width
      // Up if the low part is positive. It never is for a `v` of 44.
      let v = if r > v * width {
        ( v + 1 ) % 44
      } else {
        ( v + 43 ) % 44
      }
      let acc = acc * 64 + v
      if i == 0 {
        expect start == end - 1
        acc
      } else {
        high(w, hints, start, end - 1, next, i - 1, acc)
      }
    }
  }
}

/// The high part of `r` modulo `q`.
fn near(r: Int) -> Int {
  let v = ( r % q + 95231 ) / width
  if v == 44 {
    0
  } else {
    v
  }
}

/// `c` as `First` has it, from the first block that follows the challenge.
fn challenge(run: ByteArray) -> ByteArray {
  draw(run, 191, int(slice_bytearray(192, 8, run)), 217, replicate_byte(217, 1))
}

/// Swap place `i` with a drawn one that is not above it, and put a sign there.
fn draw(run: ByteArray, at: Int, signs: Int, i: Int, c: ByteArray) -> ByteArray {
  if i == 256 {
    c
  } else {
    let j = index_bytearray(run, at)
    if j > i {
      draw(run, at - 1, signs, i, c)
    } else {
      let sign = 2 - signs % 2 * 2
      let c = if j == i {
        cons_bytearray(sign, c)
      } else {
        let k = i - 1 - j
        cons_bytearray(
          index_bytearray(c, k),
          append_bytearray(
            slice_bytearray(0, k, c),
            cons_bytearray(sign, slice_bytearray(k + 1, j, c)),
          ),
        )
      }
      draw(run, at - 1, signs / 2, i + 1, c)
    }
  }
}

// ---- Keccak ----

/// Is `runs` what SHAKE256 goes through here? Run 0 gives `mu` from `tr` and
/// the digest, 1 to 7 the challenge from `mu` and `w1`, and 8 what `challenge`
/// reads. Everything is in reverse.
fn hashed(
  tr: ByteArray,
  digest: ByteArray,
  w1: ByteArray,
  runs: ByteArray,
) -> Bool {
  let run = fn(k) { slice_bytearray(k * 200, 200, runs) }
  let gap = replicate_byte(56, 0)
  // Before a block: what pads a state to 256 bytes, and the part of the state
  // that takes no input.
  let head = replicate_byte(120, 0)
  let mu = slice_bytearray(136, 64, runs)
  let msg = #"80"
    |> append_bytearray(replicate_byte(118, 0))
    |> append_bytearray(#"1f")
    |> append_bytearray(w1)
    |> append_bytearray(mu)
  let block = fn(acc, k) {
    acc
      |> append_bytearray(head)
      |> append_bytearray(slice_bytearray(952 - 136 * k, 136, msg))
  }
  let blocks = head
    |> append_bytearray(#"80")
    |> append_bytearray(replicate_byte(102, 0))
    |> append_bytearray(#"1f")
    |> append_bytearray(slice_bytearray(1568, 32, runs))
    |> block(7)
    |> block(6)
    |> block(5)
    |> block(4)
    |> block(3)
    |> block(2)
    |> block(1)
    |> append_bytearray(head)
    |> append_bytearray(#"80")
    |> append_bytearray(replicate_byte(24, 0))
    |> append_bytearray(#"1f")
    |> append_bytearray(integer_to_bytearray(False, 32, int(digest)))
    |> append_bytearray(context)
    |> append_bytearray(tr)
  let next = fn(acc, k) { append_bytearray(append_bytearray(acc, gap), run(k)) }
  let chain = ""
    |> next(6)
    |> next(5)
    |> next(4)
    |> next(3)
    |> next(2)
    |> next(1)
  // Runs 2 to 7 start from the state the one before left.
  let before = replicate_byte(256, 0)
    |> append_bytearray(chain)
    |> append_bytearray(replicate_byte(512, 0))
  let input = append_bytearray(
    replicate_byte(1792, 0),
    xor_bytearray(False, blocks, before),
  )
  let output = slice_bytearray(256, 1792, repeat(idle, 3))
    |> next(8)
    |> next(7)
    |> append_bytearray(chain)
    |> next(0)
  let swaps = transposition()
  permute(rounds, transpose(output, swaps), transpose(input, swaps))
}

/// What a run makes of an empty state, which fills the seven spare places.
const idle: ByteArray =
  #"0000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000eaf1ff7b5ceca24975f644e97f30a13b16f53526e70465c21841f924a2c509e4940c7922ae3a26148c3ee88a1ccf32c8b87c5a554fd00ecb613670957bc4661164befef28cc970f205e5635a21d9ae6101f22f1a11a5569f43b831cd0347c82681a57c16dbcf555fa9a6e6260d712103eb5aa93f2317d63530935ab7d08ffc64ad30a6f71b19059c8c5bda0cd6192e7690fee5a0a44647c4ff97a42d7f8e6fd48b284e056253d057bd1547306f80494dd598261ea65aa9ee84d5ccf933c0478af1258f7940e1dde7"

/// Swaps address bit `a` with a lower one, `b`: `mask` has the bits where only
/// `b` is set, and they move by `by`.
type Swap {
  mask: ByteArray,
  by: Int,
}

fn swap(low: ByteArray, half: Int, k: Int, n: Int, by: Int) -> Swap {
  Swap {
    mask: repeat(append_bytearray(replicate_byte(half, 0), repeat(low, k)), n),
    by,
  }
}

/// Sixteen states of 256 bytes, one after the other, become 32 strings of 128
/// bytes, one for each lane, in which bit `z` of all sixteen lanes is two
/// bytes. The places of the lanes are in `permute`.
fn transposition() -> List<Swap> {
  [
    swap(#"aa", 2, 1, 10, 15),
    swap(#"aa", 32, 5, 6, 255),
    swap(#"aa", 256, 8, 3, 2047),
    swap(#"cc", 4, 2, 9, 30),
    swap(#"cc", 64, 6, 5, 510),
    swap(#"cc", 512, 9, 2, 4094),
    swap(#"f0", 8, 3, 8, 60),
    swap(#"f0", 1024, 10, 1, 8188),
    swap(#"ff00", 16, 3, 7, 120),
    swap(#"ff00", 2048, 10, 0, 16376),
  ]
}

fn transpose(x: ByteArray, swaps: List<Swap>) -> ByteArray {
  when swaps is {
    [] -> x
    [Swap { mask, by }, ..rest] -> {
      let t = and_bytearray(
        False,
        xor_bytearray(False, x, shift_bytearray(x, -by)),
        mask,
      )
      transpose(
        xor_bytearray(False, xor_bytearray(False, x, t), shift_bytearray(t, by)),
        rest,
      )
    }
  }
}

/// The 24 round constants, each bit as two bytes.
const rounds: List<ByteArray> =
  [
    wide(0x1, 63),
    wide(0x8082, 63),
    wide(0x800000000000808a, 63),
    wide(0x8000000080008000, 63),
    wide(0x808b, 63),
    wide(0x80000001, 63),
    wide(0x8000000080008081, 63),
    wide(0x8000000000008009, 63),
    wide(0x8a, 63),
    wide(0x88, 63),
    wide(0x80008009, 63),
    wide(0x8000000a, 63),
    wide(0x8000808b, 63),
    wide(0x800000000000008b, 63),
    wide(0x8000000000008089, 63),
    wide(0x8000000000008003, 63),
    wide(0x8000000000008002, 63),
    wide(0x8000000000000080, 63),
    wide(0x800a, 63),
    wide(0x800000008000000a, 63),
    wide(0x8000000080008081, 63),
    wide(0x8000000000008080, 63),
    wide(0x80000001, 63),
    wide(0x8000000080008008, 63),
  ]

/// Two bytes of ones for each bit of `n`, from bit `z` down.
fn wide(n: Int, z: Int) -> ByteArray {
  if z < 0 {
    ""
  } else {
    let bit = if bit_of(n, z) == 1 {
      #"ffff"
    } else {
      #"0000"
    }
    append_bytearray(bit, wide(n, z - 1))
  }
}

fn bit_of(n: Int, z: Int) -> Int {
  if z == 0 {
    n % 2
  } else {
    bit_of(n / 2, z - 1)
  }
}

fn lane(s: ByteArray, at: Int) -> ByteArray {
  slice_bytearray(at * 128, 128, s)
}

fn xor(a: ByteArray, b: ByteArray) -> ByteArray {
  xor_bytearray(False, a, b)
}

/// `a` where `b` is clear.
fn except(a: ByteArray, b: ByteArray) -> ByteArray {
  and_bytearray(False, complement_bytearray(b), a)
}

/// Is `want` what the 24 rounds make of `s`?
fn permute(rounds: List<ByteArray>, want: ByteArray, s: ByteArray) -> Bool {
  round(
    rounds,
    want,
    lane(s, 31),
    lane(s, 23),
    lane(s, 15),
    lane(s, 7),
    lane(s, 29),
    lane(s, 21),
    lane(s, 13),
    lane(s, 5),
    lane(s, 27),
    lane(s, 19),
    lane(s, 11),
    lane(s, 3),
    lane(s, 25),
    lane(s, 17),
    lane(s, 9),
    lane(s, 1),
    lane(s, 30),
    lane(s, 22),
    lane(s, 14),
    lane(s, 6),
    lane(s, 28),
    lane(s, 20),
    lane(s, 12),
    lane(s, 4),
    lane(s, 26),
  )
}

/// One round and the rest of them, on lanes `a0` to `a24`.
fn round(
  rounds: List<ByteArray>,
  want: ByteArray,
  a0: ByteArray,
  a1: ByteArray,
  a2: ByteArray,
  a3: ByteArray,
  a4: ByteArray,
  a5: ByteArray,
  a6: ByteArray,
  a7: ByteArray,
  a8: ByteArray,
  a9: ByteArray,
  a10: ByteArray,
  a11: ByteArray,
  a12: ByteArray,
  a13: ByteArray,
  a14: ByteArray,
  a15: ByteArray,
  a16: ByteArray,
  a17: ByteArray,
  a18: ByteArray,
  a19: ByteArray,
  a20: ByteArray,
  a21: ByteArray,
  a22: ByteArray,
  a23: ByteArray,
  a24: ByteArray,
) -> Bool {
  when rounds is {
    [] ->
      a0 == lane(want, 31) && a1 == lane(want, 23) && a2 == lane(want, 15) && a3 == lane(
        want,
        7,
      ) && a4 == lane(want, 29) && a5 == lane(want, 21) && a6 == lane(want, 13) && a7 == lane(
        want,
        5,
      ) && a8 == lane(want, 27) && a9 == lane(want, 19) && a10 == lane(want, 11) && a11 == lane(
        want,
        3,
      ) && a12 == lane(want, 25) && a13 == lane(want, 17) && a14 == lane(
        want,
        9,
      ) && a15 == lane(want, 1) && a16 == lane(want, 30) && a17 == lane(
        want,
        22,
      ) && a18 == lane(want, 14) && a19 == lane(want, 6) && a20 == lane(
        want,
        28,
      ) && a21 == lane(want, 20) && a22 == lane(want, 12) && a23 == lane(
        want,
        4,
      ) && a24 == lane(want, 26)
    [rc, ..rest] -> {
      let c0 = xor(a0, xor(a5, xor(a10, xor(a15, a20))))
      let c1 = xor(a1, xor(a6, xor(a11, xor(a16, a21))))
      let c2 = xor(a2, xor(a7, xor(a12, xor(a17, a22))))
      let c3 = xor(a3, xor(a8, xor(a13, xor(a18, a23))))
      let c4 = xor(a4, xor(a9, xor(a14, xor(a19, a24))))
      let d0 = xor(
        c4,
        append_bytearray(slice_bytearray(2, 126, c1), slice_bytearray(0, 2, c1)),
      )
      let d1 = xor(
        c0,
        append_bytearray(slice_bytearray(2, 126, c2), slice_bytearray(0, 2, c2)),
      )
      let d2 = xor(
        c1,
        append_bytearray(slice_bytearray(2, 126, c3), slice_bytearray(0, 2, c3)),
      )
      let d3 = xor(
        c2,
        append_bytearray(slice_bytearray(2, 126, c4), slice_bytearray(0, 2, c4)),
      )
      let d4 = xor(
        c3,
        append_bytearray(slice_bytearray(2, 126, c0), slice_bytearray(0, 2, c0)),
      )
      let b0 = xor(a0, d0)
      let t = xor(a5, d0)
      let b16 = append_bytearray(
        slice_bytearray(72, 56, t),
        slice_bytearray(0, 72, t),
      )
      let t = xor(a10, d0)
      let b7 = append_bytearray(
        slice_bytearray(6, 122, t),
        slice_bytearray(0, 6, t),
      )
      let t = xor(a15, d0)
      let b23 = append_bytearray(
        slice_bytearray(82, 46, t),
        slice_bytearray(0, 82, t),
      )
      let t = xor(a20, d0)
      let b14 = append_bytearray(
        slice_bytearray(36, 92, t),
        slice_bytearray(0, 36, t),
      )
      let t = xor(a1, d1)
      let b10 = append_bytearray(
        slice_bytearray(2, 126, t),
        slice_bytearray(0, 2, t),
      )
      let t = xor(a6, d1)
      let b1 = append_bytearray(
        slice_bytearray(88, 40, t),
        slice_bytearray(0, 88, t),
      )
      let t = xor(a11, d1)
      let b17 = append_bytearray(
        slice_bytearray(20, 108, t),
        slice_bytearray(0, 20, t),
      )
      let t = xor(a16, d1)
      let b8 = append_bytearray(
        slice_bytearray(90, 38, t),
        slice_bytearray(0, 90, t),
      )
      let t = xor(a21, d1)
      let b24 = append_bytearray(
        slice_bytearray(4, 124, t),
        slice_bytearray(0, 4, t),
      )
      let t = xor(a2, d2)
      let b20 = append_bytearray(
        slice_bytearray(124, 4, t),
        slice_bytearray(0, 124, t),
      )
      let t = xor(a7, d2)
      let b11 = append_bytearray(
        slice_bytearray(12, 116, t),
        slice_bytearray(0, 12, t),
      )
      let t = xor(a12, d2)
      let b2 = append_bytearray(
        slice_bytearray(86, 42, t),
        slice_bytearray(0, 86, t),
      )
      let t = xor(a17, d2)
      let b18 = append_bytearray(
        slice_bytearray(30, 98, t),
        slice_bytearray(0, 30, t),
      )
      let t = xor(a22, d2)
      let b9 = append_bytearray(
        slice_bytearray(122, 6, t),
        slice_bytearray(0, 122, t),
      )
      let t = xor(a3, d3)
      let b5 = append_bytearray(
        slice_bytearray(56, 72, t),
        slice_bytearray(0, 56, t),
      )
      let t = xor(a8, d3)
      let b21 = append_bytearray(
        slice_bytearray(110, 18, t),
        slice_bytearray(0, 110, t),
      )
      let t = xor(a13, d3)
      let b12 = append_bytearray(
        slice_bytearray(50, 78, t),
        slice_bytearray(0, 50, t),
      )
      let t = xor(a18, d3)
      let b3 = append_bytearray(
        slice_bytearray(42, 86, t),
        slice_bytearray(0, 42, t),
      )
      let t = xor(a23, d3)
      let b19 = append_bytearray(
        slice_bytearray(112, 16, t),
        slice_bytearray(0, 112, t),
      )
      let t = xor(a4, d4)
      let b15 = append_bytearray(
        slice_bytearray(54, 74, t),
        slice_bytearray(0, 54, t),
      )
      let t = xor(a9, d4)
      let b6 = append_bytearray(
        slice_bytearray(40, 88, t),
        slice_bytearray(0, 40, t),
      )
      let t = xor(a14, d4)
      let b22 = append_bytearray(
        slice_bytearray(78, 50, t),
        slice_bytearray(0, 78, t),
      )
      let t = xor(a19, d4)
      let b13 = append_bytearray(
        slice_bytearray(16, 112, t),
        slice_bytearray(0, 16, t),
      )
      let t = xor(a24, d4)
      let b4 = append_bytearray(
        slice_bytearray(28, 100, t),
        slice_bytearray(0, 28, t),
      )
      round(
        rest,
        want,
        xor(xor(b0, except(b2, b1)), rc),
        xor(b1, except(b3, b2)),
        xor(b2, except(b4, b3)),
        xor(b3, except(b0, b4)),
        xor(b4, except(b1, b0)),
        xor(b5, except(b7, b6)),
        xor(b6, except(b8, b7)),
        xor(b7, except(b9, b8)),
        xor(b8, except(b5, b9)),
        xor(b9, except(b6, b5)),
        xor(b10, except(b12, b11)),
        xor(b11, except(b13, b12)),
        xor(b12, except(b14, b13)),
        xor(b13, except(b10, b14)),
        xor(b14, except(b11, b10)),
        xor(b15, except(b17, b16)),
        xor(b16, except(b18, b17)),
        xor(b17, except(b19, b18)),
        xor(b18, except(b15, b19)),
        xor(b19, except(b16, b15)),
        xor(b20, except(b22, b21)),
        xor(b21, except(b23, b22)),
        xor(b22, except(b24, b23)),
        xor(b23, except(b20, b24)),
        xor(b24, except(b21, b20)),
      )
    }
  }
}

// ---- Tests of the edges that few signatures reach. The rest are in
// `harness.ak`. ----

/// Algorithm 40 of FIPS 204, word for word: `UseHint(h, r)`.
fn use_hint(h: Bool, r: Int) -> Int {
  let r = r % q
  let low = r % width
  let r0 = if low > width / 2 {
    low - width
  } else {
    low
  }
  let (r1, r0) = if r - r0 == q - 1 {
    (0, r0 - 1)
  } else {
    (( r - r0 ) / width, r0)
  }
  if !h {
    r1
  } else if r0 > 0 {
    ( r1 + 1 ) % 44
  } else {
    ( r1 + 43 ) % 44
  }
}

/// Is that what `high` makes of `r`, with no hints and with one in any of these
/// places?
fn same_high(r: Int) -> Bool {
  let w = repeat(integer_to_bytearray(True, 7, r), 8)
  let hinted = use_hint(True, r)
  let plain = use_hint(False, r)
  let all = plain * sum64(255)
  let with = fn(place) {
    high(w, cons_bytearray(place, ""), 0, 1, 256, 255, 0) == all + (
      hinted - plain
    ) * pow64(place)
  }
  high(w, "", 0, 0, 256, 255, 0) == all && with(0) && with(1) && with(130) && with(
    255,
  )
}

/// The same for the values around `r`, and one that is not yet modulo `q`.
fn same_around(r: Int) -> Bool {
  same_high(r) && same_high(r + 1) && same_high(r - 1 + q) && same_high(
    r + 1000 * q,
  )
}

fn pow64(n: Int) -> Int {
  if n == 0 {
    1
  } else {
    64 * pow64(n - 1)
  }
}

fn sum64(n: Int) -> Int {
  if n == 0 {
    1
  } else {
    1 + 64 * sum64(n - 1)
  }
}

test high_part_zero() {
  same_around(0)
}

test high_part_half() {
  same_around(width / 2)
}

test high_part_half_after() {
  same_around(width / 2 + 1)
}

test high_part_one() {
  same_around(width)
}

test high_part_one_and_a_half() {
  same_around(width + width / 2)
}

test high_part_near_the_top() {
  same_around(43 * width + width / 2)
}

test high_part_top() {
  same_around(q - 1)
}

test high_part_below_the_top() {
  same_around(q - 2 - width / 2)
}
