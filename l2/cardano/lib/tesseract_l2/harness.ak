//// Runs a generated case through the contract inside a whole transaction, so
//// its cost is the script's and not one function's.

use aiken/builtin
use aiken/interval
use cardano/address
use cardano/assets.{Value}
use cardano/transaction.{
  InlineDatum, Input, Output, OutputReference, Transaction, placeholder,
}
use tesseract_l2/contract
use tesseract_l2/key
use tesseract_l2/settlement.{Fraud, Funds, In, Out, Settlement, Still, genesis}
use tesseract_l2/state.{Invalid, step}
use tesseract_l2/vectors.{Case}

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

fn holding(policy: ByteArray, lovelace: Int) -> Value {
  assets.from_asset(policy, contract.token_name, 1)
    |> assets.add(assets.ada_policy_id, assets.ada_asset_name, lovelace)
}

fn output(at, value, datum) -> Output {
  Output { address: at, value, datum, reference_script: None }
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
    outputs,
    validity_range: interval.between(case.env.from, case.env.to),
    extra_signatories: case.env.signers,
  }
}

fn run(case: Case, tx: Transaction) -> Bool {
  contract.spend(Some(case.before), case.action, own_ref, tx)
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
// Bounds.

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
