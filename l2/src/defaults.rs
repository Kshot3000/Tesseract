//! Values for the test networks, each with its reason. Change them here: the
//! model, the generated contract cases and the test runs all follow. They are
//! not a recommendation for real funds.

use crate::state::TREE_DEPTH;

const ADA: u64 = 1_000_000;
const HOUR: u64 = 3_600_000;

/// What a wrong batch costs its author. Half goes to whoever reverts it, and
/// that half has to be worth watching for: a proof costs its author about
/// 1.5 ada in fees and is needed rarely. It does not cover what a missed
/// fraud could take, which no bond of a fixed size can.
pub const BOND: u64 = 100 * ADA;

/// What demanding a signature costs unless nobody can show it. An answer takes
/// three transactions, two of them to check an ML-DSA signature, which cost
/// about 3 ada in fees together, so this pays for it.
pub const DEMAND: u64 = 5 * ADA;

/// How long a batch can be disputed, in ms. Long enough for someone who looks
/// once a day, and for one who is crowded out of the contract for some hours.
/// Withdrawals wait this long.
pub const WINDOW: u64 = 24 * HOUR;

/// How long an answer may take, in ms. The operator is a running service, so
/// less than a day, but a night's failure should not cost it a bond.
pub const RESPONSE: u64 = 12 * HOUR;

/// Without a final batch for this long, anyone may post, in ms. A window and
/// a response fit twice: one reverted batch is not yet silence.
pub const STALE: u64 = 72 * HOUR;

/// How long before a proof, or a demand, its notice must have been given for
/// it to earn the reward, in ms. Someone who copies a waiting proof gives
/// notice only then, and would have to keep the original off the chain this
/// long: about 180 blocks, at some 0.45 ada for each transaction in its way,
/// against a reward of 50.
pub const NOTICE: u64 = HOUR;

/// Attestors that must agree, of three. No one party should hold two of the
/// keys. By role: the operator, a watcher, and someone who only uses the
/// layer 2. Two, so that one lost key does not stop returns from Midnight.
pub const QUORUM: u64 = 2;

/// Depth of an attestor's key, which has a one-time key for each return from
/// Midnight. 2^19 is as many deposits and returns as a rollup can ever take,
/// so a key never runs out. Making one takes about a minute of processor time.
pub const ATTESTOR_DEPTH: usize = TREE_DEPTH - 1;
