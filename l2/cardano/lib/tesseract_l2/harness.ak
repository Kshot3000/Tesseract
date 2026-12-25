//// Runs a generated case through the contract inside a whole transaction, so
//// its cost is the script's and not one function's.

use aiken/builtin
use aiken/collection/list
use aiken/interval
use cardano/address
use cardano/assets.{Value}
use cardano/transaction.{
  InlineDatum, Input, Output, OutputReference, Transaction, placeholder,
}
use tesseract_l2/contract
use tesseract_l2/key
use tesseract_l2/merkle.{empty_leaf, fold}
use tesseract_l2/mldsa.{First, Half}
use tesseract_l2/settlement.{
  Fraud, Funds, In, Out, Settlement, Still, genesis, notice_token,
}
use tesseract_l2/state.{Invalid, step}
use tesseract_l2/vectors.{Case, Proof}

const locked: Int = 500000000

const seed =
  OutputReference {
    transaction_id: #"0000000000000000000000000000000000000000000000000000000000000001",
    output_index: 0,
  }

const own_ref =
  OutputReference {
    transaction_id: #"0000000000000000000000000000000000000000000000000000000000000002",
    output_index: 1,
  }

/// The policies of notices and signatures, which the contract is told when it
/// is made.
const notices: ByteArray =
  #"b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1"

const signatures: ByteArray =
  #"b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2"

fn holding(policy: ByteArray, lovelace: Int) -> Value {
  assets.from_asset(policy, contract.token_name, 1)
    |> assets.add(assets.ada_policy_id, assets.ada_asset_name, lovelace)
}

fn output(at, value, datum) -> Output {
  Output { address: at, value, datum, reference_script: None }
}

/// An output with this token in it, at some address.
fn shown(policy: ByteArray, name: ByteArray) -> Input {
  Input {
    output_reference: seed,
    output: output(
      address.from_verification_key(""),
      assets.from_asset(policy, name, 1)
        |> assets.merge(assets.from_lovelace(2000000)),
      transaction.NoDatum,
    ),
  }
}

/// The transaction an honest author builds for `case`: `after` and `funds`
/// are what it claims.
fn build(case: Case, after: Data, funds: Funds) -> Transaction {
  let at = address.from_script(case.env.rollup)
  let back = fn(delta) {
    output(at, holding(case.env.rollup, locked + delta), InlineDatum(after))
  }
  let tag: Data = own_ref
  let outputs = when funds is {
    Still -> [back(0)]
    In(x) -> [back(x)]
    Out { key_hash, amount } ->
      [
        back(-amount),
        output(
          address.from_verification_key(key_hash),
          assets.from_lovelace(amount),
          InlineDatum(tag),
        ),
      ]
  }
  Transaction {
    ..placeholder,
    inputs: [
      Input {
        output_reference: own_ref,
        output: output(
          at,
          holding(case.env.rollup, locked),
          InlineDatum(case.before),
        ),
      },
    ],
    // The contract looks for a name with either policy.
    reference_inputs: list.map(
      case.env.shown,
      fn(name) { shown(token_policy(case), name) },
    ),
    outputs,
    validity_range: interval.between(case.env.from, case.env.to),
    extra_signatories: case.env.signers,
  }
}

/// Who makes the tokens this action asks for.
fn token_policy(case: Case) -> ByteArray {
  let tag = builtin.fst_pair(builtin.un_constr_data(case.action))
  if tag == 1 || tag == 4 {
    signatures
  } else {
    notices
  }
}

fn run(case: Case, tx: Transaction) -> Bool {
  contract.spend(
    notices,
    signatures,
    Some(case.before),
    case.action,
    own_ref,
    tx,
  )
}

pub fn accepts(case: Case) -> Bool {
  expect Some((after, funds)) = case.after
  run(case, build(case, after, funds))
}

/// The action itself is refused: the record is left as it was, which no
/// action does, so only `apply` failing can end this test the right way.
/// `apply` is called alone to make sure of that.
pub fn refuses(case: Case) -> Bool {
  expect None = case.after
  expect s: Settlement = case.before
  expect a: settlement.Action = case.action
  let (next, _) = settlement.apply(s, case.env, a)
  next == next
}

/// The record this fraud proof is about is not allowed, whatever root it
/// claims.
pub fn is_invalid(case: Case) -> Bool {
  expect Fraud { batch, open, witnesses, .. }: settlement.Action = case.action
  let records = builtin.slice_bytearray(
    32,
    builtin.length_of_bytearray(open.entry) - 32,
    open.entry,
  )
  step(
    open.pre,
    settlement.context(batch.batch, case.env.rollup),
    records,
    witnesses,
  ) == Invalid
}

// ---------------------------------------------------------------------------
// What the validator checks around the action.

fn claim_with(change: fn(Transaction) -> Transaction) -> Bool {
  let case = vectors.claim()
  expect Some((after, funds)) = case.after
  run(case, change(build(case, after, funds)))
}

fn deposit_with(change: fn(Transaction) -> Transaction) -> Bool {
  let case = vectors.deposit()
  expect Some((after, funds)) = case.after
  run(case, change(build(case, after, funds)))
}

test claim_as_built() {
  claim_with(fn(tx) { tx })
}

test claim_without_payment() {
  !claim_with(
    fn(tx) {
      expect [back, _] = tx.outputs
      Transaction { ..tx, outputs: [back] }
    },
  )
}

test claim_with_untagged_payment() {
  !claim_with(
    fn(tx) {
      expect [back, pay] = tx.outputs
      Transaction {
        ..tx,
        outputs: [back, Output { ..pay, datum: transaction.NoDatum }],
      }
    },
  )
}

test claim_short_payment() {
  !claim_with(
    fn(tx) {
      expect [back, pay] = tx.outputs
      let less = assets.lovelace_of(pay.value) - 1
      Transaction {
        ..tx,
        outputs: [back, Output { ..pay, value: assets.from_lovelace(less) }],
      }
    },
  )
}

test claim_to_own_staking_key() {
  !claim_with(
    fn(tx) {
      expect [back, pay] = tx.outputs
      let at = address.with_delegation_key(
        pay.address,
        #"00000000000000000000000000000000000000000000000000000000",
      )
      Transaction { ..tx, outputs: [back, Output { ..pay, address: at }] }
    },
  )
}

test claim_taking_one_more() {
  !claim_with(
    fn(tx) {
      expect [back, pay] = tx.outputs
      Transaction {
        ..tx,
        outputs: [
          Output {
            ..back,
            value: assets.add(
              back.value,
              assets.ada_policy_id,
              assets.ada_asset_name,
              -1,
            ),
          },
          pay,
        ],
      }
    },
  )
}

test deposit_without_the_money() {
  !deposit_with(
    fn(tx) {
      expect [Input { output: own, .. }] = tx.inputs
      expect [back] = tx.outputs
      Transaction { ..tx, outputs: [Output { ..back, value: own.value }] }
    },
  )
}

test deposit_with_wrong_record() fail {
  deposit_with(
    fn(tx) {
      expect [back] = tx.outputs
      Transaction {
        ..tx,
        outputs: [
          Output { ..back, datum: InlineDatum(vectors.deposit().before) },
        ],
      }
    },
  )
}

test deposit_splitting_the_rollup() fail {
  deposit_with(
    fn(tx) {
      expect [back] = tx.outputs
      Transaction { ..tx, outputs: [back, back] }
    },
  )
}

test deposit_moving_the_rollup() fail {
  deposit_with(
    fn(tx) {
      expect [back] = tx.outputs
      let at = address.from_script(
        #"00000000000000000000000000000000000000000000000000000000",
      )
      Transaction { ..tx, outputs: [Output { ..back, address: at }] }
    },
  )
}

test deposit_without_the_token() fail {
  deposit_with(
    fn(tx) {
      expect [input] = tx.inputs
      let poor = Output { ..input.output, value: assets.from_lovelace(locked) }
      Transaction { ..tx, inputs: [Input { ..input, output: poor }] }
    },
  )
}

test deposit_open_ended() fail {
  deposit_with(
    fn(tx) { Transaction { ..tx, validity_range: interval.after(0) } },
  )
}

// ---------------------------------------------------------------------------
// Minting: once, with the token and a genesis record at the script.

const policy = #"a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1"

fn mint_with(change: fn(Transaction) -> Transaction) -> Bool {
  expect s: Settlement = vectors.deposit().before
  let start: Data = genesis(s.params, 2000)
  let tx = Transaction {
    ..placeholder,
    inputs: [
      Input {
        output_reference: seed,
        output: output(
          address.from_verification_key(policy),
          assets.from_lovelace(5000000),
          transaction.NoDatum,
        ),
      },
    ],
    outputs: [
      output(
        address.from_script(policy),
        holding(policy, 4000000),
        InlineDatum(start),
      ),
    ],
    mint: assets.from_asset(policy, contract.token_name, 1),
    validity_range: interval.between(1000, 2000),
  }
  contract.mint(seed, policy, change(tx))
}

test mint_once() {
  mint_with(fn(tx) { tx })
}

test mint_without_the_seed() fail {
  mint_with(
    fn(tx) {
      expect [i] = tx.inputs
      Transaction { ..tx, inputs: [Input { ..i, output_reference: own_ref }] }
    },
  )
}

test mint_two() fail {
  mint_with(
    fn(tx) {
      Transaction {
        ..tx,
        mint: assets.from_asset(policy, contract.token_name, 2),
      }
    },
  )
}

test mint_with_a_head_start() {
  // A record that is not the genesis one: here, funds already claimed.
  !mint_with(
    fn(tx) {
      expect [out] = tx.outputs
      expect InlineDatum(d) = out.datum
      expect s: Settlement = d
      let bad: Data = Settlement { ..s, claimed_root: #"00" }
      Transaction { ..tx, outputs: [Output { ..out, datum: InlineDatum(bad) }] }
    },
  )
}

fn mint_params(change: fn(settlement.Params) -> settlement.Params) -> Bool {
  mint_with(
    fn(tx) {
      expect [out] = tx.outputs
      expect InlineDatum(d) = out.datum
      expect s: Settlement = d
      let other: Data = Settlement { ..s, params: change(s.params) }
      Transaction {
        ..tx,
        outputs: [Output { ..out, datum: InlineDatum(other) }],
      }
    },
  )
}

test mint_three_of_three() {
  mint_params(fn(p) { settlement.Params { ..p, quorum: 3 } })
}

test mint_one_attestor_enough() fail {
  mint_params(fn(p) { settlement.Params { ..p, quorum: 1 } })
}

test mint_small_bond() fail {
  mint_params(fn(p) { settlement.Params { ..p, bond: 3999999 } })
}

test mint_small_demand() fail {
  mint_params(fn(p) { settlement.Params { ..p, demand: 1999999 } })
}

test mint_smallest_bond_and_demand() {
  mint_params(
    fn(p) { settlement.Params { ..p, bond: 4000000, demand: 2000000 } },
  )
}

test mint_no_notice_period() fail {
  mint_params(fn(p) { settlement.Params { ..p, notice: 0 } })
}

test mint_notice_as_long_as_the_window() fail {
  mint_params(fn(p) { settlement.Params { ..p, notice: p.window } })
}

test mint_longest_notice() {
  mint_params(fn(p) { settlement.Params { ..p, notice: p.window - 1 } })
}

test mint_same_attestor_twice() fail {
  mint_params(
    fn(p) {
      expect [a, b, _] = p.attestors
      settlement.Params { ..p, attestors: [a, b, a] }
    },
  )
}

test mint_two_attestors() fail {
  mint_params(
    fn(p) {
      expect [a, b, _] = p.attestors
      settlement.Params { ..p, attestors: [a, b] }
    },
  )
}

test return_moves_no_funds() {
  let case = vectors.return()
  expect Some((after, _)) = case.after
  run(case, build(case, after, Still)) && !run(
    case,
    build(case, after, In(3000000)),
  )
}

test mint_keeping_the_token() fail {
  mint_with(
    fn(tx) {
      expect [out] = tx.outputs
      Transaction {
        ..tx,
        outputs: [Output { ..out, value: assets.from_lovelace(4000000) }],
      }
    },
  )
}

// ---------------------------------------------------------------------------
// Notices.

fn noticed_with(change: fn(Transaction) -> Transaction) -> Bool {
  let case = vectors.fraud_more_bond_left()
  expect Some((after, funds)) = case.after
  run(case, change(build(case, after, funds)))
}

test notice_as_built() {
  noticed_with(fn(tx) { tx })
}

test notice_of_another_policy() fail {
  let case = vectors.fraud_more_bond_left()
  expect [name] = case.env.shown
  noticed_with(
    fn(tx) {
      Transaction { ..tx, reference_inputs: [shown(case.env.rollup, name)] }
    },
  )
}

const now: Int = 1800000000000

const said: ByteArray = #"77"

fn notice_with(change: fn(Transaction) -> Transaction) -> Bool {
  let tx = Transaction {
    ..placeholder,
    mint: assets.from_asset(notices, notice_token(now, said), 1),
    validity_range: interval.before(now),
  }
  contract.notice(said, notices, change(tx))
}

test mint_notice() {
  notice_with(fn(tx) { tx })
}

test mint_notice_backdated() {
  !notice_with(
    fn(tx) { Transaction { ..tx, validity_range: interval.before(now + 1) } },
  )
}

test mint_notice_without_end() fail {
  notice_with(
    fn(tx) { Transaction { ..tx, validity_range: interval.after(now) } },
  )
}

test mint_notice_of_something_else() {
  !notice_with(
    fn(tx) {
      Transaction {
        ..tx,
        mint: assets.from_asset(notices, notice_token(now, "other"), 1),
      }
    },
  )
}

test mint_two_notices() fail {
  notice_with(
    fn(tx) {
      Transaction {
        ..tx,
        mint: assets.add(tx.mint, notices, notice_token(now, "other"), 1),
      }
    },
  )
}

test burn_notice() {
  notice_with(
    fn(tx) {
      Transaction {
        ..tx,
        mint: assets.from_asset(notices, notice_token(5, "old"), -1),
      }
    },
  )
}

// ---------------------------------------------------------------------------
// Signatures.

test answer_with_a_token_of_another_policy() fail {
  let case = vectors.answer()
  expect Some((after, funds)) = case.after
  expect [name] = case.env.shown
  let tx = build(case, after, funds)
  run(case, Transaction { ..tx, reference_inputs: [shown(policy, name)] })
}

fn proof(i: Int) -> Proof {
  expect Some(p) = list.at(vectors.proofs(), i)
  p
}

/// Mint the token `name` for `half` of a check, showing the token `other`.
fn signs(half: Data, other: ByteArray, name: ByteArray) -> Bool {
  contract.signature(
    half,
    signatures,
    Transaction {
      ..placeholder,
      reference_inputs: [shown(signatures, other)],
      mint: assets.from_asset(signatures, name, 1),
    },
  )
}

fn first(i: Int) -> Bool {
  let p = proof(i)
  signs(p.first, "", p.half)
}

fn second(i: Int) -> Bool {
  let p = proof(i)
  signs(p.second, p.half, p.fact)
}

test signature_first_0() {
  first(0)
}

test signature_second_0() {
  second(0)
}

test signature_first_1() {
  first(1)
}

test signature_second_1() {
  second(1)
}

test signature_first_2() {
  first(2)
}

test signature_second_2() {
  second(2)
}

test signature_first_3() {
  first(3)
}

test signature_second_3() {
  second(3)
}

test signature_half_missing() fail {
  let p = proof(0)
  signs(p.second, proof(1).half, p.fact)
}

test signature_half_of_another_policy() fail {
  let p = proof(0)
  contract.signature(
    p.second,
    signatures,
    Transaction {
      ..placeholder,
      reference_inputs: [shown(notices, p.half)],
      mint: assets.from_asset(signatures, p.fact, 1),
    },
  )
}

test signature_first_for_the_whole() fail {
  let p = proof(0)
  signs(p.first, p.half, p.fact)
}

/// It sorts after every other name.
const max_name: ByteArray =
  #"ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"

test signature_with_another_token() fail {
  let p = proof(0)
  contract.signature(
    p.first,
    signatures,
    Transaction {
      ..placeholder,
      mint: assets.from_asset(signatures, p.half, 1)
        |> assets.add(signatures, max_name, 1),
    },
  )
}

test signature_burned() {
  contract.signature(
    0,
    signatures,
    Transaction {
      ..placeholder,
      mint: assets.from_asset(signatures, "old", -1)
        |> assets.add(signatures, "older", -2),
    },
  )
}

test signature_burned_and_minted() fail {
  contract.signature(
    0,
    signatures,
    Transaction {
      ..placeholder,
      mint: assets.from_asset(signatures, "old", -1)
        |> assets.add(signatures, "new", 1),
    },
  )
}

/// `b` with one bit of byte `at` turned.
fn bend(b: ByteArray, at: Int) -> ByteArray {
  let x = builtin.index_bytearray(b, at)
  let x = if x % 2 == 0 {
    x + 1
  } else {
    x - 1
  }
  builtin.slice_bytearray(0, at, b)
    |> builtin.append_bytearray(builtin.cons_bytearray(x, ""))
    |> builtin.append_bytearray(builtin.slice_bytearray(at + 1, 9999, b))
}

/// `half` with its field number `field` changed.
fn changed(half: Data, field: Int, change: fn(ByteArray) -> ByteArray) -> Data {
  let Pair(tag, fields) = builtin.un_constr_data(half)
  let fields = list.indexed_map(
    fields,
    fn(i, f) {
      if i == field {
        builtin.b_data(change(builtin.un_b_data(f)))
      } else {
        f
      }
    },
  )
  builtin.constr_data(tag, fields)
}

fn bent(half: Data, field: Int, at: Int) -> Data {
  changed(half, field, fn(b) { bend(b, at) })
}

/// The first half of a signature whose `z` has `u`, which stands for
/// 2^17 - u, in the first or the last of its 1,024 places.
fn with_z(u: Int, last: Bool) -> Bool {
  expect half: Half = proof(0).first
  expect First { side, tail, c } = half
  let part = fn(at, size) { builtin.slice_bytearray(at, size, tail) }
  let number = fn(n) { builtin.integer_to_bytearray(False, 3, n) }
  let old = fn(at) { builtin.bytearray_to_integer(False, part(at, 3)) }
  let tail = if last {
    part(0, 2301)
      |> builtin.append_bytearray(number(old(2301) % 64 + u * 64))
      |> builtin.append_bytearray(part(2304, 84))
  } else {
    number(old(0) / 262144 * 262144 + u)
      |> builtin.append_bytearray(part(3, 2385))
  }
  mldsa.check(First { side, tail, c }).2nd == None
}

test z_as_large_as_allowed() {
  with_z(79, False) && with_z(79, True)
}

test z_as_small_as_allowed() {
  with_z(262065, False) && with_z(262065, True)
}

test z_too_large_first() fail {
  with_z(78, False)
}

test z_too_large_last() fail {
  with_z(78, True)
}

test z_too_small_first() fail {
  with_z(262066, False)
}

test z_too_small_last() fail {
  with_z(262066, True)
}

/// The first half with these hints: their places, then how many are in the
/// first row and in both.
fn with_hints(places: ByteArray, first: Int, both: Int) -> Bool {
  expect half: Half = proof(0).first
  expect First { side, tail, c } = half
  let tail = builtin.slice_bytearray(0, 2304, tail)
    |> builtin.append_bytearray(places)
    |> builtin.append_bytearray(
        builtin.replicate_byte(80 - builtin.length_of_bytearray(places), 0),
      )
    |> builtin.append_bytearray(
        builtin.cons_bytearray(first, builtin.cons_bytearray(both, #"5050")),
      )
  mldsa.check(First { side, tail, c }).2nd == None
}

test hints_in_order() {
  with_hints(#"0001ff000203", 3, 6)
}

test hints_none() {
  with_hints("", 0, 0)
}

test hints_eighty() {
  with_hints("", 0, 1) && with_hints(
    #"000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f",
    80,
    80,
  )
}

test hints_twice_the_same() fail {
  with_hints(#"0505", 2, 2)
}

test hints_twice_the_first_place() fail {
  with_hints(#"0000", 2, 2)
}

test hints_out_of_order() fail {
  with_hints(#"0703", 2, 2)
}

test hints_counted_down() fail {
  with_hints(#"0102", 2, 1)
}

test hints_too_many() fail {
  with_hints(
    #"000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f",
    80,
    81,
  )
}

/// Check the second half with field `field` longer by a zero byte, before
/// or after, whatever token it earns.
fn second_longer(field: Int, before: Bool) -> Bool {
  let half = changed(
    proof(0).second,
    field,
    fn(b) {
      if before {
        builtin.cons_bytearray(0, b)
      } else {
        builtin.append_bytearray(b, #"00")
      }
    },
  )
  expect half: Half = half
  mldsa.check(half).2nd != None
}

test signature_second_tr_longer() fail {
  second_longer(2, False)
}

test signature_second_tr_longer_in_front() fail {
  second_longer(2, True)
}

test signature_second_low_longer() fail {
  second_longer(4, False)
}

test signature_second_low_longer_in_front() fail {
  second_longer(4, True)
}

test signature_second_digest_longer() fail {
  second_longer(5, True)
}

test signature_second_runs_longer() fail {
  second_longer(6, False)
}

/// Both bends undone, so what refuses the others is the bend.
test signature_bent_and_back() {
  let p = proof(0)
  signs(bent(bent(p.first, 0, 5), 0, 5), "", p.half) && signs(
    bent(bent(p.second, 6, 900), 6, 900),
    p.half,
    p.fact,
  )
}

test signature_first_bent_matrix() fail {
  let p = proof(0)
  signs(bent(p.first, 0, 5), "", p.half)
}

test signature_first_bent_t1() fail {
  let p = proof(0)
  signs(bent(p.first, 0, 6200), "", p.half)
}

test signature_first_bent_z() fail {
  let p = proof(0)
  signs(bent(p.first, 1, 40), "", p.half)
}

test signature_first_bent_hint() fail {
  let p = proof(0)
  signs(bent(p.first, 1, 2304), "", p.half)
}

test signature_first_bent_challenge() fail {
  let p = proof(0)
  signs(bent(p.first, 2, 9), "", p.half)
}

test signature_second_bent_matrix() fail {
  let p = proof(0)
  signs(bent(p.second, 0, 5), p.half, p.fact)
}

test signature_second_bent_t1() fail {
  let p = proof(0)
  signs(bent(p.second, 0, 6200), p.half, p.fact)
}

test signature_second_bent_z() fail {
  let p = proof(0)
  signs(bent(p.second, 1, 40), p.half, p.fact)
}

test signature_second_bent_hint() fail {
  let p = proof(0)
  signs(bent(p.second, 1, 2304), p.half, p.fact)
}

test signature_second_bent_tr() fail {
  let p = proof(0)
  signs(bent(p.second, 2, 0), p.half, p.fact)
}

test signature_second_bent_other() fail {
  let p = proof(0)
  signs(bent(p.second, 3, 3), p.half, p.fact)
}

test signature_second_bent_low() fail {
  let p = proof(0)
  signs(bent(p.second, 4, 300), p.half, p.fact)
}

test signature_second_bent_digest() fail {
  let p = proof(0)
  signs(bent(p.second, 5, 31), p.half, p.fact)
}

test signature_second_bent_mu() fail {
  let p = proof(0)
  signs(bent(p.second, 6, 150), p.half, p.fact)
}

test signature_second_bent_run() fail {
  let p = proof(0)
  signs(bent(p.second, 6, 900), p.half, p.fact)
}

test signature_second_bent_unused() fail {
  let p = proof(0)
  signs(bent(p.second, 6, 1650), p.half, p.fact)
}

test signature_second_bent_draws() fail {
  let p = proof(0)
  signs(bent(p.second, 6, 1791), p.half, p.fact)
}

// ---------------------------------------------------------------------------
// Bounds.

// No valid state puts this rule to the test, since another holds first.

fn folds(length: Int) -> Bool {
  let path: Data = list.repeat(empty_leaf, length)
  fold(empty_leaf, 0, path, 20) == empty_leaf
}

test path_too_short() fail {
  folds(19) || True
}

test path_too_long() fail {
  folds(21) || True
}

test path_as_long_as_the_tree() {
  !folds(20)
}

/// The most hash steps a signature can cost, alone.
test worst_signature() {
  key.implied_key(
    vectors.worst_sig,
    builtin.slice_bytearray(0, 16, vectors.worst_sig),
    #"00000000000000000000000000000000",
    0,
  ) == vectors.worst_key
}

test record_bytes_match_the_reference() {
  builtin.serialise_data(vectors.deposit().before) == vectors.deposit_before_cbor
}
