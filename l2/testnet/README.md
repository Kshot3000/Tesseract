# The layer 2 on Cardano Preprod and Midnight Preview

Runs the prototype of [docs/layer2.md](../../docs/layer2.md) on the two test
networks. Test funds only: the windows are minutes long and nothing here is
audited. `src/midnight.mjs` refuses any chain but Midnight Preview, and
`src/cardano.mjs` knows no Cardano network but Preprod.

| Command | What it does | Needs |
|---|---|---|
| `npm run wallets` | makes the run's keys in `~/.tesseract-testnet` and prints the two addresses to fund | |
| `npm run emulate` | the whole Cardano run in Lucid's emulator, each step also tried wrong | |
| `npm run preprod` | the same run on Cardano Preprod | test ADA, about 200 |
| `npm run prove` | the Midnight proofs alone | proof server |
| `npm run preview` | deploys the exit, attests, claims on Midnight Preview | test NIGHT, proof server, a finished `preprod` |

Before any of them:

```sh
npm ci
cargo build --release --manifest-path ../Cargo.toml --bin l2node
(cd ../cardano && aiken build -t silent)     # Aiken 1.1.24
npm run compile                              # compactc 0.37.0, for Midnight
docker run -d -p 127.0.0.1:6300:6300 midnightntwrk/proof-server:9.0.2
```

The faucets:
[Cardano](https://docs.cardano.org/cardano-testnets/tools/faucet) (Preprod) and
[Midnight](https://docs.midnight.network/guides/acquire-tokens) (Preview).

A run that stops can be started again and goes on from the last transaction
that landed. To start over, move `~/.tesseract-testnet` away; that also
abandons its wallets. The keys never enter the repository or the output.
Behind an HTTPS proxy, set `NODE_USE_ENV_PROXY=1`.

## The run

1. Mint the settlement token with an empty layer 2, and publish the script.
2. Alice and Bob deposit; a batch takes both in and becomes final.
3. A batch of 16 transfers and two withdrawals, one to each chain. Someone
   demands a signature and the sequencer shows it.
4. The sequencer posts 280 transfers with made-up balances. A fraud proof
   reverts them.
5. Bob forces an exit through Cardano. Both Cardano withdrawals are paid.
6. On Midnight, two of three attestors state the final withdrawal root, and
   the operator claims Alice's other withdrawal for a receiver who holds
   nothing there, DUST included.

One operator plays every part here, attestors included.
