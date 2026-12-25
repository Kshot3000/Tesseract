//// Account and attestor signatures: one WOTS+ one-time key (n = 16, w = 16,
//// 35 chains) under a Merkle tree, as `l2/src/key.rs`. An account's tree has
//// 1,024 of them.

use aiken/builtin.{
  append_bytearray, index_bytearray, length_of_bytearray, sha2_256,
  slice_bytearray,
}
use tesseract_l2/hash.{prefix, u64}

pub const key_slots: Int = 1024

pub const sig_len: Int = 752

const len16: ByteArray = u64(16)

/// The address of every account key: layer 2, period 0.
const layer: ByteArray = append_bytearray(u64(2), u64(0))

const f_prefix: ByteArray = append_bytearray(prefix("tesseract/hkes/f"), len16)

const pk_prefix: ByteArray =
  append_bytearray(prefix("tesseract/hkes/wots-pk"), len16)

const node_prefix: ByteArray =
  append_bytearray(prefix("tesseract/l2/key-node"), len16)

const msg_prefix: ByteArray =
  append_bytearray(prefix("tesseract/l2/msg"), len16)

const commitment_prefix: ByteArray =
  append_bytearray(prefix("tesseract/l2/pk"), len16)

/// `u64le(step) || u64le(16)` for steps 0 to 14: what stands between a
/// chain's address and its value.
const steps: List<ByteArray> =
  [
    #"00000000000000001000000000000000", #"01000000000000001000000000000000",
    #"02000000000000001000000000000000", #"03000000000000001000000000000000",
    #"04000000000000001000000000000000", #"05000000000000001000000000000000",
    #"06000000000000001000000000000000", #"07000000000000001000000000000000",
    #"08000000000000001000000000000000", #"09000000000000001000000000000000",
    #"0a000000000000001000000000000000", #"0b000000000000001000000000000000",
    #"0c000000000000001000000000000000", #"0d000000000000001000000000000000",
    #"0e000000000000001000000000000000",
  ]

fn trunc(h: ByteArray) -> ByteArray {
  slice_bytearray(0, 16, h)
}

fn walk(steps: List<ByteArray>, pre: ByteArray, x: ByteArray) -> ByteArray {
  when steps is {
    [] -> x
    [s, ..rest] ->
      walk(
        rest,
        pre,
        trunc(sha2_256(append_bytearray(pre, append_bytearray(s, x)))),
      )
  }
}

fn skip(steps: List<ByteArray>, n: Int) -> List<ByteArray> {
  if n == 0 {
    steps
  } else {
    expect [_, ..rest] = steps
    skip(rest, n - 1)
  }
}

/// The end of chain `i`, whose signature value sits at position `d`.
fn chain_end(sig: ByteArray, pre: ByteArray, i: Int, d: Int) -> ByteArray {
  walk(
    skip(steps, d),
    append_bytearray(pre, u64(i)),
    slice_bytearray(32 + 16 * i, 16, sig),
  )
}

/// The ends of the 32 message chains, then the 3 checksum chains.
fn chain_ends(
  sig: ByteArray,
  pre: ByteArray,
  digest: ByteArray,
  k: Int,
  csum: Int,
  ends: ByteArray,
) -> ByteArray {
  if k == 16 {
    append_bytearray(
      ends,
      append_bytearray(
        chain_end(sig, pre, 32, csum / 256),
        append_bytearray(
          chain_end(sig, pre, 33, csum / 16 % 16),
          chain_end(sig, pre, 34, csum % 16),
        ),
      ),
    )
  } else {
    let b = index_bytearray(digest, k)
    let hi = b / 16
    let lo = b % 16
    chain_ends(
      sig,
      pre,
      digest,
      k + 1,
      csum + 30 - hi - lo,
      append_bytearray(
        ends,
        append_bytearray(
          chain_end(sig, pre, 2 * k, hi),
          chain_end(sig, pre, 2 * k + 1, lo),
        ),
      ),
    )
  }
}

fn climb(
  sig: ByteArray,
  pre: ByteArray,
  level: Int,
  index: Int,
  acc: ByteArray,
) -> ByteArray {
  let at = 592 + 16 * level
  if at >= length_of_bytearray(sig) {
    acc
  } else {
    let sib = slice_bytearray(at, 16, sig)
    let addr = append_bytearray(u64(level + 1), u64(index / 2))
    let pair = if index % 2 == 0 {
      append_bytearray(acc, append_bytearray(len16, sib))
    } else {
      append_bytearray(sib, append_bytearray(len16, acc))
    }
    climb(
      sig,
      pre,
      level + 1,
      index / 2,
      trunc(
        sha2_256(
          append_bytearray(
            pre,
            append_bytearray(addr, append_bytearray(len16, pair)),
          ),
        ),
      ),
    )
  }
}

/// Does `sig` sign `record` as transaction `nonce` of `account`, with the
/// one-time key at `pos` of the key committed to by `key`? The signature says
/// how deep the key's tree is. That is safe: a node's hash holds its level, so
/// a tree has one depth for its root.
pub fn verify(
  key: ByteArray,
  rollup: ByteArray,
  account: Int,
  nonce: Int,
  pos: Int,
  record: ByteArray,
  sig: ByteArray,
) -> Bool {
  let ps = slice_bytearray(0, 16, sig)
  let digest = trunc(
    sha2_256(
      msg_prefix
        |> append_bytearray(ps)
        |> append_bytearray(len16)
        |> append_bytearray(u64(account))
        |> append_bytearray(u64(nonce))
        |> append_bytearray(len16)
        |> append_bytearray(slice_bytearray(16, 16, sig))
        |> append_bytearray(u64(length_of_bytearray(rollup)))
        |> append_bytearray(rollup)
        |> append_bytearray(u64(length_of_bytearray(record)))
        |> append_bytearray(record),
    ),
  )
  key == implied_key(sig, ps, digest, pos)
}

/// The key commitment under which `sig` signs `digest` at `pos`.
pub fn implied_key(
  sig: ByteArray,
  ps: ByteArray,
  digest: ByteArray,
  pos: Int,
) -> ByteArray {
  let addr = append_bytearray(layer, u64(pos))
  let pre = f_prefix
    |> append_bytearray(ps)
    |> append_bytearray(u64(40))
    |> append_bytearray(addr)
  let leaf = trunc(
    sha2_256(
      pk_prefix
        |> append_bytearray(ps)
        |> append_bytearray(u64(24))
        |> append_bytearray(addr)
        |> append_bytearray(u64(560))
        |> append_bytearray(chain_ends(sig, pre, digest, 0, 0, "")),
    ),
  )
  let node_pre = node_prefix
    |> append_bytearray(ps)
    |> append_bytearray(len16)
  let root = climb(sig, node_pre, 0, pos, leaf)
  sha2_256(
    commitment_prefix
      |> append_bytearray(ps)
      |> append_bytearray(len16)
      |> append_bytearray(root),
  )
}
