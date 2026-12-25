//! A layer 2 for Cardano and Midnight with post-quantum accounts.
//! See `docs/layer2.md`.
//!
//! * [`smt`] and [`hash`]: Merkle trees over framed SHA-256, the one hash
//!   that both Plutus and Compact compute.
//! * [`mldsa`]: account keys, ML-DSA-44.
//! * [`key`]: attestor keys, a Merkle tree of WOTS+ one-time keys.
//! * [`state`]: the state transition as a pure function of a state
//!   commitment, a record and a witness. The Cardano contract
//!   (`cardano/lib/tesseract_l2/state.ak`) is the same function.
//! * [`ledger`]: the full state a sequencer or a watcher keeps.
//! * [`settlement`]: a reference model of the Cardano contract.
//! * [`watcher`]: replays posted batches and builds the fraud proof.
//!
//! NOT FOR PRODUCTION. Not audited, test networks only.

pub mod defaults;
pub mod hash;
pub mod key;
pub mod ledger;
pub mod mldsa;
pub mod plutus;
pub mod settlement;
pub mod sim;
pub mod smt;
pub mod state;
pub mod watcher;
