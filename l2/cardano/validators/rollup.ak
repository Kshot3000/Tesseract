//// The settlement contract: a minting policy and a spending validator in one
//// script. Its rules are in `lib/tesseract_l2/contract.ak`.

use cardano/assets.{PolicyId}
use cardano/transaction.{OutputReference, Transaction}
use tesseract_l2/contract

validator rollup(seed: OutputReference) {
  mint(_redeemer: Data, policy: PolicyId, self: Transaction) {
    contract.mint(seed, policy, self)
  }

  spend(
    datum: Option<Data>,
    redeemer: Data,
    own_ref: OutputReference,
    self: Transaction,
  ) {
    contract.spend(datum, redeemer, own_ref, self)
  }

  else(_) {
    fail
  }
}
