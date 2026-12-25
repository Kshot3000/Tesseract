//// The settlement contract: a minting policy and a spending validator in one
//// script. Beside it, the minting policies of notices and of signatures, whose
//// tokens it only reads. The rules of all three are in
//// `lib/tesseract_l2/contract.ak`.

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

/// ML-DSA-44 signatures of accounts, each checked in two halves.
validator signature {
  mint(half: Data, policy: PolicyId, self: Transaction) {
    contract.signature(half, policy, self)
  }

  else(_) {
    fail
  }
}

/// `seed` makes the token unique, and the others are the policies above.
validator rollup(
  seed: OutputReference,
  notices: PolicyId,
  signatures: PolicyId,
) {
  mint(_redeemer: Data, policy: PolicyId, self: Transaction) {
    contract.mint(seed, policy, self)
  }

  spend(
    datum: Option<Data>,
    redeemer: Data,
    own_ref: OutputReference,
    self: Transaction,
  ) {
    contract.spend(notices, signatures, datum, redeemer, own_ref, self)
  }

  else(_) {
    fail
  }
}
