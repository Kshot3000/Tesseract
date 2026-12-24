# A layer 2 for Cardano and Midnight

**Status: research prototype.** The code in `l2/` runs locally and in CI, and
has run on Cardano Preprod and Midnight Preview with test funds
(§6). It is not audited and there is no service to use. It is not
the Tesseract consensus protocol and does not use it: nothing here rests on
the four proof Gaps in `docs/ouroboros-pq.md` §4.6, and nothing here closes
one. Labels are the repository's: Proven, Cited, Measured, Conjectured, Gap.

## 1. What it is

An optimistic rollup that settles on Cardano, with a way to Midnight and back.

- **Hash-based ownership.** Moving funds inside the layer 2 needs a WOTS+
  signature, never an elliptic-curve one.
- **No fee for the user.** The operator pays both chains. A quota limits spam.
- **No trust in the operator for safety.** A wrong batch is reverted by one
  Cardano transaction, and a user can force an exit through Cardano.

| Part | Where |
|---|---|
| Rules, sequencer state, watcher, contract model | `l2/src/` (Rust) |
| Settlement contract | `l2/cardano/` (Aiken, Plutus V3) |
| Midnight contract: paid out there, given back there | `l2/midnight/` (Compact) |

The Rust code is the reference. `l2/src/bin/vectors.rs` turns it into 160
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

A record is a transfer, an account opening, a withdrawal, a key change, or
"consume the next inbox message". Up to six signed records share a **step**,
which ends with the state root after them. An inbox message is a step alone.

The state is 96 bytes: three counts, the total sent to Midnight, and the roots
of the account and withdrawal trees (depth 20).

The sequencer posts every record and root in its Cardano transaction, and the
contract hashes them itself. So the data cannot be withheld, and anyone can
rebuild every balance from Cardano alone.

Signatures are **not** posted. They are 752 bytes against 17 for a transfer.
Instead:

| Dishonest act | What stops it |
|---|---|
| Wrong state root, or a record the rules forbid | **Fraud**: the contract re-runs that one step and reverts the batch and all after it |
| A valid-looking transfer its owner never signed | **Demand**: the sequencer must show the signature on Cardano in time, or the batch is reverted |
| Ignoring a user | **Force**: the user posts the signed record to the inbox, which batches must consume in order |
| Going silent | After a set time without a finalised batch, anyone may commit |
| A false accusation | A witness that does not open the commitments fails the script. It never counts as fraud |

A batch is final when its window has passed with no demand open. Withdrawals
are then paid by opening the withdrawal tree, each index once.

**Money behind the rules.**

- The sequencer cannot post without a **bond** in the contract. It covers all
  its waiting batches, because reverting one reverts every later one, and it
  comes back when none is waiting.
- A reverted batch costs its author one bond. **Half goes to whoever reverted
  it and half stays in the contract for good.** If all of it went to the
  reverter, a dishonest sequencer could revert its own batch and lose nothing.
- Whoever steps in for a silent sequencer puts the same bond in with the batch
  and has it back when the batch is final.
- A demand has a **price**. It goes to the batch's author for answering, or
  back to whoever reverts the batch if nobody can answer.

Four rules keep a full batch disputable in one transaction:

- **Six records to a step.** That is what a fraud proof has to re-run. The
  largest one takes 11,331 bytes of the 16,384 a transaction may have.
- **Only accounts from before the step may send in it.** Then the state before
  a step says whose key must have signed each record.
- **Bytes, not values, are signed.** An amount takes as many bytes as the
  sender's wallet gave it, and the signature covers them.
- **The contract keeps roots, not lists.** Its record holds the root of the
  waiting batches, and each batch the root of the demands made of it, so the
  record stays near 400 bytes. In the first version it held both in full. Only
  8 batches could then wait at once, and several hundred demands could have
  made the record too large to spend until they ran out. Now 32,768 batches
  can wait, a week's worth at one per 20-second block.

## 4. Midnight

Neither chain can read the other, so a quorum of attestors (2 or 3 of 3 here)
carries two facts across.

**To Midnight.** The attestors state the withdrawal root of a final batch to
the Midnight contract, which then mints a token for each withdrawal addressed
to Midnight. The lovelace behind it stays locked on Cardano.

**Back.** The holder gives tokens to the Midnight contract (`giveBack`),
naming the key of a layer 2 account to open. The contract numbers these
returns and cannot send the tokens on. The attestors sign each entry with
Ed25519, and anyone may take the signatures to Cardano (`Return`). From there
it is an ordinary deposit: the next batch must take it in, and it opens a new
account. Nothing moves on Cardano, because the lovelace never left.

What the attestors are trusted with:

- **What is on Midnight. Gap.** A dishonest quorum can mint tokens that
  nothing backs, or bring tokens back that nobody gave up. Either way holders
  of the token lose.
- **Nothing more.** The Cardano contract adds up what final batches sent to
  Midnight and never lets more than that come back. Batches carry the total in
  their state, so a false one is open to a fraud proof. Everyone who stayed on
  the layer 2 is covered whatever the attestors sign (tests
  `a_dishonest_quorum_gets_no_more_than_went_to_midnight` and
  `a_batch_cannot_overstate_what_went_to_midnight`).
- **Coming back at all. Gap.** If a quorum will not sign, a return is stuck.
  Returns are taken in order, so one unsigned return holds up the ones after.

Also:

- **Attestors must wait for finality on both chains.** A return signed for a
  Midnight block that is later undone is paid for by the other token holders.
- **A return names a key, not an address.** Tokens given back for a mistyped
  key are lost, and it always opens a new account, of 2 ada or more.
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
  the receiver needs none. A `giveBack` needs the holder to put in the tokens
  and sign for them, and the operator adds the DUST.
- **Cardano.** DUST cannot pay Cardano fees. The operator pays ADA for
  batches, answers, payouts and returns.
- **What stays with the user.** Depositing, or forcing an exit, is a Cardano
  transaction the user pays for. A newcomer can skip the deposit: any account
  can open one for them (`Open`).

**What the operator pays (arithmetic on §6).** Posting and finalising a full
batch costs about 1.9 ada, or 0.0023 a transfer. A full batch an hour is about
16,500 ada a year. On the test networks the operator simply pays.

One candidate for later keeps it free for users: the ada locked in the
contract could be staked, with the reward going to the operator. At 2.1% to
2.7% a year (**Cited**:
[cryptoticker](https://cryptoticker.io/en/cardano-staking-yield/)), an hourly
batch would need about 610,000 to 790,000 ada locked (**Conjectured**). It is
not built.

## 6. Measurements

**Measured** with Aiken 1.1.24, one test per case, running the contract inside
a whole transaction (`aiken check`, trace messages included). Shares are of
16.5M memory units and 10B steps per transaction. A raise to 17.5M memory was
open for voting in August 2026
(**Cited**: [Intersect](https://intersectmbo.org/news/lowering-minpoolcost-and-completing-smart-contract-capacity-increases)).

| Action | Memory | Steps | Redeemer |
|---|---|---|---|
| Deposit | 5.0% | 2.7% | 725 B |
| Commit, 820 transfers | 25.3% | 15.3% | 14,853 B |
| Fraud, one transfer | 12.9% | 7.7% | 2,686 B |
| Fraud, step of six records | 41.2% | 24.1% | 9,142 B |
| Fraud, the largest a step can need | 47.4% | 28.1% | 11,331 B |
| Fraud, forced withdrawal (checks a signature too) | 28.2% | 17.4% | 3,997 B |
| Demand | 7.0% | 4.2% | 1,227 B |
| Answer | 24.7% | 15.2% | 3,913 B |
| Timeout | 6.1% | 3.5% | 1,239 B |
| Finalise | 4.3% | 2.5% | 782 B |
| Claim | 6.9% | 3.7% | 1,409 B |
| Return, three signatures | 5.4% | 4.5% | 926 B |
| Lock a bond | 2.6% | 1.4% | 10 B |
| Take a bond back | 3.0% | 1.7% | 4 B |
| Hash chains and key path of the costliest possible signature, alone | 13.9% | 9.8% | |

The script is 15,258 B compiled, so it is used by reference. Creating a rollup
carries it whole, in a transaction of 16,196 B. There is little room left for
more rules in one script.

**Size (Measured).** 820 transfers of 25 ada take 14,853 bytes, 18.1 each, and
the whole transaction 15,812. The first version fitted 280. Posting the
752-byte signatures as well would allow about 19.

**Throughput (Conjectured, arithmetic only).** One full commit per 20-second
Cardano block is 41 transfers a second. The runs below did not try for that
rate. Every batch also needs a transaction to finalise it.

**Midnight proofs (Measured).** With compactc 0.37.0 the prover keys are
360,725,635 B for `claim`, 22,550,735 B for `attest` and 11,277,955 B for
`giveBack`. Midnight's proof server 9.0.2 on 4 vCPUs makes the proofs in
37.1 to 47.8 s, 2.4 to 2.8 s and 1.3 to 1.6 s, 5,420 B each
(`l2/testnet/results/local-proving.json`).

**On Cardano Preprod (Measured, 24 December 2026).** `l2/testnet` ran the
prototype against the contract at `addr_test1wq58vfn5letmmvwgcvthdqsxynmdgfzg9nu09dw4vr3yj0qdq5jfn`: 23
transactions, 14.39 test ada in fees, listed in
`l2/testnet/results/preprod-run.json`. A batch of 820 transfers with made-up
balances was accepted, as it has to be, and one fraud proof then reverted it.
A user forced an exit past the sequencer and was paid. Then 4 ada came back
from Midnight into a new account, and that account withdrew them to Cardano.
At the end the contract held exactly what the layer 2 owed.

| Transaction | Bytes | Fee (ada) | Memory | Steps |
|---|---|---|---|---|
| [Create the rollup](https://preprod.cardanoscan.io/transaction/fdde19da0c09806959f192acf065d9d5c9233ae19b26912d13a344af2253e1bd) | 15,089 | 0.84 | 1.4% | 0.9% |
| [Publish the script](https://preprod.cardanoscan.io/transaction/efea1cb6a81d11883f4e7f58ebdd5f79e3e45f1194e96bdeea2727ab643bebef) | 14,454 | 0.79 |  |  |
| [Deposit](https://preprod.cardanoscan.io/transaction/e6317b50653d1e9cca5d9d68b006fb212334d6fa3e8216adc89af697609ac48d) | 1,677 | 0.49 | 3.6% | 2.1% |
| [Commit, 16 transfers and 2 withdrawals](https://preprod.cardanoscan.io/transaction/85540188c9210be81c712766226789e0c064bcc0eaa6dc0c2b40cd3a369a8318) | 1,933 | 0.51 | 4.0% | 2.6% |
| [Commit, 820 transfers](https://preprod.cardanoscan.io/transaction/75011c49cfe26a2e9efc48cb6f4fc3ba16438feee9a8351bfdf3da8a15d8921b) | 15,809 | 1.37 | 21.8% | 13.6% |
| [Fraud, step of six transfers](https://preprod.cardanoscan.io/transaction/ad9dee987626a927f1446743393ac2134974d61d5610a1b1b2a9c2b755671fd3) | 11,706 | 1.43 | 39.2% | 24.3% |
| [Demand](https://preprod.cardanoscan.io/transaction/addc0d4ca3edc6611f07a6740becb0efc8ee6c90cf3c1480bb931939e05058f4) | 2,149 | 0.53 | 5.0% | 3.3% |
| [Answer](https://preprod.cardanoscan.io/transaction/ad48481e7b2ea5599622c693a680fea94e3feae65fd4ddd2a5fd368e2a7e0fe4) | 4,816 | 0.87 | 20.8% | 13.4% |
| [Force an exit](https://preprod.cardanoscan.io/transaction/a8ae631eb47af4b0647dd450cf6925aefa6ba3f4dae564015a2de1b739fe8cac) | 2,453 | 0.52 | 3.4% | 2.0% |
| [Finalise](https://preprod.cardanoscan.io/transaction/fbc8cb16678c11dcab364007d991f3d4d11ba2487e68b55eb3e891d9cb33d54b) | 1,708 | 0.48 | 2.7% | 1.8% |
| [Claim](https://preprod.cardanoscan.io/transaction/4dbd438082d6802d432236d8bbc551bd70c2de512d04e7c40159167cb6572411) | 2,450 | 0.55 | 5.2% | 3.0% |
| [Return](https://preprod.cardanoscan.io/transaction/9a3518a366d66293a886ca9454b52b80e205b67713308efcfd60aeabe4b4f40c) | 1,821 | 0.51 | 3.9% | 3.3% |
| [Claim, by the account the return opened](https://preprod.cardanoscan.io/transaction/e56a095c5202bac9ad3ced167af31d5bba4788c5d4e92fcab7f246efdc60c73d) | 2,454 | 0.55 | 5.2% | 3.0% |

A full commit works out at about 0.0017 ada a transfer, before finalising. The
same run in Lucid's emulator, which CI repeats, also tries altered versions of
these transactions: a lovelace missing, the old state kept, no sequencer
signature, a payout short or tagged for another claim, a return with one
signature or for another amount or key. The contract refused all 88.

**On Midnight Preview (Measured, the same day).** The contract
`f241433ae65751e18ff849b3eb99005d5d8a95c80684eda12487e14cf495ff50`
took the withdrawal root of that run's batch 3 from two of three attestors,
then paid the layer 2 withdrawal of 5 ada to a wallet that holds no NIGHT and
no DUST. That wallet then gave 4 of them back. It signed for the tokens, and
the operator's DUST paid the fee, as it did for every transaction here.
Claiming twice was refused when the call was built, so that refusal was not
sent to the chain.

| Transaction | Bytes | Fee (DUST) | Proof | Id |
|---|---|---|---|---|
| Deploy | 10,942 | 4.92 | none | `00e80a29fb36b04e53a17c29e47ad51ab1a4d7c208f344224d1bab95b39e00d057` |
| First attestation | 9,454 | 0.42 | 8.5 s | `006f85ad9772bb20c1a001010e6ffeacf3efd8a3d07653f177d2035dccdcb2b765` |
| Second attestation | 9,618 | 0.44 | 7.3 s | `00eb22c7d9c3208c573b806bbffee1ece4ef64cc7a3f67a39c6cbf61afcfa2e4e8` |
| Claim | 9,911 | 0.38 | 106.4 s | `005aa469f358c8f2761dd268998c2e378f009426d3d68c2707ae5fde7340da2e3f` |
| Give back | 9,865 | 0.38 | 4.2 s | `0032ea0fb27ff7df86784e419af2620f3e9a2be69ed7b5176c2bf11dd2dd6f70d2` |

These proofs shared the machine with other tests, which made them slower.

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
  the layer 2. Cardano's and Midnight's signatures, Midnight's proofs and the
  attestors' signatures are classical, deposits come from classical wallets and
  exits go to classical addresses. An attacker who can rewrite Cardano can
  rewrite this.
- **Not decentralised.** There is one sequencer. Choosing sequencers with
  Tesseract's private leader election is a possible later step, and would
  bring its proof Gaps with it.

Known weaknesses, all **Gap**:

- **The bond does not cover a loss.** It pays for watching and makes a false
  batch cost something. A fraud nobody notices can still take everything in the
  contract. After the bond is gone, reverting the rest pays nothing.
- **A reward can be taken by someone else.** Whoever sees a fraud proof or a
  timeout waiting to land can send it with their own name in it.
- **Building on a false batch costs too.** When it falls, a stand-in's bond in
  a later batch and the price of demands still open stay in the contract.
- **Stepping in needs a bond.** A user without one can force an exit into the
  inbox, but needs someone else to post the batch if the sequencer is silent.
- **One UTxO.** Every action spends the same UTxO, so actions queue, and
  someone can crowd it to delay others. A watcher crowded out for the whole
  window loses the safety argument above.
- **The values are for test networks** (§8), not recommendations.
- **Capacity.** The trees hold about a million withdrawals and half a million
  deposits or returns, and nothing recycles them.
- **Payouts have a floor** of 2 ada, near what a Cardano output needs. A
  smaller balance can leave only by a transfer to another account.

For comparison, Midgard is an optimistic rollup for Cardano that, per
[Cexplorer's overview](https://cexplorer.io/article/a-high-level-overview-of-midgard),
starts with a multi-signature committee holding its block data (**Cited**).
This one handles plain payments only and keeps its data on Cardano.

## 8. Values for the test networks

All of them are in `l2/src/defaults.rs`, each with its reason. The model, the
contract cases and the test runs follow that file, and the contract takes them
from the record that creates the rollup.

| Value | Default | Why |
|---|---|---|
| Bond | 100 ada | Half of it is about 30 times what a fraud proof costs to send |
| Price of a demand | 2 ada | More than an answer costs, and the least a payout can be |
| Time to dispute a batch | 24 hours | Someone who looks once a day still has time. Withdrawals wait this long |
| Time to answer a demand | 12 hours | A night's failure should not cost the operator a bond |
| Silence before others may post | 72 hours | One reverted batch is not yet silence |
| Attestors | 2 of 3 | One lost key does not stop returns, one dishonest key does nothing |

**Attestors, by role:** the operator, a watcher, and someone who only uses the
layer 2. No one party should hold two of the keys. On the test networks all
three are throwaway keys.

The scripted run of §6 uses these values except for the times, which it cuts
to 5 minutes, 5 minutes and 1 hour.

**Still to decide before any real use:** who the attestors are, what the bond
should be next to the funds at stake, and whether staking pays the operator.
Also next: a way to claim a reward that nobody can copy, and staking support
in the contract.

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
