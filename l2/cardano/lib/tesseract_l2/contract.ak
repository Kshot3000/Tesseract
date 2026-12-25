//// The rules of the rollup's one UTxO: it holds the locked lovelace, the settlement token
//// and the settlement record. The token's policy is this script, minted once,
//// so its hash names the rollup in every signature.

use aiken/collection/dict
use aiken/collection/list
use aiken/interval.{Finite, Interval}
use cardano/address.{Address, Script}
use cardano/assets.{PolicyId, Value}
use cardano/transaction.{
  InlineDatum, Input, Output, OutputReference, Transaction, ValidityRange,
}
use tesseract_l2/mldsa.{Half}
use tesseract_l2/settlement.{
  Action, Env, In, Out, Settlement, Still, apply, genesis, notice_token,
}

pub const token_name: ByteArray = "tesseract-l2"

fn bounds(range: ValidityRange) -> (Int, Int) {
  let Interval { lower_bound, upper_bound } = range
  expect Finite(from) = lower_bound.bound_type
  expect Finite(to) = upper_bound.bound_type
  (from, to)
}

/// The one output that goes back to the script.
fn continuing(outputs: List<Output>, at: Address) -> Output {
  expect [out] = list.filter(outputs, fn(o) { o.address == at })
  expect out.reference_script == None
  out
}

/// A payment to a plain key address, tagged with the spent UTxO so that one
/// output cannot pay two debts.
fn pays(
  outputs: List<Output>,
  key_hash: ByteArray,
  amount: Int,
  own_ref: OutputReference,
) -> Bool {
  let at = address.from_verification_key(key_hash)
  let tag: Data = own_ref
  list.any(
    outputs,
    fn(o) {
      o.address == at && o.datum == InlineDatum(tag) && assets.lovelace_of(
        o.value,
      ) >= amount
    },
  )
}

/// Mint the settlement token: once, since it spends `seed`, together with a
/// genesis record at the script's own address.
pub fn mint(seed: OutputReference, policy: PolicyId, self: Transaction) -> Bool {
  expect list.any(self.inputs, fn(i) { i.output_reference == seed })
  expect
    assets.tokens(self.mint, policy) == assets.tokens(
      assets.from_asset(policy, token_name, 1),
      policy,
    )
  let out = continuing(self.outputs, address.from_script(policy))
  expect
    assets.without_lovelace(out.value) == assets.from_asset(
      policy,
      token_name,
      1,
    )
  expect InlineDatum(d) = out.datum
  expect s: Settlement = d
  let (from, to) = bounds(self.validity_range)
  // The clock starts at a time the chain has seen.
  expect to - from <= settlement.max_validity_ms
  s == genesis(s.params, to)
}

/// Mint a notice of `hash`: one token, named by it and by a time not before
/// now. So whoever shows the token later proves when it was given, and it can
/// lie anywhere meanwhile. Whoever holds it may burn it.
pub fn notice(hash: ByteArray, policy: PolicyId, self: Transaction) -> Bool {
  expect [Pair(name, quantity)] = dict.to_pairs(
    assets.tokens(self.mint, policy),
  )
  expect Finite(to) = self.validity_range.upper_bound.bound_type
  quantity < 0 || name == notice_token(to, hash)
}

/// Mint the token of half a signature check. The second half has to show the
/// first one's. Whoever holds a token may burn it.
pub fn signature(half: Data, policy: PolicyId, self: Transaction) -> Bool {
  let tokens = dict.to_pairs(assets.tokens(self.mint, policy))
  if list.all(tokens, fn(token) { token.2nd < 0 }) {
    True
  } else {
    expect half: Half = half
    expect [Pair(name, _)] = tokens
    let (earned, needed) = mldsa.check(half)
    name == earned && when needed is {
      None -> True
      Some(first) ->
        list.any(
          self.reference_inputs,
          fn(i) { assets.quantity_of(i.output.value, policy, first) > 0 },
        )
    }
  }
}

/// Spend and recreate the settlement UTxO.
pub fn spend(
  notices: PolicyId,
  signatures: PolicyId,
  datum: Option<Data>,
  redeemer: Data,
  own_ref: OutputReference,
  self: Transaction,
) -> Bool {
  expect Some(d) = datum
  expect s: Settlement = d
  expect action: Action = redeemer
  expect Some(Input { output: own, .. }) = transaction.find_input(
    self.inputs,
    own_ref,
  )
  expect Script(policy) = own.address.payment_credential
  // Without the token this is not the rollup, only something sent to its
  // address.
  expect assets.quantity_of(own.value, policy, token_name) == 1
  let (from, to) = bounds(self.validity_range)
  let env = Env {
    rollup: policy,
    from,
    to,
    signers: self.extra_signatories,
    // What a name says tells which of the two made it.
    shown: list.flat_map(
      self.reference_inputs,
      fn(i) {
        let names = fn(policy) {
          dict.keys(assets.tokens(i.output.value, policy))
        }
        list.concat(names(notices), names(signatures))
      },
    ),
  }
  let (next, funds) = apply(s, env, action)
  let out = continuing(self.outputs, own.address)
  let next: Data = next
  expect out.datum == InlineDatum(next)
  when funds is {
    Still -> out.value == own.value
    In(x) -> out.value == plus(own.value, x)
    Out { key_hash, amount } -> and {
        out.value == plus(own.value, -amount),
        pays(self.outputs, key_hash, amount, own_ref),
      }
  }
}

fn plus(v: Value, lovelace: Int) -> Value {
  assets.add(v, assets.ada_policy_id, assets.ada_asset_name, lovelace)
}
