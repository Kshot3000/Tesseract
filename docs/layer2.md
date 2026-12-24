# A layer 2 for Cardano and Midnight

**Status: research prototype.** The code in `l2/` runs locally and in CI, and
has made one run each on Cardano Preprod and Midnight Preview with test funds
(§6). It is not audited and there is no service to use. It is not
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
Cardano block is 14 transfers a second. The runs below did not try for that rate. The
32-byte root after every record is most of the 51 bytes; one root per several
records would raise the figure and make each fraud proof larger.

**Midnight (Measured).** With compactc 0.37.0, key generation for both
circuits took 35 s on 4 vCPUs. The `claim` prover key is 360,725,635 B and
`attest` 22,550,735 B; by the parameters it
downloads those are k = 18 and k = 14. Midnight's proof server
9.0.2 on the same machine makes a `claim` proof in 33 to 39 s and an
`attest` proof in 2.4 to 2.6 s, 5,420 B each
(`l2/testnet/results/local-proving.json`).

**On Cardano Preprod (Measured, 24 December 2026).** `l2/testnet` ran the
prototype against the contract at `addr_test1wqataw9txwjkv8408p0j3s040ys507ea4ydpzdt8eretc7sku4kdt`: 17
transactions, 9.54 test ada in fees, listed in
`l2/testnet/results/preprod-run.json`. A batch of 280 transfers with made-up
balances was accepted, as it has to be, and one fraud proof then reverted it.
A user forced an exit past the sequencer and was paid. At the end the contract
held exactly what the layer 2 owed.

| Transaction | Bytes | Fee (ada) | Memory | Steps |
|---|---|---|---|---|
| [Create the rollup](https://preprod.cardanoscan.io/transaction/02d38bb4057be9d6f737f0395a7fdee0a266acb1331559251e99ffea40c1d816) | 12,602 | 0.73 | 1.1% | 0.7% |
| [Publish the script](https://preprod.cardanoscan.io/transaction/8bf7e727cd6f5df1c3d208c70dc20e8f67982b695b3b51de8c7f3695b22ef7af) | 12,028 | 0.68 |  |  |
| [Deposit](https://preprod.cardanoscan.io/transaction/6b8f766d3279191bfe6bbef12d6c06b78c678b8554c00eb2f3568ded7eaf08bf) | 1,604 | 0.45 | 3.4% | 2.0% |
| [Commit, 16 transfers and 2 withdrawals](https://preprod.cardanoscan.io/transaction/e84bb2f6c95223c502711e68ca3013bd171e22724c5ab47f61e9fa5623b79a97) | 2,131 | 0.48 | 4.1% | 2.6% |
| [Commit, 280 transfers](https://preprod.cardanoscan.io/transaction/32d7800b3ef94997206faf70c8588c35e3ad5edf8a10e99148ef1a84a595c545) | 15,626 | 1.53 | 36.2% | 22.7% |
| [Fraud, transfer](https://preprod.cardanoscan.io/transaction/148ac071fe28c51a5da1cc81366a17b792d456d76a1b2b752b4b0f196c778060) | 2,985 | 0.58 | 8.4% | 5.1% |
| [Demand](https://preprod.cardanoscan.io/transaction/a0712d0cda711d41d053c64b4e1b09632665d9c87bd50ceaace3525ea0dfc4d4) | 1,089 | 0.40 | 1.6% | 1.0% |
| [Answer](https://preprod.cardanoscan.io/transaction/73e2e00bed4eab95b82d7ec0be879f4f55497feb4693bd5accc9418917a7b2f3) | 3,848 | 0.73 | 16.5% | 10.4% |
| [Force an exit](https://preprod.cardanoscan.io/transaction/658f273a5af76fdc1415e202e34c7859beb5ae4bd6c889848f2496f741691df2) | 2,588 | 0.49 | 3.5% | 2.0% |
| [Finalise](https://preprod.cardanoscan.io/transaction/7ecc9b954cf7aa371924a496ee5a1d8c45a2b181621cbcd1e5e12b78fb927c11) | 883 | 0.39 | 1.5% | 0.9% |
| [Claim](https://preprod.cardanoscan.io/transaction/a2b81f44d3a11b70b720cf61015682d92cc05b640faa0ea109efa28b8f1cb430) | 2,373 | 0.51 | 5.1% | 2.9% |

A full commit works out at about 0.0055 ada a transfer, before finalising. The
same run in Lucid's emulator, which CI repeats, also tries altered versions of
these transactions: a lovelace missing, the old state kept, no sequencer
signature, a payout short or tagged for another claim. The contract refused
all 37.

**On Midnight Preview (Measured, the same day).** The exit contract
`e0b4ba4be25fec97aebca762f094498e0e1da2e2bf9793d60f53b08f2d48066d`
took the withdrawal root of that run's last batch from two of three attestors,
then paid the layer 2 withdrawal to a wallet that had never held anything. The
operator's DUST paid every fee, and the receiver's wallet shows the token.
Claiming it a second time was refused when the call was built, so that refusal
was not sent to the chain.

| Transaction | Bytes | Fee (DUST) | Proof | Id |
|---|---|---|---|---|
| Deploy | 8,759 | 3.86 | none | `00fc450d6ce2e6c9a1be3ca18e5c20460ccecbfd9581ce08beb78c41b9904c9840` |
| First attestation | 9,455 | 0.42 | 3.6 s | `004130e071b4655c410728134730306d851534e5af6b955bcd40031738043ff806` |
| Second attestation | 9,618 | 0.44 | 3.8 s | `0035e264b4b453275e82069ca70409db41fed4831c5b006cbc0d999aa20c9897d0` |
| Claim | 9,911 | 0.38 | 71.3 s | `00f88849bf5d9780a62dd4960fdb8ce0722cbb075e970720937850ce7ef92795bb` |

The claim's proof took about twice as long as alone, with the wallet syncing
on the same machine.

These runs show that the transactions work and what they cost. They do not
test the trust assumptions: one operator played every part, the three
attestors included, and the windows were 5 minutes.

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

1. The return path from Midnight.
2. Fewer roots per record.
3. Decisions that are not technical: bonds and penalties, how the operator is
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
