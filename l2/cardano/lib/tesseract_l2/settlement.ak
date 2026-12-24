//// The settlement record and its actions, as `l2/src/settlement.rs`.
//// Anything not allowed fails.

use aiken/builtin.{
  append_bytearray, cons_bytearray, index_bytearray, length_of_bytearray,
  sha2_256, slice_bytearray, verify_ed25519_signature,
}
use aiken/collection/list
use tesseract_l2/hash.{h1, prefix, u64}
use tesseract_l2/key.{sig_len}
use tesseract_l2/merkle.{depth_for, empty_leaf, fold, root_of}
use tesseract_l2/state.{
  Context, Inbox, Invalid, State, Valid, Witness, decode, half_tree, inbox_leaf,
  min_amount, signature_ok, state_root, step, tree_depth, withdrawal_leaf,
} as l2

pub const inbox_batch: Int = 64

pub const max_pending: Int = 8

pub const max_validity_ms: Int = 3600000

const step_prefix: ByteArray = prefix("tesseract/l2/step")

const return_prefix: ByteArray = prefix("tesseract/l2/return")

pub const claimed_leaf: ByteArray = sha2_256(prefix("tesseract/l2/claimed"))

/// Root of an empty tree of depth 20.
pub const empty_root: ByteArray =
  #"8cc7e437f3cc69a464c95485ca117570a993fe572781d3d2f68f733d1d6dccc7"

pub type Params {
  sequencer: ByteArray,
  attestors: List<ByteArray>,
  quorum: Int,
  window: Int,
  response: Int,
  stale: Int,
}

pub type Challenge {
  step: Int,
  deadline: Int,
}

pub type Batch {
  number: Int,
  pre_root: ByteArray,
  post_root: ByteArray,
  steps_root: ByteArray,
  steps: Int,
  wd_root: ByteArray,
  to_midnight: Int,
  inbox_done: Int,
  inbox_len: Int,
  inbox_root: ByteArray,
  committed_at: Int,
  challenges: List<Challenge>,
}

pub type Settlement {
  params: Params,
  inbox_len: Int,
  inbox_root: ByteArray,
  claimed_root: ByteArray,
  returns: Int,
  returned: Int,
  progress_at: Int,
  finalized: Batch,
  pending: List<Batch>,
}

pub type StepOpening {
  entry: ByteArray,
  path: List<ByteArray>,
  prev_entry: ByteArray,
  prev_path: List<ByteArray>,
  pre: State,
}

pub type Action {
  Deposit { key: ByteArray, amount: Int, path: List<ByteArray> }
  Force { msg: ByteArray, path: List<ByteArray> }
  Commit { entries: List<ByteArray>, post: State }
  Demand { batch: Int, step: Int }
  Answer {
    batch: Int,
    step: Int,
    open: StepOpening,
    witness: Witness,
    sig: ByteArray,
  }
  Fraud { batch: Int, step: Int, open: StepOpening, witness: Witness }
  Timeout { batch: Int, step: Int }
  Finalize
  Claim {
    index: Int,
    dest: ByteArray,
    amount: Int,
    path: List<ByteArray>,
    claimed_path: List<ByteArray>,
  }
  Return {
    key: ByteArray,
    amount: Int,
    path: List<ByteArray>,
    sigs: List<ByteArray>,
  }
}

/// What the transaction around the action shows.
pub type Env {
  rollup: ByteArray,
  from: Int,
  to: Int,
  signers: List<ByteArray>,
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
  let root = state_root(
    State {
      accounts_root: empty_root,
      account_count: 0,
      wd_root: empty_root,
      wd_count: 0,
      inbox_count: 0,
      to_midnight: 0,
    },
  )
  Settlement {
    params,
    inbox_len: 0,
    inbox_root: empty_root,
    claimed_root: empty_root,
    returns: 0,
    returned: 0,
    progress_at: now,
    finalized: Batch {
      number: 0,
      pre_root: root,
      post_root: root,
      steps_root: empty_leaf,
      steps: 0,
      wd_root: empty_root,
      to_midnight: 0,
      inbox_done: 0,
      inbox_len: 0,
      inbox_root: empty_root,
      committed_at: now,
      challenges: [],
    },
    pending: [],
  }
}

fn replace(
  root: ByteArray,
  index: Int,
  path: List<ByteArray>,
  leaf: ByteArray,
) -> ByteArray {
  expect fold(empty_leaf, index, path, tree_depth) == root
  fold(leaf, index, path, tree_depth)
}

fn push_inbox(
  s: Settlement,
  msg: ByteArray,
  path: List<ByteArray>,
) -> Settlement {
  expect s.inbox_len < half_tree
  Settlement {
    ..s,
    inbox_len: s.inbox_len + 1,
    inbox_root: replace(s.inbox_root, s.inbox_len, path, inbox_leaf(msg)),
  }
}

/// Split the pending batches at `number`: the ones before it, and it.
fn find(pending: List<Batch>, number: Int) -> (List<Batch>, Batch) {
  expect [b, ..rest] = pending
  if b.number == number {
    ([], b)
  } else {
    let (before, found) = find(rest, number)
    ([b, ..before], found)
  }
}

/// Rewrite the pending batch `number` in place.
fn update(
  pending: List<Batch>,
  number: Int,
  with: fn(Batch) -> Batch,
) -> List<Batch> {
  expect [b, ..rest] = pending
  if b.number == number {
    [with(b), ..rest]
  } else {
    [b, ..update(rest, number, with)]
  }
}

/// What the record fixes for a batch.
pub fn context(b: Batch, rollup: ByteArray) -> Context {
  Context {
    rollup,
    batch: b.number,
    inbox_root: b.inbox_root,
    inbox_len: b.inbox_len,
  }
}

fn entry_leaf(entry: ByteArray) -> ByteArray {
  h1(step_prefix, entry)
}

fn entry_root(entry: ByteArray) -> ByteArray {
  slice_bytearray(0, 32, entry)
}

fn entry_record(entry: ByteArray) -> ByteArray {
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

fn last(xs: List<Batch>, default: Batch) -> Batch {
  when xs is {
    [] -> default
    [x, ..rest] -> last(rest, x)
  }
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

/// How many attestors signed. There is one signature per attestor, in order,
/// empty if there is none; one that is there must verify.
fn attested(
  attestors: List<ByteArray>,
  digest: ByteArray,
  sigs: List<ByteArray>,
) -> Int {
  when attestors is {
    [] -> {
      expect sigs == []
      0
    }
    [key, ..others] -> {
      expect [sig, ..rest] = sigs
      let n = attested(others, digest, rest)
      if sig == "" {
        n
      } else {
        expect verify_ed25519_signature(key, digest, sig)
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
      expect len > 1 + sig_len && len <= 47 + sig_len
      expect index_bytearray(msg, 0) == 1
      (push_inbox(s, msg, path), Still)
    }
    Commit { entries, post } -> {
      expect short(env)
      expect
        list.has(env.signers, s.params.sequencer) || env.from >= s.progress_at + s.params.stale
      expect list.length(s.pending) < max_pending
      let tip = last(s.pending, s.finalized)
      let post_root = state_root(post)
      expect entry_root(last_entry(entries)) == post_root
      expect post.inbox_count <= s.inbox_len
      expect
        post.inbox_count >= min(tip.inbox_len, tip.inbox_done + inbox_batch)
      let leaves = list.map(
        entries,
        fn(e) {
          expect length_of_bytearray(e) > 32
          entry_leaf(e)
        },
      )
      let batch = Batch {
        number: tip.number + 1,
        pre_root: tip.post_root,
        post_root,
        steps_root: root_of(leaves),
        steps: list.length(entries),
        wd_root: post.wd_root,
        to_midnight: post.to_midnight,
        inbox_done: post.inbox_count,
        inbox_len: s.inbox_len,
        inbox_root: s.inbox_root,
        committed_at: env.to,
        challenges: [],
      }
      (Settlement { ..s, pending: list.concat(s.pending, [batch]) }, Still)
    }
    Demand { batch, step } -> {
      expect short(env)
      let pending = update(
        s.pending,
        batch,
        fn(b) {
          expect step >= 0 && step < b.steps
          expect env.to <= b.committed_at + s.params.window
          expect list.all(b.challenges, fn(c) { c.step != step })
          let c = Challenge { step, deadline: env.to + s.params.response }
          Batch { ..b, challenges: [c, ..b.challenges] }
        },
      )
      (Settlement { ..s, pending }, Still)
    }
    Answer { batch, step, open, witness, sig } -> {
      let pending = update(
        s.pending,
        batch,
        fn(b) {
          expect opens(b, step, open)
          let record = entry_record(open.entry)
          expect
            when decode(record) is {
              // Nothing to sign: the inbox is Cardano's own record.
              Inbox -> True
              r ->
                signature_ok(
                  open.pre,
                  context(b, env.rollup),
                  r,
                  record,
                  witness,
                  sig,
                )
            }
          Batch { ..b, challenges: settle(b.challenges, step, env.to) }
        },
      )
      (Settlement { ..s, pending }, Still)
    }
    Fraud { batch, step: i, open, witness } -> {
      let (before, b) = find(s.pending, batch)
      expect opens(b, i, open)
      let claimed = entry_root(open.entry)
      let ctx = context(b, env.rollup)
      expect
        when step(open.pre, ctx, entry_record(open.entry), witness) is {
          Valid(p) -> state_root(p) != claimed
          Invalid -> True
        }
      (Settlement { ..s, pending: before }, Still)
    }
    Timeout { batch, step } -> {
      let (before, b) = find(s.pending, batch)
      expect
        list.any(
          b.challenges,
          fn(c) { c.step == step && c.deadline != 0 && env.from > c.deadline },
        )
      (Settlement { ..s, pending: before }, Still)
    }
    Finalize -> {
      expect [b, ..rest] = s.pending
      expect env.from > b.committed_at + s.params.window
      expect list.all(b.challenges, fn(c) { c.deadline == 0 })
      (
        Settlement {
          ..s,
          progress_at: env.from,
          finalized: Batch { ..b, challenges: [] },
          pending: rest,
        },
        Still,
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
            claimed_leaf,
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
      let digest = h1(
        return_prefix,
        append_bytearray(env.rollup, append_bytearray(u64(s.returns), payload)),
      )
      expect attested(s.params.attestors, digest, sigs) >= s.params.quorum
      (
        Settlement {
          ..push_inbox(s, cons_bytearray(0, payload), path),
          returns: s.returns + 1,
          returned,
        },
        Still,
      )
    }
  }
}

/// Mark the open challenge of `step` answered.
fn settle(challenges: List<Challenge>, step: Int, now: Int) -> List<Challenge> {
  expect [c, ..rest] = challenges
  if c.step == step {
    expect c.deadline != 0 && now <= c.deadline
    [Challenge { step, deadline: 0 }, ..rest]
  } else {
    [c, ..settle(rest, step, now)]
  }
}
