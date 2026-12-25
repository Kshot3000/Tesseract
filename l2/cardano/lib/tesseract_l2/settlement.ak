//// The settlement record and its actions, as `l2/src/settlement.rs`.
//// Anything not allowed fails.

use aiken/builtin.{
  append_bytearray, cons_bytearray, index_bytearray, length_of_bytearray,
  serialise_data, sha2_256, slice_bytearray,
}
use aiken/collection/list
use tesseract_l2/hash.{h1, prefix, u64}
use tesseract_l2/key.{verify}
use tesseract_l2/merkle.{Path, depth_for, empty_leaf, fold, root_of}
use tesseract_l2/mldsa.{fact, signed_digest}
use tesseract_l2/state.{
  Context, Everything, Invalid, Nothing, Signature, State, Valid, Witness, group,
  half_tree, inbox_leaf, max_record, min_amount, needs, state_root, step,
  tree_depth, withdrawal_leaf,
} as l2

pub const inbox_batch: Int = 64

/// Depth of the tree of batches, and how many can wait for finality at once.
const batch_depth: Int = 15

const max_pending: Int = 32768

pub const max_validity_ms: Int = 3600000

/// Depth of the tree of demands: `step * 8 + record` is an index in it.
const demand_depth: Int = 13

const max_steps: Int = 1024

const max_entry: Int = 32 + group * max_record

const step_prefix: ByteArray = prefix("tesseract/l2/step")

const notice_prefix: ByteArray = prefix("tesseract/l2/notice")

const notice_token_prefix: ByteArray = prefix("tesseract/l2/notice-token")

const batch_prefix: ByteArray = prefix("tesseract/l2/batch")

const demand_prefix: ByteArray = prefix("tesseract/l2/demand")

pub const claimed_leaf: ByteArray = sha2_256(prefix("tesseract/l2/claimed"))

/// Root of an empty tree of depth 20.
pub const empty_root: ByteArray =
  #"8cc7e437f3cc69a464c95485ca117570a993fe572781d3d2f68f733d1d6dccc7"

/// The same, of depth `demand_depth`.
const no_demands: ByteArray =
  #"917d4827a77c6ce81d79e16b68da1788d3fbf860056f6ff0a74c3df542982726"

/// The same, of depth `batch_depth`.
const no_batches: ByteArray =
  #"ef9d64179e26b908bb5a4cafb9ca9c29a26a7d8709654fbd73e6aff9c1324217"

pub type Params {
  sequencer: ByteArray,
  attestors: List<ByteArray>,
  quorum: Int,
  window: Int,
  response: Int,
  stale: Int,
  /// What a reverted batch costs its author, and what a demand costs until it
  /// goes unanswered, in lovelace.
  bond: Int,
  demand: Int,
  /// How long before a proof its notice must have been given, in ms.
  notice: Int,
}

/// What the next batch builds on.
pub type Tip {
  number: Int,
  post_root: ByteArray,
  inbox_done: Int,
  inbox_len: Int,
}

/// What is kept of the last final batch.
pub type Final {
  tip: Tip,
  wd_root: ByteArray,
  to_midnight: Int,
}

/// A batch waiting for finality.
pub type Batch {
  tip: Tip,
  /// Who posted it, by key hash.
  by: ByteArray,
  pre_root: ByteArray,
  steps_root: ByteArray,
  steps: Int,
  wd_root: ByteArray,
  to_midnight: Int,
  inbox_root: ByteArray,
  committed_at: Int,
  /// Root over the demands made of it, and how many are unanswered.
  demands_root: ByteArray,
  open_demands: Int,
}

/// A pending batch, shown to be one.
pub type BatchOpening {
  batch: Batch,
  path: Path,
}

/// The contract's record. Its size does not depend on what is pending.
pub type Settlement {
  params: Params,
  inbox_len: Int,
  inbox_root: ByteArray,
  claimed_root: ByteArray,
  returns: Int,
  returned: Int,
  /// Lovelace the sequencer has at stake.
  bond: Int,
  progress_at: Int,
  finalized: Final,
  /// The newest batch: `finalized` if none is pending.
  tip: Tip,
  /// The pending batches, each at its number modulo `max_pending`. What is at
  /// other places is left over and cannot be opened.
  batches_root: ByteArray,
}

/// An unanswered demand: until when it can be answered, who is paid if it is
/// not, and whether they gave notice and so get the reward too.
pub type Asked {
  deadline: Int,
  by: ByteArray,
  noticed: Bool,
}

/// Shows that `owner` said at time `at` that they had a proof, without saying
/// against what. Without one a proof works, but pays nothing: anyone can copy
/// it out of a waiting transaction, and a copier's notice comes too late.
pub type Notice {
  owner: ByteArray,
  at: Int,
  salt: ByteArray,
}

pub type StepOpening {
  entry: ByteArray,
  path: Path,
  prev_entry: ByteArray,
  prev_path: Path,
  pre: State,
}

pub type Action {
  Deposit { key: ByteArray, amount: Int, path: Path }
  Force { msg: ByteArray, path: Path }
  Commit { entries: List<ByteArray>, post: State, old: ByteArray, path: Path }
  Demand {
    batch: BatchOpening,
    step: Int,
    record: Int,
    notice: Option<Notice>,
    path: Path,
  }
  Answer {
    batch: BatchOpening,
    step: Int,
    record: Int,
    open: StepOpening,
    witness: Witness,
    asked: Asked,
    path: Path,
  }
  Fraud {
    batch: BatchOpening,
    before: Option<BatchOpening>,
    step: Int,
    open: StepOpening,
    witnesses: List<Witness>,
    notice: Option<Notice>,
  }
  Timeout {
    batch: BatchOpening,
    before: Option<BatchOpening>,
    step: Int,
    record: Int,
    asked: Asked,
    path: Path,
  }
  Finalize { batch: BatchOpening }
  Claim {
    index: Int,
    dest: ByteArray,
    amount: Int,
    path: Path,
    claimed_path: Path,
  }
  Return { key: ByteArray, amount: Int, path: Path, sigs: List<ByteArray> }
  Bond { amount: Int }
  Unbond
}

/// What the transaction around the action shows.
pub type Env {
  rollup: ByteArray,
  from: Int,
  to: Int,
  signers: List<ByteArray>,
  /// Names of the notice and signature tokens it shows.
  shown: List<ByteArray>,
}

/// Lovelace the action moves: into the contract, or out to a key hash.
pub type Funds {
  Still
  In(Int)
  Out { key_hash: ByteArray, amount: Int }
}

pub fn genesis(params: Params, now: Int) -> Settlement {
  expect length_of_bytearray(params.sequencer) == 28
  expect params.window > 0 && params.response > 0
  expect params.stale > params.window + params.response
  // Two quorums always share an attestor.
  expect [a, b, c] = params.attestors
  expect list.all(params.attestors, fn(k) { length_of_bytearray(k) == 32 })
  expect a != b && b != c && a != c
  expect params.quorum == 2 || params.quorum == 3
  // Every payout is large enough for an output.
  expect params.bond >= 2 * min_amount && params.demand >= min_amount
  expect params.notice > 0 && params.notice < params.window
  let post_root = state_root(
    State {
      accounts_root: empty_root,
      account_count: 0,
      wd_root: empty_root,
      wd_count: 0,
      inbox_count: 0,
      to_midnight: 0,
    },
  )
  let tip = Tip { number: 0, post_root, inbox_done: 0, inbox_len: 0 }
  Settlement {
    params,
    inbox_len: 0,
    inbox_root: empty_root,
    claimed_root: empty_root,
    returns: 0,
    returned: 0,
    bond: 0,
    progress_at: now,
    finalized: Final { tip, wd_root: empty_root, to_midnight: 0 },
    tip,
    batches_root: no_batches,
  }
}

fn replace(
  root: ByteArray,
  index: Int,
  path: Path,
  old: ByteArray,
  new: ByteArray,
  depth: Int,
) -> ByteArray {
  expect fold(old, index, path, depth) == root
  fold(new, index, path, depth)
}

/// The leaf of a demand.
fn demand_leaf(open: Asked) -> ByteArray {
  h1(demand_prefix, serialise_data(open))
}

/// The leaf of one that was answered.
const answered_leaf: ByteArray = h1(demand_prefix, "")

/// Where a demand for this record sits, and what a notice of it names.
fn slot(b: Batch, step: Int, record: Int) -> Int {
  expect step >= 0 && step < b.steps && record >= 0 && record < group
  step * 8 + record
}

fn push_inbox(s: Settlement, msg: ByteArray, path: Path) -> Settlement {
  expect s.inbox_len < half_tree
  Settlement {
    ..s,
    inbox_len: s.inbox_len + 1,
    inbox_root: replace(
      s.inbox_root,
      s.inbox_len,
      path,
      empty_leaf,
      inbox_leaf(msg),
      tree_depth,
    ),
  }
}

fn batch_leaf(b: Batch) -> ByteArray {
  h1(batch_prefix, serialise_data(b))
}

/// Check that `o` is a pending batch.
fn pending(s: Settlement, o: BatchOpening) -> Batch {
  let BatchOpening { batch: b, path } = o
  let n = b.tip.number
  expect n > s.finalized.tip.number && n <= s.tip.number
  expect
    fold(batch_leaf(b), n % max_pending, path, batch_depth) == s.batches_root
  b
}

/// Put `new` in the place of the batch `o` opens.
fn amend(s: Settlement, o: BatchOpening, new: Batch) -> Settlement {
  let at = new.tip.number % max_pending
  let batches_root = fold(batch_leaf(new), at, o.path, batch_depth)
  Settlement { ..s, batches_root }
}

/// The name of the token that carries notice `hash`, given at time `at`.
pub fn notice_token(at: Int, hash: ByteArray) -> ByteArray {
  h1(notice_token_prefix, append_bytearray(u64(at), hash))
}

/// Who gave notice, in time, of a proof against `place` in `b`: a demand's is
/// its `slot`, and a wrong step's one that no demand can have.
fn noticed(
  s: Settlement,
  env: Env,
  b: Batch,
  place: Int,
  notice: Option<Notice>,
) -> Option<ByteArray> {
  when notice is {
    None -> None
    Some(Notice { owner, at, salt }) -> {
      let said: Data = [
        builtin.b_data(owner),
        builtin.b_data(b.steps_root),
        builtin.i_data(place),
        builtin.b_data(salt),
      ]
      expect
        list.has(
          env.shown,
          notice_token(at, h1(notice_prefix, serialise_data(said))),
        )
      expect env.from >= at + s.params.notice
      Some(owner)
    }
  }
}

/// Drop `b` and all after it. `before` opens the batch it was built on, unless
/// that is final. The author loses a bond, and half of that is the `reward`.
fn revert(
  s: Settlement,
  b: Batch,
  before: Option<BatchOpening>,
) -> (Settlement, Int) {
  let tip = if b.tip.number - 1 == s.finalized.tip.number {
    expect before == None
    s.finalized.tip
  } else {
    expect Some(o) = before
    let last = pending(s, o)
    expect last.tip.number == b.tip.number - 1
    last.tip
  }
  // One bond covers all the sequencer has waiting, so an earlier proof may
  // have taken it. Anyone else put theirs in with the batch.
  let (lost, bond) = if b.by == s.params.sequencer {
    let lost = min(s.bond, s.params.bond)
    (lost, s.bond - lost)
  } else {
    (s.params.bond, s.bond)
  }
  (Settlement { ..s, tip, bond }, lost / 2)
}

/// What the record fixes for a batch.
pub fn context(b: Batch, rollup: ByteArray) -> Context {
  Context {
    rollup,
    batch: b.tip.number,
    inbox_root: b.inbox_root,
    inbox_len: b.tip.inbox_len,
  }
}

fn entry_leaf(entry: ByteArray) -> ByteArray {
  h1(step_prefix, entry)
}

fn entry_root(entry: ByteArray) -> ByteArray {
  slice_bytearray(0, 32, entry)
}

fn entry_records(entry: ByteArray) -> ByteArray {
  slice_bytearray(32, length_of_bytearray(entry) - 32, entry)
}

/// Check that `o` opens step `i` of `b`.
fn opens(b: Batch, i: Int, o: StepOpening) -> Bool {
  let depth = depth_for(b.steps)
  let pre_root = if i == 0 {
    b.pre_root
  } else {
    expect
      fold(entry_leaf(o.prev_entry), i - 1, o.prev_path, depth) == b.steps_root
    entry_root(o.prev_entry)
  }
  and {
    i >= 0,
    i < b.steps,
    fold(entry_leaf(o.entry), i, o.path, depth) == b.steps_root,
    state_root(o.pre) == pre_root,
  }
}

fn short(env: Env) -> Bool {
  env.from <= env.to && env.to - env.from <= max_validity_ms
}

fn last_entry(xs: List<ByteArray>) -> ByteArray {
  expect [x, ..rest] = xs
  when rest is {
    [] -> x
    _ -> last_entry(rest)
  }
}

fn min(a: Int, b: Int) -> Int {
  if a < b {
    a
  } else {
    b
  }
}

/// How many attestors signed return number `index`. There is one signature per attestor, in order,
/// empty if there is none; one that is there must verify.
fn attested(
  attestors: List<ByteArray>,
  rollup: ByteArray,
  index: Int,
  payload: ByteArray,
  sigs: List<ByteArray>,
) -> Int {
  when attestors is {
    [] -> {
      expect sigs == []
      0
    }
    [key, ..others] -> {
      expect [sig, ..rest] = sigs
      let n = attested(others, rollup, index, payload, rest)
      if sig == "" {
        n
      } else {
        expect verify(key, rollup, index, payload, sig)
        n + 1
      }
    }
  }
}

/// The record after `action`, and the funds it moves.
pub fn apply(s: Settlement, env: Env, action: Action) -> (Settlement, Funds) {
  when action is {
    Deposit { key, amount, path } -> {
      expect amount >= min_amount
      expect length_of_bytearray(key) == 32
      let msg = cons_bytearray(0, append_bytearray(key, u64(amount)))
      (push_inbox(s, msg, path), In(amount))
    }
    Force { msg, path } -> {
      let len = length_of_bytearray(msg)
      expect len > 41 && len <= 41 + max_record
      expect index_bytearray(msg, 0) == 1
      expect
        list.has(
          env.shown,
          fact(
            slice_bytearray(1, 32, msg),
            // The nonce and the record follow the key.
            signed_digest(
              append_bytearray(env.rollup, slice_bytearray(33, len, msg)),
            ),
          ),
        )
      (push_inbox(s, msg, path), Still)
    }
    Commit { entries, post, old, path } -> {
      expect short(env)
      let (by, funds) = if list.has(env.signers, s.params.sequencer) {
        expect s.bond >= s.params.bond
        (s.params.sequencer, Still)
      } else {
        expect env.from >= s.progress_at + s.params.stale
        expect [first, ..] = env.signers
        (first, In(s.params.bond))
      }
      let tip = s.tip
      expect tip.number - s.finalized.tip.number < max_pending
      expect length_of_bytearray(old) == 32
      let post_root = state_root(post)
      expect entry_root(last_entry(entries)) == post_root
      expect post.inbox_count <= s.inbox_len
      expect
        post.inbox_count >= min(tip.inbox_len, tip.inbox_done + inbox_batch)
      let leaves = list.map(
        entries,
        fn(e) {
          let len = length_of_bytearray(e)
          expect len > 32 && len <= max_entry
          entry_leaf(e)
        },
      )
      let steps = list.length(entries)
      expect steps <= max_steps
      let batch = Batch {
        tip: Tip {
          number: tip.number + 1,
          post_root,
          inbox_done: post.inbox_count,
          inbox_len: s.inbox_len,
        },
        by,
        pre_root: tip.post_root,
        steps_root: root_of(leaves),
        steps,
        wd_root: post.wd_root,
        to_midnight: post.to_midnight,
        inbox_root: s.inbox_root,
        committed_at: env.to,
        demands_root: no_demands,
        open_demands: 0,
      }
      let batches_root = replace(
        s.batches_root,
        batch.tip.number % max_pending,
        path,
        old,
        batch_leaf(batch),
        batch_depth,
      )
      (Settlement { ..s, tip: batch.tip, batches_root }, funds)
    }
    Demand { batch, step, record, notice, path } -> {
      let b = pending(s, batch)
      expect short(env)
      expect env.to <= b.committed_at + s.params.window
      let place = slot(b, step, record)
      let deadline = env.to + s.params.response
      let asked = when noticed(s, env, b, place, notice) is {
        Some(by) -> Asked { deadline, by, noticed: True }
        None -> {
          expect [by, ..] = env.signers
          Asked { deadline, by, noticed: False }
        }
      }
      let demands_root = replace(
        b.demands_root,
        place,
        path,
        empty_leaf,
        demand_leaf(asked),
        demand_depth,
      )
      let b = Batch { ..b, demands_root, open_demands: b.open_demands + 1 }
      (amend(s, batch, b), In(s.params.demand))
    }
    Answer { batch, step, record, open, witness, asked, path } -> {
      let b = pending(s, batch)
      expect opens(b, step, open)
      expect
        when
          needs(
            open.pre,
            context(b, env.rollup),
            entry_records(open.entry),
            record,
            witness,
          )
        is {
          Nothing -> True
          Everything -> False
          Signature { key, digest } -> list.has(env.shown, fact(key, digest))
        }
      expect env.to <= asked.deadline
      let demands_root = replace(
        b.demands_root,
        slot(b, step, record),
        path,
        demand_leaf(asked),
        answered_leaf,
        demand_depth,
      )
      let b = Batch { ..b, demands_root, open_demands: b.open_demands - 1 }
      (amend(s, batch, b), Out { key_hash: b.by, amount: s.params.demand })
    }
    Fraud { batch, before, step: i, open, witnesses, notice } -> {
      let b = pending(s, batch)
      expect opens(b, i, open)
      let claimed = entry_root(open.entry)
      let ctx = context(b, env.rollup)
      expect
        when step(open.pre, ctx, entry_records(open.entry), witnesses) is {
          Valid(p) -> state_root(p) != claimed
          Invalid -> True
        }
      let (next, amount) = revert(s, b, before)
      (
        next,
        when noticed(s, env, b, i * 8 + 7, notice) is {
          Some(key_hash) ->
            if amount == 0 {
              Still
            } else {
              Out { key_hash, amount }
            }
          None -> Still
        },
      )
    }
    Timeout { batch, before, step, record, asked, path } -> {
      let b = pending(s, batch)
      expect env.from > asked.deadline
      expect
        fold(demand_leaf(asked), slot(b, step, record), path, demand_depth) == b.demands_root
      let (next, reward) = revert(s, b, before)
      let amount = if asked.noticed {
        s.params.demand + reward
      } else {
        s.params.demand
      }
      (next, Out { key_hash: asked.by, amount })
    }
    Finalize { batch } -> {
      let b = pending(s, batch)
      expect b.tip.number == s.finalized.tip.number + 1
      expect env.from > b.committed_at + s.params.window
      expect b.open_demands == 0
      let finalized = Final {
        tip: b.tip,
        wd_root: b.wd_root,
        to_midnight: b.to_midnight,
      }
      (
        Settlement { ..s, progress_at: env.from, finalized },
        if b.by == s.params.sequencer {
          Still
        } else {
          Out { key_hash: b.by, amount: s.params.bond }
        },
      )
    }
    Claim { index, dest, amount, path, claimed_path } -> {
      let leaf = withdrawal_leaf(index, 0, dest, amount)
      expect fold(leaf, index, path, tree_depth) == s.finalized.wd_root
      (
        Settlement {
          ..s,
          claimed_root: replace(
            s.claimed_root,
            index,
            claimed_path,
            empty_leaf,
            claimed_leaf,
            tree_depth,
          ),
        },
        Out { key_hash: slice_bytearray(0, 28, dest), amount },
      )
    }
    Return { key, amount, path, sigs } -> {
      expect amount >= min_amount
      expect length_of_bytearray(key) == 32
      // The attestors are trusted with what is on Midnight, and with nothing
      // else: no more comes back than went out.
      let returned = s.returned + amount
      expect returned <= s.finalized.to_midnight
      let payload = append_bytearray(key, u64(amount))
      expect
        attested(s.params.attestors, env.rollup, s.returns, payload, sigs) >= s.params.quorum
      (
        Settlement {
          ..push_inbox(s, cons_bytearray(0, payload), path),
          returns: s.returns + 1,
          returned,
        },
        Still,
      )
    }
    Bond { amount } -> {
      expect amount >= min_amount
      (Settlement { ..s, bond: s.bond + amount }, In(amount))
    }
    Unbond -> {
      expect list.has(env.signers, s.params.sequencer)
      expect s.tip.number == s.finalized.tip.number && s.bond > 0
      (
        Settlement { ..s, bond: 0 },
        Out { key_hash: s.params.sequencer, amount: s.bond },
      )
    }
  }
}
