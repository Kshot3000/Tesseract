//// The settlement contract: a minting policy and a spending validator in one
//// script. Beside it, the minting policy of notices, which it only reads. The
//// rules of both are in `lib/tesseract_l2/contract.ak`.

use cardano/assets.{PolicyId}
use cardano/transaction.{OutputReference, Transaction}
use tesseract_l2/contract

validator notice {
  mint(hash: ByteArray, policy: PolicyId, self: Transaction) {
    contract.notice(hash, policy, self)
  }

  else(_) {
    fail
  }
}

/// `seed` makes the token unique, and `notices` is the policy above.
validator rollup(seed: OutputReference, notices: PolicyId) {
  mint(_redeemer: Data, policy: PolicyId, self: Transaction) {
    contract.mint(seed, policy, self)
  }

  spend(
    datum: Option<Data>,
    redeemer: Data,
    own_ref: OutputReference,
    self: Transaction,
  ) {
    contract.spend(notices, datum, redeemer, own_ref, self)
  }

  else(_) {
    fail
  }
}
