# A layer 2 for Cardano and Midnight

**Status: research prototype.** The code in `l2/` runs locally and in CI. It
is not audited and not deployed on any network, testnet included. It is not
the Tesseract consensus protocol and does not use it: nothing here rests on
the four proof Gaps in `docs/ouroboros-pq.md` §4.6, and nothing here closes
one. Labels are the repository's: Proven, Cited, Measured, Conjectured, Gap.

## 1. What it is

An optimistic rollup that settles on Cardano, with an exit to Midnight.

- **Hash-based ownership.** Moving funds inside the layer 2 needs a WOTS+
  signature, never an elliptic-curve one.
- **No fee for the user.** The operator pays both chains. A quota limits spam.
- **No trust in the operator for safety.** A wrong batch is reverted by one
  Cardano transaction, and a user can force an exit through Cardano.

| Part | Where |
|---|---|
| Rules, sequencer state, watcher, contract model | `l2/src/` (Rust) |
| Settlement contract | `l2/cardano/` (Aiken, Plutus V3) |
| Midnight exit contract | `l2/midnight/` (Compact) |

The Rust code is the reference. `l2/src/bin/vectors.rs` turns it into 63
contract cases and a Midnight state, and both contracts are tested against
them.

## 2. Accounts and signatures

An account key is a Merkle tree of 1,024 WOTS+ one-time keys, the SHA-256
instance of `src/wots.rs` (n = 16, w = 16, 35 chains). SHA-256 because Plutus
and Midnight's Compact both compute it and Compact has no BLAKE2b.

- The account's **nonce picks the one-time key**. The ledger consumes each
  position once, so an old signature cannot be replayed.
- The **last position may only install a new key**, so an account cannot run
  out of keys with funds in it. The nonce never restarts.
- The digest binds the rollup, the account, the nonce, the record and a
  16-byte value derived from the signer's secret. Without that value, someone
  who chooses what a user signs could prepare two records with the same
  16-byte digest in about 2^64 work.
- A signature is 752 bytes.

**The wallet's duty.** Signing two different records at one position lets
anyone forge a third for that position. `AccountKey::sign` refuses, but it
must remember what it signed, across restarts and restored backups. The same
problem is open for consensus keys (SPEC §12). It has a cost here too: if a
batch is reverted and a signed record no longer fits the balance, that account
waits until it does. **Gap.**

## 3. A batch

Each step is one record and the state root after it. Records are transfers,
account openings, withdrawals, key changes, or "consume the next inbox
message". The state is 88 bytes: three counts and the roots of the account
and withdrawal trees (depth 20).

The sequencer posts every record and root in its Cardano transaction, and the
contract hashes them itself. So the data cannot be withheld, and anyone can
rebuild every balance from Cardano alone.

Signatures are **not** posted. They are 752 bytes against 51 for a transfer.
Instead:

| Dishonest act | What stops it |
|---|---|
| Wrong state root, or a record the rules forbid | **Fraud**: the contract re-runs that one record and reverts the batch and all after it |
| A valid-looking transfer its owner never signed | **Demand**: the sequencer must show the signature on Cardano in time, or the batch is reverted |
| Ignoring a user | **Force**: the user posts the signed record to the inbox, which batches must consume in order |
| Going silent | After a set time without a finalised batch, anyone may commit |
| A false accusation | A witness that does not open the commitments fails the script. It never counts as fraud |

A batch is final when its window has passed with no demand open. Withdrawals
are then paid by opening the withdrawal tree, each index once.

## 4. Midnight

Midnight cannot read Cardano, so its contract takes the final withdrawal root
from a quorum of attestors (2 or 3 of 3 here), then mints a token for each
withdrawal addressed to Midnight. The lovelace behind it stays locked on
Cardano.

- **The attestors are trusted. Gap.** A dishonest quorum can mint tokens that
  nothing backs. It cannot take the lovelace.
- **There is no way back from Midnight yet. Gap.** The return trip needs
  Cardano to learn of a burn on Midnight.
- **Nothing here is private.** Amounts and receivers are public on Cardano.

Disputes run on Cardano because of cost. Measured in
`demo/midnight-preview`: one SHA-256 WOTS+ check took 14 Midnight
transactions and 939 s of proving. The Plutus contract does it in one.

## 5. Who pays

Users pay nothing inside the layer 2: there is no fee field. An account gets
16 transactions per batch.

- **Midnight.** Fees there are paid in DUST, which NIGHT generates over time
  and which cannot be transferred. Another wallet may pay a transaction's DUST
  fee (**Cited**:
  [DUST sponsorship](https://docs.midnight.network/guides/dust-sponsorship),
  [DUST architecture](https://docs.midnight.network/blog/dust-architecture)).
  Here it is simpler still: anyone may submit a `claim`, since the amount and
  receiver come from the tree. The operator submits it with its own DUST and
  the receiver needs none.
- **Cardano.** DUST cannot pay Cardano fees. The operator pays ADA for
  batches, answers and payouts.
- **What stays with the user.** Depositing, or forcing an exit, is a Cardano
  transaction the user pays for. A newcomer can skip the deposit: any account
  can open one for them (`Open`).

How the operator recovers its costs is not decided here.

## 6. Measurements

**Measured** with Aiken 1.1.24, one test per case, running the contract inside
a whole transaction (`aiken check`, trace messages included). Shares are of
16.5M memory units and 10B steps per transaction. A raise to 17.5M memory was
open for voting in August 2026
(**Cited**: [Intersect](https://intersectmbo.org/news/lowering-minpoolcost-and-completing-smart-contract-capacity-increases)).

| Action | Memory | Steps | Redeemer |
|---|---|---|---|
| Deposit | 4.6% | 2.5% | 725 B |
| Commit, 280 transfers | 41.3% | 25.0% | 14,361 B |
| Fraud, transfer | 10.2% | 5.9% | 1,911 B |
| Fraud, forced withdrawal (checks a signature too) | 25.6% | 15.8% | 3,227 B |
| Demand | 2.8% | 1.5% | 6 B |
| Answer | 20.2% | 12.3% | 2,689 B |
| Finalise | 2.8% | 1.5% | 4 B |
| Claim | 6.6% | 3.6% | 1,409 B |
| Hash chains and key path of the costliest possible signature, alone | 13.9% | 9.8% | |

The script is 11,733 B compiled, so it would be used by reference.

**Size (Measured).** 280 transfers take 14,361 bytes, 51.3 each. That leaves
about 2,000 of the 16,384 bytes a Cardano transaction may have for the rest of
it. Posting the 752-byte signatures as well would allow about 17.

**Throughput (Conjectured, arithmetic only).** One full commit per 20-second
Cardano block is 14 transfers a second. Nothing here has run on a network. The
32-byte root after every record is most of the 51 bytes; one root per several
records would raise the figure and make each fraud proof larger.

**Midnight (Measured).** With compactc 0.37.0, key generation for both
circuits took 35 s on 4 vCPUs. The `claim` prover key is 360,725,635 B and
`attest` 22,550,735 B; by the parameters it
downloads those are k = 18 and k = 14. Midnight's proof server
9.0.2 on the same machine makes a `claim` proof in 33 to 39 s and an
`attest` proof in 2.4 to 2.6 s, 5,420 B each
(`l2/testnet/results/local-proving.json`).

**A whole run in an emulator (Measured).** `l2/testnet` builds the real
transactions and runs them against the compiled contract in Lucid's emulator,
which applies Cardano's size, budget and fee rules. It is not a network.

| Transaction | Bytes | Fee (ada) | Memory | Steps |
|---|---|---|---|---|
| Create the rollup | 12,587 | 0.73 | 1.3% | 0.7% |
| Publish the script | 12,024 | 0.68 | | |
| Deposit | 1,590 | 0.45 | 4.1% | 2.0% |
| Commit, 16 transfers and 2 withdrawals | 2,119 | 0.48 | 4.9% | 2.6% |
| Commit, 280 transfers | 15,614 | 1.53 | 42.7% | 22.7% |
| Fraud, transfer | 2,973 | 0.58 | 9.9% | 5.1% |
| Demand | 1,077 | 0.40 | 1.9% | 1.0% |
| Answer | 3,836 | 0.73 | 19.6% | 10.5% |
| Force an exit | 2,576 | 0.49 | 4.1% | 2.0% |
| Finalise | 871 | 0.39 | 1.8% | 0.9% |
| Claim | 2,361 | 0.51 | 6.0% | 2.9% |

Shares here are of the emulator's 14M memory and 10B steps. A full commit
works out at about 0.0055 ada a transfer, before finalising. The contract also
refused all 37 altered versions of these transactions that the run tried: a
lovelace missing, the old state kept, no sequencer signature, a payout short
or tagged for another claim.

## 7. What the security claim is, and is not

**Conjectured**, for the layer 2 rules alone: funds are safe if SHA-256
resists the attacks WOTS+ and Merkle trees assume away, Cardano works, wallets
never sign twice at one position, and **at least one honest watcher** can get
a transaction into Cardano within the window. There is no written proof.

Not claimed:

- **Not quantum-safe end to end.** Hash-based keys protect ownership inside
  the layer 2. Cardano's and Midnight's signatures and Midnight's proofs are
  classical, deposits come from classical wallets and exits go to classical
  addresses. An attacker who can rewrite Cardano can rewrite this.
- **Not decentralised.** There is one sequencer. Choosing sequencers with
  Tesseract's private leader election is a possible later step, and would
  bring its proof Gaps with it.

Known weaknesses, all **Gap**:

- **No bond.** Posting a bad batch, or demanding signatures to be a nuisance,
  costs only transaction fees. Bonds and penalties are an open decision.
- **One UTxO.** Every action spends the same UTxO, so actions queue, and
  someone can crowd it to delay others. A watcher crowded out for the whole
  window loses the safety argument above.
- **Windows are test values** (`l2/src/sim.rs`), not recommendations.
- **Capacity.** The trees hold about a million withdrawals and half a million
  deposits, and nothing recycles them.
- **Payouts have a floor** of 2 ada, near what a Cardano output needs. A
  smaller balance can leave only by a transfer to another account.

For comparison, Midgard is an optimistic rollup for Cardano that, per
[Cexplorer's overview](https://cexplorer.io/article/a-high-level-overview-of-midgard),
starts with a multi-signature committee holding its block data (**Cited**).
This one handles plain payments only and keeps its data on Cardano.

## 8. Next

1. Run it on Cardano Preprod and Midnight Preview with test funds. The tools
   are in `l2/testnet`; the run itself has not happened yet.
2. The return path from Midnight.
3. Fewer roots per record.
4. Decisions that are not technical: bonds and penalties, how the operator is
   paid, who the attestors are, window lengths.

## 9. Running it

```sh
cd l2
cargo test --release
cargo run --release --bin l2demo            # deposit, theft, forced exit
cargo run --release --bin vectors -- check  # contract cases are current
cd cardano && aiken check                   # Aiken 1.1.24
cd ../midnight && npm ci && npm run compile && npm run simulate  # compactc 0.37.0
cd ../testnet && npm ci && npm run emulate                       # see its README
```
