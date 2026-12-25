# The layer 2 on Cardano Preprod and Midnight Preview

Runs the prototype of [docs/layer2.md](../../docs/layer2.md) on the two test
networks. Test funds only: the windows are minutes long and nothing here is
audited. Bonds, prices and the attestor quorum are the defaults of
`../src/defaults.rs`. `src/midnight.mjs` refuses any chain but Midnight Preview, and
`src/cardano.mjs` knows no Cardano network but Preprod.

| Command | What it does | Needs |
|---|---|---|
| `npm run wallets` | makes the run's keys in `~/.tesseract-testnet` and prints the two addresses to fund | |
| `npm run emulate` | the whole Cardano run in Lucid's emulator, each step also tried wrong | |
| `npm run preprod` | the same run on Cardano Preprod, up to step 5 | test ADA, about 550 |
| `npm run prove` | the Midnight proofs alone | proof server |
| `npm run preview` | steps 6 and 7, on Midnight Preview | test NIGHT, proof server, the first `preprod` |
| `npm run preprod` again | steps 8 and 9 | the finished `preview` |

Before any of them:

```sh
npm ci
cargo build --release --manifest-path ../Cargo.toml --bins
(cd ../cardano && aiken build -t silent)     # Aiken 1.1.24
npm run compile                              # compactc 0.37.0, for Midnight
docker run -d -p 127.0.0.1:6300:6300 midnightntwrk/proof-server:9.0.2
```

The faucets:
[Cardano](https://docs.cardano.org/cardano-testnets/tools/faucet) (Preprod) and
[Midnight](https://docs.midnight.network/guides/acquire-tokens) (Preview).

A run that stops can be started again and goes on from the last transaction
that landed. To start over with the same wallets, move
`~/.tesseract-testnet/preprod-state.json` and `results/pre*.json` away. The keys never enter the repository or the output.
Behind an HTTPS proxy, set `NODE_USE_ENV_PROXY=1`.

## The run

1. Publish the signature check and the settlement script, then mint the
   settlement token with an empty layer 2.
2. The sequencer locks its bond. Alice and Bob deposit; a batch takes both in and becomes final.
3. A batch of 16 transfers and two withdrawals, one to each chain. Someone
   pays to demand a signature. Bob's ML-DSA signature is checked in two
   transactions, each minting a token, and the sequencer shows the second
   token and is paid.
4. The sequencer posts 820 transfers with made-up balances. A watcher gives
   notice of a proof. The proof then reverts the batch and pays the watcher
   half the bond, though the operator sends it. The sequencer locks another.
5. Bob has the signature of an exit checked the same way, then forces it
   through Cardano. Both Cardano withdrawals are paid.
6. On Midnight, two of three attestors state the final withdrawal root, and
   the operator claims Alice's other withdrawal for a receiver who holds
   nothing there, DUST included.
7. The receiver gives 4 of the 5 ada back for Carol, who is new to the layer 2.
   The receiver signs for the tokens and the operator's DUST pays the fee. Two
   attestors sign the return for Cardano with their hash-based keys.
8. The return is posted on Cardano and the next batch opens Carol's account.
9. Carol withdraws to Cardano and is paid. The sequencer takes its bond back.

The emulator goes on: someone steps in for a silent sequencer with a bond of
their own, a demand nobody can answer reverts a batch, and a false batch falls
behind nine others.

Each attestor's Cardano key is made for this rollup and kept in
`~/.tesseract-testnet/attestor-1` to `-3`, with a note of what it has signed.

One operator plays every part here, attestors included.
