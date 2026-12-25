# A layer 2 for Cardano and Midnight

**Status: research prototype.** The code in `l2/` runs locally and in CI, and
has run on Cardano Preprod and Midnight Preview with test funds
(§6). It is not audited and there is no service to use. It is not
the Tesseract consensus protocol and does not use it: nothing here rests on
the four proof Gaps in `docs/ouroboros-pq.md` §4.6, and nothing here closes
one. Labels are the repository's: Proven, Cited, Measured, Conjectured, Gap.

## 1. What it is

An optimistic rollup that settles on Cardano, with a way to Midnight and back.

- **Hash-based signatures.** Moving funds inside the layer 2 needs a WOTS+
  signature, never an elliptic-curve one. So does a return from Midnight.
- **No fee for the user.** The operator pays both chains. A quota limits spam.
- **No trust in the operator for safety.** A wrong batch is reverted by one
  Cardano transaction, and a user can force an exit through Cardano.

| Part | Where |
|---|---|
| Rules, sequencer state, watcher, contract model | `l2/src/` (Rust) |
| Settlement contract | `l2/cardano/` (Aiken, Plutus V3) |
| Midnight contract: paid out there, given back there | `l2/midnight/` (Compact) |

The Rust code is the reference. `l2/src/bin/vectors.rs` turns it into 192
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
- A reverted batch costs its author one bond. **Half is the reward for whoever
  found the fault, and half stays in the contract for good.** If all of it went
  to the finder, a dishonest sequencer could revert its own batch and lose
  nothing.
- Whoever steps in for a silent sequencer puts the same bond in with the batch
  and has it back when the batch is final.
- A demand has a **price**. It goes to the batch's author for answering, or
  back to whoever paid it if nobody can answer.

**Only the finder gets the reward.** A proof waiting to land is public, and
anyone could put their own name in a copy. So the reward needs a **notice**
given before.

- A watcher who has a proof first mints a token. Its name is a hash of the time
  and of `hash(watcher, batch's steps, step or record, salt)`, so it shows that
  someone has something, but not what. A small policy of its own keeps the time
  from being in the past. The token can lie anywhere and does not touch the
  contract's UTxO.
- The proof opens the notice. If it is an hour old, the contract pays the
  watcher it names, whoever sends the transaction.
- A copier learns what the notice was about only from the proof, and their own
  notice is then too young. They would have to keep the original off the chain
  for that hour.
- **Safety never waits for this.** A proof without a notice reverts the batch
  at once. It pays nobody, and the whole bond stays in the contract.
- A demand works the same way: with a notice of it, whoever demanded gets the
  reward and the price back, and without one the price only.

Four rules keep a full batch disputable in one transaction:

- **Six records to a step.** That is what a fraud proof has to re-run. The
  largest one takes 11,412 bytes of the 16,384 a transaction may have.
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
returns and cannot send the tokens on. The attestors sign each entry, and
anyone may take the signatures to Cardano (`Return`). From there it is an
ordinary deposit: the next batch must take it in, and it opens a new account.
Nothing moves on Cardano, because the lovelace never left.

**The attestors' keys are hash-based**, built like an account's (§2) but
deeper. The Cardano contract checks them with the same code.

- Return number `i` takes one-time key `i`. The contract takes each number
  once and in order, so it needs no other record of which keys are used.
- A key has 2^19 one-time keys, as many as the deposits and returns a rollup
  can ever take. Making one takes about 14 seconds on 4 cores (**Measured**).
- The signature covers the rollup, the number, the new account's key and the
  amount. Where an account's signature has its account, this one has a number
  that no account can have, so neither passes for the other.
- **Signing two different returns with one number lets anyone forge a third
  for that number.** The signing tool, `l2attestor`, writes down what it signs
  first and refuses a second. An attestor needs one key for each rollup and
  must never sign from two machines. Two attestors who break this let anyone
  make up that one return. **Gap.**
- On Midnight an attestor shows that it knows the secret behind a hash. That
  proof is as strong as Midnight's proof system, which is classical.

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
| Deposit | 4.5% | 2.5% | 725 B |
| Commit, 820 transfers | 25.0% | 15.2% | 14,853 B |
| Fraud, one transfer | 10.7% | 6.7% | 2,689 B |
| Fraud, step of six records | 33.6% | 21.1% | 9,145 B |
| Fraud, the largest a step can need, with a notice | 39.4% | 25.2% | 11,412 B |
| Fraud, forced withdrawal (checks a signature too) | 25.8% | 16.4% | 4,000 B |
| Demand, with a notice | 7.3% | 4.6% | 1,304 B |
| Answer | 22.7% | 14.5% | 3,950 B |
| Timeout | 6.5% | 3.8% | 1,272 B |
| Finalise | 4.0% | 2.4% | 782 B |
| Claim | 5.9% | 3.3% | 1,409 B |
| Return, two signatures | 32.1% | 20.8% | 2,581 B |
| Return, three signatures | 45.5% | 29.5% | 3,506 B |
| Lock a bond | 2.7% | 1.5% | 10 B |
| Take a bond back | 3.2% | 1.7% | 4 B |
| Hash chains and key path of the costliest possible signature, alone | 13.9% | 9.8% | |

The script is 15,661 B compiled, so it is used by reference. It is published
before the rollup exists, in a transaction of 16,003 B, and every transaction
that uses it refers to it. That leaves room for about 380 B more. The policy of
notices is a script of 339 B.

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

**On Cardano Preprod (Measured, 25 December 2026).** `l2/testnet` ran the
prototype against the contract at `addr_test1wz3y06efw6486yjvh3z0lm9k8rmxg5zhz38hh9ax6et53esf783eg`: 28
transactions, 16.66 test ada in fees, listed in
`l2/testnet/results/preprod-run.json`. A batch of 820 transfers with made-up
balances was accepted, as it has to be. A watcher gave notice of a fraud proof.
Once the notice was old enough (a minute in this run), the proof reverted the
batch and paid the watcher 50 ada, half of the sequencer's bond.
A user forced an exit past the sequencer and was paid. Then 4 ada came back
from Midnight into a new account, and that account withdrew them to Cardano.
At the end the contract held exactly what the layer 2 owed and the other half of
that bond.

| Transaction | Bytes | Fee (ada) | Memory | Steps |
|---|---|---|---|---|
| [Publish the script](https://preprod.cardanoscan.io/transaction/dda85c8e346abd9a5196bcac542d90a9e55c50c892e904b3f9681b5e5119afcc) | 16,003 | 0.86 |  |  |
| [Create the rollup](https://preprod.cardanoscan.io/transaction/7dc3ba65e48da1b6841f512b1067ebb252c2c316f2dda5820a29c54226e86504) | 981 | 0.46 | 1.5% | 1.0% |
| [Deposit](https://preprod.cardanoscan.io/transaction/962485ab23192153b28111a03c0192fcd50c66c4165c21f956d8180356c31a6c) | 1,695 | 0.51 | 3.3% | 2.0% |
| [Commit, 16 transfers and 2 withdrawals](https://preprod.cardanoscan.io/transaction/625a67c27ae8ed5562f0ec2fd6acec94f41056eec45ddacc217152ff5947b46d) | 1,951 | 0.53 | 3.9% | 2.6% |
| [Commit, 820 transfers](https://preprod.cardanoscan.io/transaction/aa1dc134e7942869a6396cb878b507781dd613c64a420d2c93a85fe9b05ec426) | 15,827 | 1.39 | 21.7% | 13.7% |
| [Lock the bond](https://preprod.cardanoscan.io/transaction/2289d28ab51e01d97845317b7a77aa4c4c2cadf3b8affe63a8d1d651fef2bf3a) | 980 | 0.46 | 1.6% | 0.9% |
| [Give notice of a fraud proof](https://preprod.cardanoscan.io/transaction/55595d2f0ab2ad7cd3e870d93192215bd6e084f7182794d0208bf90b36b484ce) | 905 | 0.20 | 0.2% | 0.1% |
| [Fraud, step of six transfers](https://preprod.cardanoscan.io/transaction/4f3e16be6acc435473672d7311debfdd56d22c172d5c1b93b74ce528b86a6726) | 11,982 | 1.41 | 34.2% | 22.7% |
| [Demand](https://preprod.cardanoscan.io/transaction/547dce7d8367d33ea62accd5fbab52b27f646811ae06392e9fc202c0a1d631a4) | 2,301 | 0.56 | 4.8% | 3.4% |
| [Answer](https://preprod.cardanoscan.io/transaction/9dcb83b56ec8969e7c3e6c454e3b70fab4bd1755946d02929675ed93de0d2e7f) | 4,986 | 0.90 | 20.3% | 13.5% |
| [Force an exit](https://preprod.cardanoscan.io/transaction/464e342286c4389cf3672009eb557eff3b5a2e1b2d7209a938474ad4811e7132) | 2,471 | 0.54 | 3.1% | 1.9% |
| [Finalise](https://preprod.cardanoscan.io/transaction/80579c53e5fc16fc19b968f7c0229f22d1842496865ce3953548e2154a216dca) | 1,756 | 0.51 | 2.6% | 1.8% |
| [Claim](https://preprod.cardanoscan.io/transaction/c401dd211b475d8eae6dc76fdb4073a41e01616a16dcde9f47ed1343a4f63c12) | 2,468 | 0.56 | 4.5% | 2.7% |
| [Return](https://preprod.cardanoscan.io/transaction/a827e06969f41486ac3b23e0d836262db672a195e566c895243ba07c34a20cb3) | 3,559 | 0.95 | 28.0% | 18.3% |
| [Claim, by the account the return opened](https://preprod.cardanoscan.io/transaction/6574d8490a584615fe91cf07d3926978b4d326501b26b8fefd82b779749b7945) | 2,472 | 0.56 | 4.5% | 2.7% |
| [Take the bond back](https://preprod.cardanoscan.io/transaction/a592c21bd2cb264e363f311109b9f486845352b6efb59b44434f13fd43648243) | 1,063 | 0.47 | 2.0% | 1.2% |

A full commit works out at about 0.0017 ada a transfer, before finalising. The
same run in Lucid's emulator, which CI repeats, also tries altered versions of
these transactions: a lovelace missing, the old state kept, no sequencer
signature, a payout short or tagged for another action, a return with one
signature or for another amount or key, and a copied fraud proof with the
copier's own name, with no notice or with one too new. The contract refused all
134.
Only the emulator run has someone step in for a silent sequencer, and a demand
that nobody answers.

**On Midnight Preview (Measured, the same day).** The contract
`a231e4d7dccb5d32578c1e7c68006c7519a1ba9a74f620ac6bef0a80345144ab`
took the withdrawal root of that run's batch 3 from two of three attestors,
then paid the layer 2 withdrawal of 5 ada to a wallet that holds no NIGHT and
no DUST. That wallet then gave 4 of them back. It signed for the tokens, and
the operator's DUST paid the fee, as it did for every transaction here.
Claiming twice was refused when the call was built, so that refusal was not
sent to the chain.

| Transaction | Bytes | Fee (DUST) | Proof | Id |
|---|---|---|---|---|
| Deploy | 10,942 | 4.92 | none | `009a85999f849144ed2a1ebaad3dbe96dec8aa31f37748b47f398381823a3d29e7` |
| First attestation | 9,455 | 0.42 | 4.7 s | `00f3f919bc86beaadee7580bec4e120dec9d9a2ee4e30b02c439a8205482585222` |
| Second attestation | 9,619 | 0.44 | 4.4 s | `000a5341ff66e0d1346e4be18ed08c5538fd2f21a1deb0238760869ba30cb74b62` |
| Claim | 9,911 | 0.38 | 69.0 s | `0070594d0df497fe6eac56f18b30e3d0b1e75d3cb845879d5a8a00d089a06f68b3` |
| Give back | 9,865 | 0.38 | 2.2 s | `00428e879f06af975376cb3399305dc206b508b2ed51e45be590c9ec6812c05f0b` |

These proofs shared the machine with the wallet's syncing.

These runs show that the transactions work and what they cost. They do not
test the trust assumptions: one operator played every part, the three
attestors included, and the windows were 5 minutes.

## 7. What the security claim is, and is not

**Conjectured**, for the layer 2 rules alone: funds are safe if SHA-256
resists the attacks WOTS+ and Merkle trees assume away, Cardano works, wallets
never sign twice at one position, and **at least one honest watcher** can get
a transaction into Cardano within the window. There is no written proof.

Not claimed:

- **Not quantum-safe end to end.** Every signature the layer 2 itself relies
  on is hash-based: its users' and, for returns, its attestors'. The chains
  under it are not. Cardano's and Midnight's signatures and Midnight's proofs
  are classical, deposits come from classical wallets and exits go to classical
  addresses. An attacker who can rewrite Cardano can rewrite this, and only
  those networks can change that.
- **Not the largest hash size.** Keys use 16-byte hashes, as the smallest
  parameter sets of NIST's hash-based standard do (**Cited**:
  [FIPS 205](https://csrc.nist.gov/pubs/fips/205/final)). Larger ones would
  make every signature and proof bigger and have not been tried.
- **Not decentralised.** There is one sequencer. Choosing sequencers with
  Tesseract's private leader election is a possible later step, and would
  bring its proof Gaps with it.

Known weaknesses, all **Gap**:

- **The bond does not cover a loss.** It pays for watching and makes a false
  batch cost something. A fraud nobody notices can still take everything in the
  contract. After the bond is gone, reverting the rest pays nothing.
- **A reward can be spoiled, not taken.** Whoever sees a proof waiting to land
  can send it first without a notice. The batch falls all the same, but nobody
  is paid. The same goes for a demand. It costs the spoiler a fee and earns
  them nothing.
- **A dishonest author can win its own reward back.** It knows the fault before
  anyone else, so it can give notice first and send the proof when it sees that
  a watcher has something. It still loses half the bond, which is why half is
  never paid out, but a watcher cannot count on the reward.
- **The hour of notice fits this bond.** Keeping a proof off the chain for an
  hour takes about 180 transactions, or 80 ada at 0.45 ada each, against a
  reward of 50 (**Conjectured**, arithmetic only). A larger bond needs longer.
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
| Age of a notice | 1 hour | Longer than a copier can afford to keep a proof off the chain |
| Attestors | 2 of 3 | One lost key does not stop returns, one dishonest key does nothing |

**Attestors, by role:** the operator, a watcher, and someone who only uses the
layer 2. No one party should hold two of the keys. On the test networks all
three are throwaway keys.

The scripted run of §6 uses these values except for the times, which it cuts
to 5 minutes, 5 minutes, 1 hour and, for a notice, 1 minute.

**Still to decide before any real use:** who the attestors are, what the bond
should be next to the funds at stake, and whether staking pays the operator.
Also next: staking support in the contract.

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
