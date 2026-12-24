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

The Rust code is the reference. `l2/src/bin/vectors.rs` turns it into 136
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

Four rules keep a full batch disputable in one transaction:

- **Six records to a step.** That is what a fraud proof has to re-run. The
  largest one takes 11,271 bytes of the 16,384 a transaction may have.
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

How the operator recovers its costs is not decided here.

## 6. Measurements

**Measured** with Aiken 1.1.24, one test per case, running the contract inside
a whole transaction (`aiken check`, trace messages included). Shares are of
16.5M memory units and 10B steps per transaction. A raise to 17.5M memory was
open for voting in August 2026
(**Cited**: [Intersect](https://intersectmbo.org/news/lowering-minpoolcost-and-completing-smart-contract-capacity-increases)).

| Action | Memory | Steps | Redeemer |
|---|---|---|---|
| Deposit | 4.9% | 2.6% | 725 B |
| Commit, 820 transfers | 25.2% | 15.2% | 14,853 B |
| Fraud, one transfer | 12.2% | 7.2% | 2,656 B |
| Fraud, step of six records | 40.5% | 23.7% | 9,112 B |
| Fraud, the largest a step can need | 46.6% | 27.6% | 11,271 B |
| Fraud, forced withdrawal (checks a signature too) | 27.4% | 17.0% | 3,967 B |
| Demand | 6.6% | 4.0% | 1,197 B |
| Answer | 24.0% | 14.8% | 3,883 B |
| Timeout | 5.3% | 3.1% | 1,209 B |
| Finalise | 4.1% | 2.4% | 752 B |
| Claim | 6.8% | 3.7% | 1,409 B |
| Return, three signatures | 5.3% | 4.5% | 926 B |
| Hash chains and key path of the costliest possible signature, alone | 13.9% | 9.8% | |

The script is 14,148 B compiled, so it is used by reference.

**Size (Measured).** 820 transfers of 25 ada take 14,853 bytes, 18.1 each, and
the whole transaction 15,797. The first version fitted 280. Posting the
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
prototype against the contract at `addr_test1wr8s358qcpe0fmda60meaf73d50vvufnvwh958x7flz4mlg9lk2vs`: 23
transactions, 12.76 test ada in fees, listed in
`l2/testnet/results/preprod-run.json`. A batch of 280 transfers with made-up
balances was accepted, as it has to be, and one fraud proof then reverted it.
A user forced an exit past the sequencer and was paid. Then 4 ada came back
from Midnight into a new account, and that account withdrew them to Cardano.
At the end the contract held exactly what the layer 2 owed.

| Transaction | Bytes | Fee (ada) | Memory | Steps |
|---|---|---|---|---|
| [Create the rollup](https://preprod.cardanoscan.io/transaction/f3d01262f19d88132d54ec910ca82e2df1c7425649fbffae0b8f770d0ba85f06) | 13,830 | 0.78 | 1.4% | 0.9% |
| [Publish the script](https://preprod.cardanoscan.io/transaction/bd5c1f0e21696bb3ae4620a10a7778e2c22b0229729b8e9ca69b050328c3a5d3) | 13,160 | 0.73 |  |  |
| [Deposit](https://preprod.cardanoscan.io/transaction/f38154c2cfa1a6b3c15b74d9461fcbe9d55c9c45874c0e1ccf8967123489623f) | 1,712 | 0.47 | 3.6% | 2.1% |
| [Commit, 16 transfers and 2 withdrawals](https://preprod.cardanoscan.io/transaction/39778ed549a58b17b66adccb807dfff04db9ab77407351187328f8a079808dbd) | 2,249 | 0.51 | 4.3% | 2.7% |
| [Commit, 280 transfers](https://preprod.cardanoscan.io/transaction/6f9d5c9cb41e8dd6af6f192104a25f40d7b8a2aef2ad4f075f61fc0107306e5b) | 15,749 | 1.55 | 36.4% | 22.8% |
| [Fraud, transfer](https://preprod.cardanoscan.io/transaction/83542ec2db3b3080b61ce96395ce1cad1e603f82cc70865346923ce167863df6) | 3,103 | 0.61 | 8.6% | 5.3% |
| [Demand](https://preprod.cardanoscan.io/transaction/f2a76e4d86aee9d974142ee024dc8e76bde447cf5fa227dc06245600377dc706) | 1,202 | 0.43 | 1.7% | 1.1% |
| [Answer](https://preprod.cardanoscan.io/transaction/5cf51d5a55756d3f63a7c7f6f60aa9a9c4ee59d672df880200abdab903189b4d) | 3,962 | 0.76 | 17.0% | 10.8% |
| [Force an exit](https://preprod.cardanoscan.io/transaction/7f14d62a830bda94da84e39dd8bfd67ccc270074f99f7c34203e0b539334d15d) | 2,701 | 0.52 | 3.6% | 2.1% |
| [Finalise](https://preprod.cardanoscan.io/transaction/d850c2baf4de3f6408cb262f054354cfe0acab32131c438301bf34cfbacfe482) | 995 | 0.42 | 1.7% | 1.0% |
| [Claim](https://preprod.cardanoscan.io/transaction/162196fec439e8346fcb1336ceb4ce76eaff0ca0e8a05da8c767e259ad06345a) | 2,485 | 0.53 | 5.2% | 3.0% |
| [Return](https://preprod.cardanoscan.io/transaction/5112a5b271f9c45e74744720c67768ce8f5982dfb6ae3f062842adcc31d6892b) | 1,856 | 0.49 | 3.9% | 3.3% |
| [Claim, by the account the return opened](https://preprod.cardanoscan.io/transaction/7a65d869cd10bb7701827fbc3a6d7bce1ddf23f3628c64e023a3b202cc604ce8) | 2,489 | 0.53 | 5.2% | 3.0% |

A full commit works out at about 0.0055 ada a transfer, before finalising. The
same run in Lucid's emulator, which CI repeats, also tries altered versions of
these transactions: a lovelace missing, the old state kept, no sequencer
signature, a payout short or tagged for another claim, a return with one
signature or for another amount or key. The contract refused all 57.

**On Midnight Preview (Measured, the same day).** The contract
`596db7170d7d5a4f01ea7b6fae5002a833183b1a61953a12924db02aeb385dc1`
took the withdrawal root of that run's batch 3 from two of three attestors,
then paid the layer 2 withdrawal of 5 ada to a wallet that holds no NIGHT and
no DUST. That wallet then gave 4 of them back. It signed for the tokens, and
the operator's DUST paid the fee, as it did for every transaction here.
Claiming twice was refused when the call was built, so that refusal was not
sent to the chain.

| Transaction | Bytes | Fee (DUST) | Proof | Id |
|---|---|---|---|---|
| Deploy | 10,942 | 4.92 | none | `00233d210ce0893b52a2423a9050b9223106fab34b383f4f016e99ade2dc7bc252` |
| First attestation | 9,455 | 0.42 | 2.9 s | `002665439f0ba94fdbb5866d0084b184f1e96def2814ff165b0f588c1ecfea745b` |
| Second attestation | 9,619 | 0.44 | 2.9 s | `00156c1b47cec2a9bf7357c8fc828c02ea91b706df1857477fb8b924159911eb3a` |
| Claim | 9,909 | 0.38 | 41.1 s | `00d50256905e2a3dd6517d6c177680e6afa2169ad66ac1d8dbd19bffb6efc49c37` |
| Give back | 9,865 | 0.38 | 1.4 s | `00a08dfb2ac27f381e235a66265ee79d0ca45a3fa570a4407bce1760797fc44be2` |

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

- **Not quantum-safe end to end.** Hash-based keys protect ownership inside
  the layer 2. Cardano's and Midnight's signatures, Midnight's proofs and the
  attestors' signatures are classical, deposits come from classical wallets and
  exits go to classical addresses. An attacker who can rewrite Cardano can
  rewrite this.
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
  deposits or returns, and nothing recycles them.
- **Payouts have a floor** of 2 ada, near what a Cardano output needs. A
  smaller balance can leave only by a transfer to another account.

For comparison, Midgard is an optimistic rollup for Cardano that, per
[Cexplorer's overview](https://cexplorer.io/article/a-high-level-overview-of-midgard),
starts with a multi-signature committee holding its block data (**Cited**).
This one handles plain payments only and keeps its data on Cardano.

## 8. Next

@@NEXT@@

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
