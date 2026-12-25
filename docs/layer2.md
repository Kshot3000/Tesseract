# A layer 2 for Cardano and Midnight

**Status: research prototype.** The code in `l2/` runs locally and in CI, and
has run on Cardano Preprod and Midnight Preview with test funds
(§6). It is not audited and there is no service to use. It is not
the Tesseract consensus protocol and does not use it: nothing here rests on
the four proof Gaps in `docs/ouroboros-pq.md` §4.6, and nothing here closes
one. Labels are the repository's: Proven, Cited, Measured, Conjectured, Gap.

## 1. What it is

An optimistic rollup that settles on Cardano, with a way to Midnight and back.

- **Post-quantum signatures.** Moving funds inside the layer 2 needs an
  ML-DSA-44 signature (FIPS 204), never an elliptic-curve one. A return from
  Midnight needs hash-based WOTS+ signatures from its attestors.
- **No fee for the user.** The operator pays both chains. A quota limits spam.
- **No trust in the operator for safety.** A wrong batch is reverted by one
  Cardano transaction, and a user can force an exit through Cardano.

| Part | Where |
|---|---|
| Rules, sequencer state, watcher, contract model | `l2/src/` (Rust) |
| Settlement contract | `l2/cardano/` (Aiken, Plutus V3) |
| Midnight contract: paid out there, given back there | `l2/midnight/` (Compact) |

The Rust code is the reference. `l2/src/bin/vectors.rs` turns it into 197
contract cases and a Midnight state, and both contracts are tested against
them.

## 2. Accounts and signatures

An account key is an **ML-DSA-44** key (FIPS 204, NIST's lattice signature
standard, security category 2). It signs as many transactions as it likes, so
nothing about a key is used up.

- The account stores a 32-byte **commitment** to its key, made by the wallet.
- The digest it signs binds the rollup, the account's nonce and the record,
  which names the account. Signing uses the context string "tesseract/l2" and
  is deterministic.
- What a user hands the sequencer is the public key and the signature: 1,312
  and 2,420 bytes.
- The nonce rises by one with each transaction, so an old signature cannot be
  replayed. A user may sign another record for the same nonce, for example
  after a batch is reverted, and whichever goes in first counts.
- A key change may go to any key, an old one included.

The first version used one-time WOTS+ keys, 1,024 to an account. Those must
never sign twice at one position, so a wallet had to remember what it signed
across restarts and restored backups, and a forced exit that failed left its
signature public. None of that applies to ML-DSA (tests
`a_restored_backup_is_safe` and `an_account_can_go_back_to_a_key_it_had`).

**Checking one on Cardano.** Plutus has no ML-DSA built-in. One is proposed
(**Cited**: [CIP-0206](https://github.com/cardano-foundation/CIPs/pull/1300),
open, not merged), and would make all of this one cheap call. Until then a
policy of its own, `signature`, checks a signature in two halves, each in its
own transaction:

- The first half computes the high bits of two of the four rows of
  `Az - c·t1·2^13`, and mints a token named by a hash of what it used and what
  it found.
- The second half computes the other two rows, runs the nine Keccak
  permutations the check needs, all at once, and looks for the first half's
  token among its reference inputs. It mints a token named
  `hash(key commitment, digest)`.
- The settlement contract never checks a signature itself. Where it needs one,
  it looks for that token among the transaction's reference inputs. Tokens can
  lie anywhere, and anyone may burn the ones they hold.

Two tricks make it fit. A polynomial is one large integer with 7 bytes for each
coefficient, so a product is one multiplication. And the Keccak states are
byte strings that hold one bit of sixteen states in each two bytes, so the
permutation is mostly slicing.

**The matrix `A` is not derived on chain.** Expanding it from its seed would
cost more than the rest of the check. The commitment covers `A` itself, already
expanded, so a wallet that computes its own commitment gets the standard
scheme. Only the account's owner could commit to some other `A`, and that would
make only their own account forgeable.

## 3. A batch

A record is a transfer, an account opening, a withdrawal, a key change, or
"consume the next inbox message". Up to six signed records share a **step**,
which ends with the state root after them. An inbox message is a step alone.

The state is 96 bytes: three counts, the total sent to Midnight, and the roots
of the account and withdrawal trees (depth 20).

The sequencer posts every record and root in its Cardano transaction, and the
contract hashes them itself. So the data cannot be withheld, and anyone can
rebuild every balance from Cardano alone.

Signatures are **not** posted. With its public key one is 3,732 bytes, against
17 for a transfer. Instead:

| Dishonest act | What stops it |
|---|---|
| Wrong state root, or a record the rules forbid | **Fraud**: the contract re-runs that one step and reverts the batch and all after it |
| A valid-looking transfer its owner never signed | **Demand**: the sequencer must show on Cardano that the owner's key signed it, in time, or the batch is reverted |
| Ignoring a user | **Force**: the user has their signature checked on Cardano, then posts the record, with the key and nonce it was signed for, to the inbox, which batches must consume in order. If that key and nonce are no longer the account's, it does nothing |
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

**The attestors' keys are hash-based**: a Merkle tree of 2^19 WOTS+ one-time
keys, the SHA-256 instance of `src/wots.rs` (n = 16, w = 16, 35 chains).
SHA-256 because Plutus and Midnight's Compact both compute it and Compact has
no BLAKE2b. A signature is 752 bytes or less, and the settlement contract checks
it itself.

- Return number `i` takes one-time key `i`. The contract takes each number
  once and in order, so it needs no other record of which keys are used.
- A key has 2^19 one-time keys, as many as the deposits and returns a rollup
  can ever take. Making one takes about 14 seconds on 4 cores (**Measured**).
- The signature covers the rollup, the number, the new account's key and the
  amount. Accounts sign with ML-DSA, so neither passes for the other.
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
a whole transaction (`aiken check`, trace messages included). The two halves of an ML-DSA check
are each the worst of four signatures. Shares are of
16.5M memory units and 10B steps per transaction. A raise to 17.5M memory was
open for voting in August 2026
(**Cited**: [Intersect](https://intersectmbo.org/news/lowering-minpoolcost-and-completing-smart-contract-capacity-increases)).

| Action | Memory | Steps | Redeemer |
|---|---|---|---|
| Deposit | 4.5% | 2.5% | 725 B |
| Commit, 820 transfers | 25.0% | 15.2% | 14,853 B |
| Fraud, one transfer | 10.5% | 6.6% | 2,687 B |
| Fraud, step of six records | 32.8% | 20.4% | 9,133 B |
| Fraud, the largest a step can need, with a notice | 38.7% | 24.4% | 11,400 B |
| Fraud, forced withdrawal | 11.2% | 6.9% | 3,264 B |
| Demand, with a notice | 7.6% | 4.8% | 1,304 B |
| Answer, given the token of its signature | 11.7% | 7.1% | 3,170 B |
| Timeout | 7.5% | 4.3% | 1,276 B |
| Finalise | 6.4% | 3.6% | 782 B |
| Claim | 8.3% | 4.5% | 1,409 B |
| Return, two signatures | 32.1% | 20.8% | 2,581 B |
| Return, three signatures | 45.5% | 29.4% | 3,506 B |
| Lock a bond | 2.8% | 1.5% | 10 B |
| Take a bond back | 3.2% | 1.7% | 4 B |
| An attestor's costliest possible signature, alone | 13.9% | 9.8% | |
| ML-DSA check, first half (signature policy) | 32.5% | 32.0% | 9,733 B |
| ML-DSA check, second half (signature policy) | 56.9% | 46.1% | 11,858 B |

These include building the test transaction around the contract. In this
version that costs up to 0.4M memory more than before, so small actions read up
to 2.5 points higher than the same transactions on Preprod below, which show
the contract's own cost.

The settlement script is 15,874 B compiled, so it is used by reference. It is
published before the rollup exists, in a transaction of 16,251 B, and every
transaction that uses it refers to it. That leaves room for about 130 B more.
The signature policy is 14,683 B and is published the same way. The policy of
notices is a script of 339 B.

**Size (Measured).** 820 transfers of 25 ada take 14,853 bytes, 18.1 each, and
the whole transaction 15,812. The first version fitted 280. Posting the
signatures and public keys as well, 3,732 bytes each, would allow about 4. A
batch carries none, so the larger ML-DSA signatures leave this unchanged.

**Throughput (Conjectured, arithmetic only).** One full commit per 20-second
Cardano block is 41 transfers a second. The runs below did not try for that
rate. Every batch also needs a transaction to finalise it.

**Midnight proofs (Measured).** With compactc 0.37.0 the prover keys are
360,725,635 B for `claim`, 22,550,735 B for `attest` and 11,277,955 B for
`giveBack`. Midnight's proof server 9.0.2 on 4 vCPUs makes the proofs in
37.1 to 47.8 s, 2.4 to 2.8 s and 1.3 to 1.6 s, 5,420 B each
(`l2/testnet/results/local-proving.json`).

**On Cardano Preprod (Measured, 25 December 2026).** `l2/testnet` ran the
prototype against the contract at `addr_test1wqk3mmjd7v6z5wtxf5kxajgthay3h7rntc27vy94lfrhpest68v6r`: 33
transactions, 23.64 test ada in fees, listed in
`l2/testnet/results/preprod-run.json`. A batch of 820 transfers with made-up
balances was accepted, as it has to be. A watcher gave notice of a fraud proof.
Once the notice was old enough (a minute in this run), the proof reverted the
batch and paid the watcher 50 ada, half of the sequencer's bond.
The demand was answered with a real ML-DSA-44 signature, checked in two
transactions. A user forced an exit past the sequencer and was paid, after
having the signature of that exit checked the same way. Then 4 ada came back
from Midnight into a new account, and that account withdrew them to Cardano.
At the end the contract held exactly what the layer 2 owed and the other half of
that bond.

| Transaction | Bytes | Fee (ada) | Memory | Steps |
|---|---|---|---|---|
| [Publish the signature policy](https://preprod.cardanoscan.io/transaction/7c7569b70f5472b54371fc4df99c986d42611f0c36763689ad769e8fd274a584) | 14,946 | 0.81 |  |  |
| [Publish the settlement script](https://preprod.cardanoscan.io/transaction/9a1202fbbdc32e1062b6410c0a5107c0c2c6ad276fbbb334fda15ae73335ddc4) | 16,251 | 0.87 |  |  |
| [Create the rollup](https://preprod.cardanoscan.io/transaction/aa23e201a66ec7ab35880535110d6171dbc18ee1bfa3311d717144f06bd9828c) | 981 | 0.46 | 1.5% | 1.0% |
| [Deposit](https://preprod.cardanoscan.io/transaction/493463f6decb81ae48906f5f6d04610618ec0235de89379f83db074cf14995c5) | 1,695 | 0.52 | 3.4% | 2.0% |
| [Commit, 16 transfers and 2 withdrawals](https://preprod.cardanoscan.io/transaction/ae9afaccc9c6e3086c70e863357df72da383df0de47cb242fe990c4fbe83e140) | 1,951 | 0.54 | 4.0% | 2.7% |
| [Commit, 820 transfers](https://preprod.cardanoscan.io/transaction/f112829de1dc315a6e901005a21a2f6416639cea1b034d4154b31421a23825ef) | 15,827 | 1.40 | 21.8% | 13.7% |
| [Lock the bond](https://preprod.cardanoscan.io/transaction/89f166ecd117ab3d9f896d7afe893f409940ee6e370f07d3a2c89cf2ac1ccd0c) | 980 | 0.46 | 1.7% | 1.0% |
| [Give notice of a fraud proof](https://preprod.cardanoscan.io/transaction/204bfdfcda555e889f8cd6bb8efb5d70064ae325e9ba3352f4ebd9902db5d862) | 905 | 0.20 | 0.2% | 0.1% |
| [Fraud, step of six transfers](https://preprod.cardanoscan.io/transaction/b6a2efde1f2f2178ace1c0a0956c075debb82126bf784f0153973940897f5983) | 11,970 | 1.40 | 33.8% | 22.1% |
| [Demand](https://preprod.cardanoscan.io/transaction/d47bd08250347781ad77cd3fff68f12dbd425a48b7667d9ec7ddebfb585c1846) | 2,301 | 0.57 | 4.9% | 3.4% |
| [ML-DSA check, first half](https://preprod.cardanoscan.io/transaction/2ba5c905d6021f1b4553d65ca25f64f26ecd6e55472515c6c4b096243c248070) | 10,300 | 1.35 | 30.9% | 31.1% |
| [ML-DSA check, second half](https://preprod.cardanoscan.io/transaction/dfacf44b94ac2b79d0fb322e92c406bc8a0d9e3f14bd3823925c28171ff52851) | 12,465 | 1.78 | 55.5% | 45.4% |
| [Answer, showing the token](https://preprod.cardanoscan.io/transaction/5353f7803ea4c3fb9ba5b15cac9b35fd781272bfe61fe6d0464fa61dc9528c2a) | 4,242 | 0.71 | 8.8% | 5.9% |
| [Force an exit](https://preprod.cardanoscan.io/transaction/8b0097f032a5854f15e6f23238d060c2f27eb99a7e08c90457c38d87ed97207c) | 1,773 | 0.52 | 3.6% | 2.1% |
| [Finalise](https://preprod.cardanoscan.io/transaction/57b816c46e2d77f926bef2164c2e3f3c6ad5274000137a5e804376d22264bc3f) | 1,756 | 0.51 | 2.7% | 1.8% |
| [Claim](https://preprod.cardanoscan.io/transaction/03b5405e1efb62f3232df09eef3fd454b223ce5a342142e4a51f938ddb3f4207) | 2,468 | 0.57 | 4.6% | 2.7% |
| [Return](https://preprod.cardanoscan.io/transaction/a60592a1c5456f86c01f32f9a9364bee8b27e16d36687d1df55497a49dc94b8f) | 3,559 | 0.95 | 28.1% | 18.4% |
| [Claim, by the account the return opened](https://preprod.cardanoscan.io/transaction/9a389896ed31d08457df118d7009005186f583241a18e4e1444b358276f60f7d) | 2,472 | 0.57 | 4.6% | 2.7% |
| [Take the bond back](https://preprod.cardanoscan.io/transaction/4dbc5063a5a984435c0d37d51b1de33c8d08db9104dbca2f3f131eba907e1b34) | 1,063 | 0.47 | 2.1% | 1.2% |

Answering the demand took 3.84 ada in fees over three transactions, and
forcing the exit 3.67. A full commit works out at about 0.0017 ada a transfer,
before finalising. The same run in Lucid's emulator, which CI repeats, also tries altered versions of
these transactions: a lovelace missing, the old state kept, no sequencer
signature, a payout short or tagged for another action, a return with one
signature or for another amount or key, a copied fraud proof with the
copier's own name, with no notice or with one too new, each half of a signature
check with a bit of one of its fields turned or with the wrong token, and an
answer or forced exit with no token or only the first half's. The contract
refused all 166.
Only the emulator run has someone step in for a silent sequencer, and a demand
that nobody answers.

**On Midnight Preview (Measured, the same day).** The contract
`64200caf252be4a97cc976d13d4f98634ee030cd15460c68a4751225b4759a11`
took the withdrawal root of that run's batch 3 from two of three attestors,
then paid the layer 2 withdrawal of 5 ada to a wallet that holds no NIGHT and
no DUST. That wallet then gave 4 of them back. It signed for the tokens, and
the operator's DUST paid the fee, as it did for every transaction here.
Claiming twice was refused when the call was built, so that refusal was not
sent to the chain.

| Transaction | Bytes | Fee (DUST) | Proof | Id |
|---|---|---|---|---|
| Deploy | 10,941 | 4.92 | none | `000afbf0fcc54181176d13409303f598eccebd1f7acb84a838e55a5701c17aa99c` |
| First attestation | 9,455 | 0.42 | 4.7 s | `00efae6a083ad290b54fdfa50b4b71549c7dc2b454a87cdb27464e496353449d97` |
| Second attestation | 9,618 | 0.44 | 3.9 s | `00aa05687e6046d3b405a6971bf52ef2c5296646c2ab2ca45043cb072a04f4330a` |
| Claim | 9,911 | 0.38 | 68.0 s | `00ab492085acdc353b99f349ebfefa1a0f355d6f1b25ed4e645e103f2f402685b3` |
| Give back | 9,865 | 0.38 | 2.3 s | `00675e29fde66554a3c6fe4262eb9ba003624d8e8c225580f7c2cc4e29a610ad02` |

These proofs shared the machine with the wallet's syncing.

These runs show that the transactions work and what they cost. They do not
test the trust assumptions: one operator played every part, the three
attestors included, and the windows were 5 minutes.

## 7. What the security claim is, and is not

**Conjectured**, for the layer 2 rules alone: funds are safe if ML-DSA-44 is
unforgeable, SHA-256 resists the attacks WOTS+ and Merkle trees assume away,
Cardano works, attestors never sign twice at one number, and **at least one
honest watcher** can get a transaction into Cardano within the window. There is
no written proof.

Not claimed:

- **Not quantum-safe end to end.** Every signature the layer 2 itself relies
  on is post-quantum: its users' are ML-DSA and, for returns, its attestors'
  are hash-based. The chains under it are not. Cardano's and Midnight's signatures and Midnight's proofs
  are classical, deposits come from classical wallets and exits go to classical
  addresses. An attacker who can rewrite Cardano can rewrite this, and only
  those networks can change that.
- **Not the largest parameters.** Accounts use ML-DSA-44, the smallest set of
  FIPS 204 (**Cited**: [FIPS 204](https://csrc.nist.gov/pubs/fips/204/final)).
  Attestor keys use 16-byte hashes, as the smallest parameter sets of NIST's
  hash-based standard do (**Cited**:
  [FIPS 205](https://csrc.nist.gov/pubs/fips/205/final)). Larger ones would
  make every check costlier and have not been tried.
- **Not decentralised.** There is one sequencer. Choosing sequencers with
  Tesseract's private leader election is a possible later step, and would
  bring its proof Gaps with it.

Known weaknesses, all **Gap**:

- **The ML-DSA check is new code.** It accepts every one of 124 signatures made
  by the `fips204` crate, and refuses each altered field tried (§6). Nobody
  has reviewed it, and it is not the standard's own algorithm step by step.
- **A signature now costs three transactions.** Answering a demand or forcing
  an exit takes two to check the signature and one to use it, about 3.7 to 3.9
  ada in all (§6). A built-in (CIP-0206) would bring that back to one.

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
| Price of a demand | 5 ada | More than an answer costs: about 3.9 ada in three transactions (§6) |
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
