//// Merkle paths, as `l2/src/smt.rs`.

use aiken/builtin.{append_bytearray, sha2_256}
use tesseract_l2/hash.{prefix, u64}

const len32: ByteArray = u64(32)

const node_prefix: ByteArray =
  append_bytearray(prefix("tesseract/l2/node"), len32)

pub const empty_leaf: ByteArray = sha2_256(prefix("tesseract/l2/empty"))

/// `l` or `r` may come from a redeemer with any length. The other one is
/// always a hash, so two different pairs never give the same bytes.
pub fn node(l: ByteArray, r: ByteArray) -> ByteArray {
  sha2_256(
    append_bytearray(
      node_prefix,
      append_bytearray(l, append_bytearray(len32, r)),
    ),
  )
}

/// The root that `leaf` at `index` implies. Fails unless the path is exactly
/// `depth` long and the index fits in it.
pub fn fold(
  leaf: ByteArray,
  index: Int,
  path: List<ByteArray>,
  depth: Int,
) -> ByteArray {
  when path is {
    [] -> {
      expect depth == 0 && index == 0
      leaf
    }
    [sib, ..rest] ->
      if index % 2 == 0 {
        fold(node(leaf, sib), index / 2, rest, depth - 1)
      } else {
        fold(node(sib, leaf), index / 2, rest, depth - 1)
      }
  }
}

/// Depth of the tree over `n >= 1` leaves: `ceil(log2 n)`.
pub fn depth_for(n: Int) -> Int {
  if n <= 1 {
    0
  } else {
    1 + depth_for(( n + 1 ) / 2)
  }
}

/// Root over `leaves` (at least one), padded with empty leaves to a power of
/// two.
pub fn root_of(leaves: List<ByteArray>) -> ByteArray {
  climb(leaves, empty_leaf)
}

fn climb(level: List<ByteArray>, empty: ByteArray) -> ByteArray {
  when level is {
    [root] -> root
    _ -> climb(pair_up(level, empty), node(empty, empty))
  }
}

fn pair_up(level: List<ByteArray>, empty: ByteArray) -> List<ByteArray> {
  when level is {
    [] -> []
    [l, ..rest] ->
      when rest is {
        [] -> [node(l, empty)]
        [r, ..rest] -> [node(l, r), ..pair_up(rest, empty)]
      }
  }
}
