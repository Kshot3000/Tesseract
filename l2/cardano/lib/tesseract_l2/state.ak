//// The state transition, as `l2/src/state.rs`. A fraud proof runs it on one
//// step.
////
//// `Invalid` means the record is not allowed here, so the batch is
//// fraudulent. A witness that does not open the commitments says nothing
//// about the record: it fails the script and never counts as fraud.

use aiken/builtin.{
  append_bytearray, bytearray_to_integer, cons_bytearray, index_bytearray,
  length_of_bytearray, slice_bytearray,
}
use tesseract_l2/hash.{h1, prefix, u64}
use tesseract_l2/key.{key_slots, sig_len}
use tesseract_l2/merkle.{empty_leaf, fold}

pub const tree_depth: Int = 20

pub const tree_size: Int = 1048576

pub const half_tree: Int = 524288

pub const min_amount: Int = 2000000

pub const quota: Int = 16

/// Most records in one step, and the longest record.
pub const group: Int = 6

pub const max_record: Int = 44

const max_u64: Int = 18446744073709551615

const account_prefix: ByteArray = prefix("tesseract/l2/account")

const withdrawal_prefix: ByteArray = prefix("tesseract/l2/withdrawal")

const inbox_prefix: ByteArray = prefix("tesseract/l2/inbox")

const state_prefix: ByteArray = prefix("tesseract/l2/state")

pub type Account {
  key: ByteArray,
  balance: Int,
  nonce: Int,
  key_start: Int,
  window: Int,
  used: Int,
}

pub type State {
  accounts_root: ByteArray,
  account_count: Int,
  wd_root: ByteArray,
  wd_count: Int,
  inbox_count: Int,
  to_midnight: Int,
}

pub type Record {
  Inbox
  Transfer { from: Int, to: Int, amount: Int }
  Open { from: Int, key: ByteArray, amount: Int }
  Withdraw { from: Int, chain: Int, dest: ByteArray, amount: Int }
  Rotate { from: Int, key: ByteArray }
  Malformed
}

pub type Context {
  rollup: ByteArray,
  batch: Int,
  inbox_root: ByteArray,
  inbox_len: Int,
}

pub type Witness {
  msg: ByteArray,
  msg_path: List<ByteArray>,
  from: Account,
  from_path: List<ByteArray>,
  to: Account,
  to_path: List<ByteArray>,
}

pub type Outcome {
  Valid(State)
  Invalid
}

/// `key` is the only part without a fixed width, so the length the hash
/// commits to pins it to 32 bytes.
pub fn account_leaf(a: Account) -> ByteArray {
  h1(
    account_prefix,
    a.key
      |> append_bytearray(u64(a.balance))
      |> append_bytearray(u64(a.nonce))
      |> append_bytearray(u64(a.key_start))
      |> append_bytearray(u64(a.window))
      |> append_bytearray(u64(a.used)),
  )
}

pub fn withdrawal_leaf(
  index: Int,
  chain: Int,
  dest: ByteArray,
  amount: Int,
) -> ByteArray {
  h1(
    withdrawal_prefix,
    append_bytearray(
      u64(index),
      cons_bytearray(chain, append_bytearray(dest, u64(amount))),
    ),
  )
}

pub fn inbox_leaf(msg: ByteArray) -> ByteArray {
  h1(inbox_prefix, msg)
}

/// Both roots are checked for length: with two parts of unknown width, the
/// same bytes could be read as two different states.
pub fn state_root(s: State) -> ByteArray {
  expect length_of_bytearray(s.accounts_root) == 32
  expect length_of_bytearray(s.wd_root) == 32
  h1(
    state_prefix,
    s.accounts_root
      |> append_bytearray(u64(s.account_count))
      |> append_bytearray(s.wd_root)
      |> append_bytearray(u64(s.wd_count))
      |> append_bytearray(u64(s.inbox_count))
      |> append_bytearray(u64(s.to_midnight)),
  )
}

fn int_at(b: ByteArray, at: Int, size: Int) -> Int {
  bytearray_to_integer(False, slice_bytearray(at, size, b))
}

/// The record `b` starts with, and its size. The first byte is the kind, plus
/// 8 times the width of the amount.
pub fn parse(b: ByteArray) -> (Record, Int) {
  let len = length_of_bytearray(b)
  if len == 0 {
    (Malformed, 0)
  } else {
    let head = index_bytearray(b, 0)
    let kind = head % 8
    let width = head / 8
    if head == 0 {
      (Inbox, 1)
    } else if kind == 1 {
      let size = 7 + width
      if width > 8 || size > len {
        (Malformed, 0)
      } else {
        (
          Transfer {
            from: int_at(b, 1, 3),
            to: int_at(b, 4, 3),
            amount: int_at(b, 7, width),
          },
          size,
        )
      }
    } else if kind == 3 {
      // A payment key hash is 28 bytes. The tree holds 32 for either chain.
      let size = 32 + width
      if width > 8 || size > len {
        (Malformed, 0)
      } else {
        (
          Withdraw {
            from: int_at(b, 1, 3),
            chain: 0,
            dest: append_bytearray(slice_bytearray(4, 28, b), #"00000000"),
            amount: int_at(b, 32, width),
          },
          size,
        )
      }
    } else {
      let size = 36 + width
      if width > 8 || size > len {
        (Malformed, 0)
      } else {
        let from = int_at(b, 1, 3)
        let body = slice_bytearray(4, 32, b)
        if kind == 2 {
          (Open { from, key: body, amount: int_at(b, 36, width) }, size)
        } else if kind == 4 {
          (
            Withdraw {
              from,
              chain: 1,
              dest: body,
              amount: int_at(b, 36, width),
            },
            size,
          )
        } else if head == 5 {
          (Rotate { from, key: body }, size)
        } else {
          (Malformed, 0)
        }
      }
    }
  }
}

fn drop(b: ByteArray, n: Int) -> ByteArray {
  slice_bytearray(n, length_of_bytearray(b) - n, b)
}

/// Run one posted step from `pre`: an inbox message, or up to `group` signed
/// records whose senders all had an account in `pre`. (`signed_by` relies on
/// that.) There is one witness per record.
pub fn step(
  pre: State,
  ctx: Context,
  records: ByteArray,
  ws: List<Witness>,
) -> Outcome {
  if records == #"00" {
    expect [w, ..] = ws
    consume_inbox(pre, ctx, w)
  } else {
    run(pre.account_count, pre, ctx, records, ws, group)
  }
}

fn run(
  known: Int,
  s: State,
  ctx: Context,
  records: ByteArray,
  ws: List<Witness>,
  left: Int,
) -> Outcome {
  if records == "" {
    Valid(s)
  } else if left == 0 {
    Invalid
  } else {
    let (r, size) = parse(records)
    when sender(r) is {
      None -> Invalid
      Some(from) ->
        if from >= known {
          Invalid
        } else {
          expect [w, ..ws] = ws
          when signed(s, ctx, r, w, False) is {
            Invalid -> Invalid
            Valid(next) ->
              run(known, next, ctx, drop(records, size), ws, left - 1)
          }
        }
    }
  }
}

fn consume_inbox(pre: State, ctx: Context, w: Witness) -> Outcome {
  let i = pre.inbox_count
  if i >= ctx.inbox_len {
    Invalid
  } else {
    let msg = w.msg
    expect fold(inbox_leaf(msg), i, w.msg_path, tree_depth) == ctx.inbox_root
    // The contract appends nothing but well-formed messages.
    let after = if index_bytearray(msg, 0) == 0 {
      open_account(
        pre,
        w.to_path,
        slice_bytearray(1, 32, msg),
        int_at(msg, 33, 8),
      )
    } else {
      forced(pre, ctx, msg, w)
    }
    Valid(State { ..after, inbox_count: i + 1 })
  }
}

/// A forced transaction: the same rules as any other, except the quota, and
/// a failure does nothing, since its sender and not the sequencer put it
/// here.
fn forced(pre: State, ctx: Context, msg: ByteArray, w: Witness) -> State {
  let record = slice_bytearray(
    1 + sig_len,
    length_of_bytearray(msg) - 1 - sig_len,
    msg,
  )
  let (r, size) = parse(record)
  let sig = slice_bytearray(1, sig_len, msg)
  if size == length_of_bytearray(record) && signature_ok(
    pre,
    ctx,
    r,
    record,
    w,
    sig,
  ) {
    when signed(pre, ctx, r, w, True) is {
      Valid(s) -> s
      Invalid -> pre
    }
  } else {
    pre
  }
}

fn sender(r: Record) -> Option<Int> {
  when r is {
    Transfer { from, .. } -> Some(from)
    Open { from, .. } -> Some(from)
    Withdraw { from, .. } -> Some(from)
    Rotate { from, .. } -> Some(from)
    Inbox | Malformed -> None
  }
}

/// Does `sig` authorise the record from its sender's account in `pre`?
fn signature_ok(
  pre: State,
  ctx: Context,
  r: Record,
  record: ByteArray,
  w: Witness,
  sig: ByteArray,
) -> Bool {
  when sender(r) is {
    None -> False
    Some(from) ->
      if from >= pre.account_count {
        False
      } else {
        let a = w.from
        expect
          fold(account_leaf(a), from, w.from_path, tree_depth) == pre.accounts_root
        verify(from, a.key, a.nonce, a.key_start, ctx, record, sig)
      }
  }
}

fn verify(
  from: Int,
  key: ByteArray,
  nonce: Int,
  key_start: Int,
  ctx: Context,
  record: ByteArray,
  sig: ByteArray,
) -> Bool {
  let pos = nonce - key_start
  length_of_bytearray(sig) == sig_len && pos < key_slots && key.verify(
    key,
    ctx.rollup,
    from,
    nonce,
    pos,
    record,
    sig,
  )
}

/// Is record `i` of a step that starts in `pre` one its sender signed, or one
/// that needs no signature? `w` opens the sender in `pre`. Only the sender's
/// own records change its key and nonce, so the ones before `i` tell the rest.
pub fn signed_by(
  pre: State,
  ctx: Context,
  records: ByteArray,
  i: Int,
  w: Witness,
  sig: ByteArray,
) -> Bool {
  when pick(records, i) is {
    Missing -> True
    Broken -> False
    Found(from, record) ->
      if from >= pre.account_count {
        False
      } else {
        let a = w.from
        expect
          fold(account_leaf(a), from, w.from_path, tree_depth) == pre.accounts_root
        let (key, nonce, key_start) = advance(
          records,
          i,
          from,
          a.key,
          a.nonce,
          a.key_start,
        )
        verify(from, key, nonce, key_start, ctx, record, sig)
      }
  }
}

type Picked {
  Found(Int, ByteArray)
  // An inbox message, which is Cardano's own record, or no record at all.
  Missing
  Broken
}

fn pick(records: ByteArray, i: Int) -> Picked {
  if records == "" {
    Missing
  } else {
    let (r, size) = parse(records)
    when sender(r) is {
      None ->
        if r == Inbox {
          Missing
        } else {
          Broken
        }
      Some(from) ->
        if i == 0 {
          Found(from, slice_bytearray(0, size, records))
        } else {
          pick(drop(records, size), i - 1)
        }
    }
  }
}

/// The key, nonce and key start of `from` after the first `i` records.
fn advance(
  records: ByteArray,
  i: Int,
  from: Int,
  key: ByteArray,
  nonce: Int,
  key_start: Int,
) -> (ByteArray, Int, Int) {
  if i == 0 {
    (key, nonce, key_start)
  } else {
    let (r, size) = parse(records)
    let rest = drop(records, size)
    if sender(r) != Some(from) {
      advance(rest, i - 1, from, key, nonce, key_start)
    } else {
      when r is {
        Rotate { key: new, .. } ->
          advance(rest, i - 1, from, new, nonce + 1, nonce + 1)
        _ -> advance(rest, i - 1, from, key, nonce + 1, key_start)
      }
    }
  }
}

fn open_account(
  pre: State,
  path: List<ByteArray>,
  key: ByteArray,
  amount: Int,
) -> State {
  let i = pre.account_count
  expect fold(empty_leaf, i, path, tree_depth) == pre.accounts_root
  let leaf = account_leaf(
    Account { key, balance: amount, nonce: 0, key_start: 0, window: 0, used: 0 },
  )
  State {
    ..pre,
    accounts_root: fold(leaf, i, path, tree_depth),
    account_count: i + 1,
  }
}

/// The sender's account after it sends `r`, or `None` if it may not.
pub fn debit(
  a: Account,
  ctx: Context,
  r: Record,
  is_forced: Bool,
) -> Option<Account> {
  let used = if a.window == ctx.batch {
    a.used
  } else {
    0
  }
  let pos = a.nonce - a.key_start
  if !is_forced && used >= quota {
    None
  } else {
    let nonce = a.nonce + 1
    let window = ctx.batch
    let used = used + 1
    when r is {
      Rotate { key, .. } ->
        if pos >= key_slots || key == a.key {
          None
        } else {
          Some(
            Account {
              key,
              balance: a.balance,
              nonce,
              key_start: nonce,
              window,
              used,
            },
          )
        }
      Transfer { amount, .. } -> spend(a, pos, amount, nonce, window, used)
      Open { amount, .. } -> spend(a, pos, amount, nonce, window, used)
      Withdraw { amount, .. } -> spend(a, pos, amount, nonce, window, used)
      Inbox | Malformed -> None
    }
  }
}

/// The last one-time key may only install a new key, so an account can never
/// run out of keys with funds in it.
fn spend(
  a: Account,
  pos: Int,
  amount: Int,
  nonce: Int,
  window: Int,
  used: Int,
) -> Option<Account> {
  if pos >= key_slots - 1 || amount == 0 || amount > a.balance {
    None
  } else {
    Some(Account { ..a, balance: a.balance - amount, nonce, window, used })
  }
}

fn signed(
  pre: State,
  ctx: Context,
  r: Record,
  w: Witness,
  is_forced: Bool,
) -> Outcome {
  when sender(r) is {
    None -> Invalid
    Some(from) ->
      if from >= pre.account_count {
        Invalid
      } else {
        // Open the sender before judging anything that depends on it.
        expect
          fold(account_leaf(w.from), from, w.from_path, tree_depth) == pre.accounts_root
        when debit(w.from, ctx, r, is_forced) is {
          None -> Invalid
          Some(b) ->
            credit(
              State {
                ..pre,
                accounts_root: fold(
                  account_leaf(b),
                  from,
                  w.from_path,
                  tree_depth,
                ),
              },
              r,
              w,
            )
        }
      }
  }
}

/// The second half of a record, on the state after the sender's update.
fn credit(mid: State, r: Record, w: Witness) -> Outcome {
  when r is {
    Rotate { .. } -> Valid(mid)
    Transfer { to, amount, .. } ->
      if to >= mid.account_count {
        Invalid
      } else {
        expect
          fold(account_leaf(w.to), to, w.to_path, tree_depth) == mid.accounts_root
        let balance = w.to.balance + amount
        if balance > max_u64 {
          Invalid
        } else {
          Valid(
            State {
              ..mid,
              accounts_root: fold(
                account_leaf(Account { ..w.to, balance }),
                to,
                w.to_path,
                tree_depth,
              ),
            },
          )
        }
      }
    Open { key, amount, .. } ->
      if amount < min_amount || mid.account_count >= half_tree {
        Invalid
      } else {
        Valid(open_account(mid, w.to_path, key, amount))
      }
    Withdraw { chain, dest, amount, .. } -> {
      let i = mid.wd_count
      let to_midnight = if chain == 1 {
        mid.to_midnight + amount
      } else {
        mid.to_midnight
      }
      if amount < min_amount || i >= tree_size || to_midnight > max_u64 {
        Invalid
      } else {
        expect fold(empty_leaf, i, w.to_path, tree_depth) == mid.wd_root
        Valid(
          State {
            ..mid,
            wd_root: fold(
              withdrawal_leaf(i, chain, dest, amount),
              i,
              w.to_path,
              tree_depth,
            ),
            wd_count: i + 1,
            to_midnight,
          },
        )
      }
    }
    Inbox | Malformed -> Invalid
  }
}
