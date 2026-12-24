// The Midnight side of the testnet run: deploy the exit contract, have two of
// three attestors state the final withdrawal root, pay a layer 2 withdrawal to
// someone who holds nothing on Midnight at all, and take part of it back.
//
//     npm run compile     # the contract with its proving keys (compactc 0.37.0)
//     npm run prove       # only the proofs, on the shared vectors: no network
//     npm run preview     # the run on Midnight Preview, after `npm run preprod`
//                         # stops halfway; `npm run preprod` then finishes
//
// Both need Midnight's proof server on 127.0.0.1:6300. After Midnight's "Run
// a wallet in Node.js" and "Deploy and operate a contract" guides, like
// ../../demo/midnight-preview.
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import * as RT from '@midnight-ntwrk/compact-runtime';
import { httpClientProvingProvider } from '@midnightntwrk/midnight-js-http-client-proof-provider';
import { NodeZkConfigProvider } from '@midnightntwrk/midnight-js-node-zk-config-provider';
import { signReturn } from './attestors.mjs';
import { DIR, midnightKeys, secrets } from './wallets.mjs';

const mode = process.argv[2];
if (mode !== 'prove' && mode !== 'preview') throw new Error('usage: midnight.mjs <prove|preview>');
const here = (p) => new URL(p, import.meta.url).pathname;
const MANAGED = here('../managed/exit');
if (!existsSync(join(MANAGED, 'keys/claim.prover'))) throw new Error('no proving keys: npm run compile');
const { Contract, ledger, pureCircuits } = await import(join(MANAGED, 'contract/index.js'));

const PROOF_SERVER = process.env.PROOF_SERVER_URL ?? 'http://127.0.0.1:6300';
const PROOF_TIMEOUT = 20 * 60 * 1000;
const hex = (b) => Buffer.from(b).toString('hex');
const unhex = (s) => Uint8Array.from(Buffer.from(s, 'hex'));
const log = (s) => console.log(`[${new Date().toISOString()}] ${s}`);
const write = (name, value) => {
  mkdirSync(here('../results'), { recursive: true });
  writeFileSync(here(`../results/${name}`),
    JSON.stringify(value, (_, x) => (typeof x === 'bigint' ? x.toString() : x), 2) + '\n');
};
const zk = new NodeZkConfigProvider(MANAGED);
const witnesses = { attestorSecret: ({ privateState }) => [privateState, unhex(privateState.secret)] };
const claimArgs = (w) => [
  BigInt(w.index), unhex(w.dest), BigInt(w.amount),
  w.path.map((h, l) => ({ hash: unhex(h), left: ((w.index >> l) & 1) === 1 })),
];

if (mode === 'prove') await prove();
else await preview();

/** Execute the calls of the run locally and prove one of each kind. */
async function prove() {
  const v = JSON.parse(readFileSync(here('../../midnight/vectors/exit.json'), 'utf8'));
  const w = v.withdrawals.find((x) => x.chain === 1);
  const who = [1, 2, 3].map((n) => ({ secret: hex(new Uint8Array(32).fill(n)) }));
  const ids = who.map((a) => pureCircuits.attestorId(unhex(a.secret)));
  const contract = new Contract(witnesses);
  const coin = '0'.repeat(64);
  const address = RT.sampleContractAddress();
  let state = (await contract.initialState(RT.createConstructorContext(who[0], coin), ...ids, 2n)).currentContractState;
  const prover = httpClientProvingProvider(PROOF_SERVER, zk, { timeout: PROOF_TIMEOUT });
  const run = async (privateState, circuit, args, runs) => {
    const r = await contract.impureCircuits[circuit](RT.createCircuitContext({
      circuitId: circuit, contractAddress: address, coinPublicKeyOrZswapState: coin,
      contractState: state, privateState, time: Math.floor(Date.now() / 1000),
    }), ...args);
    state = r.context.callContext.currentQueryContext.state;
    const d = r.context.callProofDataTrace[0];
    const preimage = RT.proofDataIntoSerializedPreimage(d.input, d.output, d.publicTranscript, d.privateTranscriptOutputs, circuit);
    if (runs) await prover.check(preimage, circuit);
    const proveMs = [];
    let proofBytes = 0;
    for (let i = 0; i < runs; i++) {
      const t0 = performance.now();
      proofBytes = (await prover.prove(preimage, circuit)).length;
      proveMs.push(Math.round(performance.now() - t0));
      log(`${circuit}: ${proofBytes} bytes in ${proveMs[i]} ms`);
    }
    return { proofBytes, proveMs };
  };
  const [n, root] = [BigInt(v.batch), unhex(v.state.wd_root)];
  const attest = await run(who[0], 'attest', [n, root], 3);
  await run(who[1], 'attest', [n, root], 0);
  const claim = await run({ secret: hex(new Uint8Array(32)) }, 'claim', claimArgs(w), 3);
  const giveBack = await run({ secret: hex(new Uint8Array(32)) }, 'giveBack', [unhex(v.return.key), BigInt(v.return.amount)], 3);
  const os = await import('node:os');
  write('local-proving.json', {
    note: 'Proofs of the Midnight exit made with Midnight\'s proof server on the shared vectors. Nothing was submitted.',
    proofServer: (await (await fetch(`${PROOF_SERVER}/version`)).text()).trim(),
    machine: { cpus: os.cpus().length, memGiB: Math.round(os.totalmem() / 2 ** 30) },
    attest, claim, giveBack,
  });
}

/** The run on Midnight Preview. */
async function preview() {
  const Rx = await import('rxjs');
  const { WebSocket } = globalThis;
  if (!WebSocket) throw new Error('needs Node 22 or newer');
  const { deployContract, findDeployedContract } = await import('@midnightntwrk/midnight-js-contracts');
  const { httpClientProofProvider } = await import('@midnightntwrk/midnight-js-http-client-proof-provider');
  const { indexerPublicDataProvider } = await import('@midnightntwrk/midnight-js-indexer-public-data-provider');
  const { levelPrivateStateProvider } = await import('@midnightntwrk/midnight-js-level-private-state-provider');
  const { CompiledContract } = await import('@midnightntwrk/midnight-js-protocol/v9/compact-js');
  const { ContractState } = await import('@midnightntwrk/midnight-js-protocol/v9/compact-runtime');
  const { createLedger9MidnightProvider, createLedger9WalletProvider } = await import('@midnightntwrk/midnight-js-types');
  const { ttlOneHour } = await import('@midnightntwrk/midnight-js-utils');
  const sdk = await import('@midnightntwrk/wallet-sdk');
  const dust = await import('@midnightntwrk/wallet-sdk-dust-wallet');
  const { V1Builder } = await import('@midnightntwrk/wallet-sdk-dust-wallet/v1');
  const { V2Builder, SyncService } = await import('@midnightntwrk/wallet-sdk-dust-wallet/v2');

  const INDEXER = 'https://indexer.preview.midnight.network/api/v4/graphql';
  const INDEXER_WS = 'wss://indexer.preview.midnight.network/api/v4/graphql/ws';
  const NODE = 'https://rpc.preview.midnight.network';
  const FEE_BUDGET = 5_000_000_000_000_000n; // 5 DUST, in SPECK

  // Nothing but Midnight Preview.
  const { result: chain } = await (await fetch(NODE, {
    method: 'POST', headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'system_chain', params: [] }),
  })).json();
  if (chain !== 'Midnight Preview') throw new Error(`refusing to run: the node reports ${JSON.stringify(chain)}`);

  // The SDK's own DustWallet replays every DUST event since genesis, over an
  // hour here. This is the same wallet with the SDK's sync from projections.
  const DustWallet = (c) => {
    const { v1, v2, migration } = dust.dustVariantConfigurations(c);
    return dust.CustomForkingDustWallet(
      { ...c, ...dust.dustWalletProbes(c) },
      { builder: new V1Builder().withDefaults(), configuration: v1 },
      {
        builder: new V2Builder().withDefaults()
          .withSync(SyncService.makeEventLessSyncService, SyncService.makeEventLessSyncCapability)
          .withStartAuxDefaults().withMigration(migration),
        configuration: v2,
      },
    );
  };

  const s = secrets();
  const open = async (name, keys) => {
    const file = join(DIR, `midnight-${name}.json`);
    const saved = existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : undefined;
    const wallet = await sdk.WalletFacade.init({
      configuration: {
        networkId: 'preview',
        indexerClientConnection: { indexerHttpUrl: INDEXER, indexerWsUrl: INDEXER_WS },
        provingServerUrl: new URL(PROOF_SERVER),
        relayURL: new URL(NODE.replace(/^http/, 'ws')),
        txHistoryStorage: new sdk.NoOpTransactionHistoryStorage(),
        costParameters: { additionalFeeOverhead: 300_000_000_000_000n, feeBlocksMargin: 5 },
      },
      shielded: (c) => (saved ? sdk.ShieldedWallet(c).restore(saved.shielded) : sdk.ShieldedWallet(c).startWithSeed(keys.seeds.shielded)),
      unshielded: (c) => (saved
        ? sdk.UnshieldedWallet(c).restore(saved.unshielded)
        : sdk.UnshieldedWallet(c).startWithPublicKey(sdk.PublicKey.fromKeyStore(keys.keystore))),
      dust: (c) => (saved?.dust ? DustWallet(c).restore(saved.dust) : DustWallet(c).startWithSeed(keys.seeds.dust)),
    });
    const save = async () => {
      const snapshot = {
        shielded: await wallet.shielded.serializeState(),
        unshielded: await wallet.unshielded.serializeState(),
        dust: await wallet.dust.serializeState(),
      };
      writeFileSync(`${file}.tmp`, JSON.stringify(snapshot), { mode: 0o600 });
      renameSync(`${file}.tmp`, file);
    };
    await wallet.start(keys.seeds);
    // The first sync reads the whole chain: say how far it is, and keep it.
    let done = false;
    const watch = (async () => {
      while (!done) {
        await new Promise((r) => setTimeout(r, 30_000));
        if (done) return;
        const at = await Rx.firstValueFrom(wallet.state());
        const parts = ['shielded', 'unshielded', 'dust'].map((k) => `${k} ${JSON.stringify(at[k].progress ?? at[k].state?.progress,
          (_, x) => (typeof x === 'bigint' ? Number(x) : x))}`);
        log(`${name} wallet syncing: ${parts.join(', ')}`);
        await save();
      }
    })();
    const state = await wallet.waitForSyncedState();
    done = true;
    await watch;
    log(`${name} wallet synced`);
    await save();
    return { wallet, state, save };
  };

  // 1. The operator's wallet: its test NIGHT makes the DUST for every fee.
  const keys = midnightKeys(s.midnightOperator);
  const { wallet, save, ...first } = await open('operator', keys);
  let { state } = first;
  const submit = async (tx) => {
    for (let i = 1; ; i++) {
      try {
        return await wallet.submitTransaction(tx);
      } catch (e) {
        if (i === 3) throw e;
        log(`submitting failed (${e}), trying again`);
        await new Promise((r) => setTimeout(r, 2000));
      }
    }
  };
  const idle = state.unshielded.availableCoins.filter((c) => c.meta?.registeredForDustGeneration !== true);
  if (idle.length > 0) {
    const { fee } = await wallet.estimateRegistration(idle);
    await wallet.waitForGeneratedDust(idle, fee);
    const recipe = await wallet.registerNightUtxosForDustGeneration(
      idle, keys.keystore.getPublicKey(), (payload) => keys.keystore.signDataAsync(payload));
    await submit(await wallet.finalizeRecipe(recipe));
    log(`registered ${idle.length} tNIGHT outputs for DUST`);
  } else if (state.unshielded.availableCoins.length === 0) {
    throw new Error(`no test NIGHT: fund ${keys.keystore.getBech32Address().asString()}`);
  }
  // Also between transactions: the DUST output one spends is the only one, and
  // its change must be seen before the next.
  const funded = () => Rx.firstValueFrom(wallet.state().pipe(
    Rx.filter((x) => x.isSynced && x.dust.balance(new Date()) >= FEE_BUDGET), Rx.timeout(20 * 60 * 1000)));
  log('waiting for DUST');
  state = await funded();
  log(`the operator has ${state.dust.balance(new Date())} SPECK of DUST`);

  // 2. Providers, recording what each proof and transaction took.
  let taken = {};
  let holder; // whose tokens the next transaction takes, if anyone's
  const { coinPublicKey, encryptionPublicKey } = state.shielded;
  const inner = httpClientProofProvider(PROOF_SERVER, zk, { timeout: PROOF_TIMEOUT });
  const node = createLedger9MidnightProvider((tx) => submit(wallet.adoptTransaction(tx.serialize(), 'Finalized')));
  const providers = {
    privateStateProvider: levelPrivateStateProvider({
      midnightDbName: join(DIR, 'midnight-level-db'),
      privateStateStoreName: 'tesseract-l2-private-state',
      signingKeyStoreName: 'tesseract-l2-signing-keys',
      privateStoragePasswordProvider: () => s.privateStatePassword,
      accountId: keys.keystore.getBech32Address().asString(),
    }),
    publicDataProvider: indexerPublicDataProvider(INDEXER, INDEXER_WS),
    zkConfigProvider: zk,
    proofProvider: {
      supportedEras: inner.supportedEras,
      proveTx: async (tx, config) => {
        const t0 = performance.now();
        const proven = await inner.proveTx(tx, config);
        taken.proveMs = Math.round(performance.now() - t0);
        return proven;
      },
    },
    walletProvider: createLedger9WalletProvider({
      getCoinPublicKey: () => coinPublicKey.toHexString(),
      getEncryptionPublicKey: () => encryptionPublicKey.toHexString(),
      balanceTx: async (tx, ttl = ttlOneHour()) => {
        await funded();
        if (!holder) {
          return wallet.finalizeRecipe(
            await wallet.balanceUnboundTransaction(wallet.adoptTransaction(tx.serialize(), 'Unbound'), { ttl }));
        }
        // The holder puts in the tokens and signs for them; the operator adds
        // only the DUST for the fee.
        const theirs = await holder.wallet.balanceUnboundTransaction(
          holder.wallet.adoptTransaction(tx.serialize(), 'Unbound'), { ttl, tokenKindsToBalance: ['unshielded'] });
        const signed = await holder.wallet.finalizeRecipe(
          await holder.wallet.signRecipe(theirs, (payload) => holder.keystore.signDataAsync(payload)));
        return wallet.finalizeRecipe(await wallet.balanceFinalizedTransaction(
          wallet.adoptTransaction(signed.serialize(), 'Finalized'), { ttl, tokenKindsToBalance: ['dust'] }));
      },
    }),
    midnightProvider: {
      supportedEras: node.supportedEras,
      submitTx: async (tx) => {
        taken.bytes = tx.serialize().length;
        return node.submitTx(tx);
      },
    },
    config: { networkId: 'preview', ttlSeconds: 3600 },
  };

  // 3. The withdrawal, as the layer 2 left it when its batch became final on
  // Cardano.
  const cardano = JSON.parse(readFileSync(here('../results/preprod-run.json'), 'utf8'));
  const l2 = cardano.toMidnight;
  if (!l2) throw new Error('nothing has left for Midnight yet: npm run preprod');
  const w = l2.withdrawals.find((x) => x.chain === 1);
  const receiverKeys = midnightKeys(s.midnightReceiver);
  if (w.dest !== receiverKeys.keystore.getAddress()) throw new Error('that withdrawal is not to the receiver');
  const ids = s.attestors.map((x) => pureCircuits.attestorId(unhex(x)));

  const RESULTS = here('../results/preview-run.json');
  const results = existsSync(RESULTS) ? JSON.parse(readFileSync(RESULTS, 'utf8')) : {
    note: 'Midnight Preview run of the Tesseract layer 2 exit. Test funds only. The three attestors are keys of one test run, not independent parties.',
    network: chain, rollup: cardano.policy, settlement: cardano.address, batch: l2.finalized, wdRoot: l2.wd_root, steps: [],
  };
  const step = async (what, call) => {
    if (results.steps.some((x) => x.what === what)) return undefined;
    taken = {};
    const r = await call();
    const p = r.deployTxData?.public ?? r.public;
    results.steps.push({
      what, txId: p.txId, txHash: p.txHash, blockHeight: p.blockHeight, status: p.status,
      feesSpeck: p.fees?.paidFees ?? p.fees, ...taken,
    });
    log(`${what}: ${p.txId} in block ${p.blockHeight}, ${JSON.stringify(taken)}`);
    if (p.contractAddress) results.contract = p.contractAddress;
    write('preview-run.json', results);
    return r;
  };
  const compiled = CompiledContract.make('tesseract_l2_exit', Contract).pipe(
    CompiledContract.withWitnesses(witnesses), CompiledContract.withCompiledFileAssets(MANAGED));
  await step('deploy', () => deployContract(providers, {
    compiledContract: compiled, privateStateId: 'nobody', initialPrivateState: { secret: hex(new Uint8Array(32)) },
    args: [...ids, 2n],
  }));
  const as = (privateStateId, secret) => findDeployedContract(providers, {
    contractAddress: results.contract, compiledContract: compiled, privateStateId, initialPrivateState: { secret },
  });
  for (const i of [0, 1]) {
    await step(`attestor ${i + 1} attests batch ${l2.finalized}`, async () =>
      (await as(`attestor-${i}`, s.attestors[i])).callTx.attest(BigInt(l2.finalized), unhex(l2.wd_root)));
  }
  // The operator knows no secret of the receiver's or the attestors' here.
  const nobody = await as('nobody', hex(new Uint8Array(32)));
  await step(`claim withdrawal ${w.index} for the receiver`, () => nobody.callTx.claim(...claimArgs(w)));
  try {
    await nobody.callTx.claim(...claimArgs(w));
    throw new Error('the contract paid twice');
  } catch (e) {
    if (!String(e).includes('already claimed')) throw e;
    results.claimingTwice = 'refused: already claimed';
  }

  // 4. What the chain says now, and what the receiver has.
  const onChain = async () => ledger((await providers.publicDataProvider.queryContractState(results.contract))
    .contractState.deserialize({ v9: ContractState }).data);
  let now = await onChain();
  if (now.batch !== BigInt(l2.finalized) || hex(now.withdrawalRoot) !== l2.wd_root || !now.claimed.member(BigInt(w.index)))
    throw new Error('the ledger does not show the claim');
  const receiver = await open('receiver', receiverKeys);
  const token = RT.rawTokenType(Uint8Array.from(Buffer.from('tesseract/l2/ada'.padEnd(32, '\0'))), results.contract);
  const holds = async (amount) => {
    const seen = await Rx.firstValueFrom(receiver.wallet.state().pipe(
      Rx.filter((x) => x.isSynced && (x.unshielded.balances[token] ?? 0n) === amount), Rx.timeout(5 * 60 * 1000)));
    log(`the receiver has ${amount} lovelace of the token, and ${seen.dust.balance(new Date())} DUST`);
    return {
      token, balance: amount,
      night: seen.unshielded.balances['0'.repeat(64)] ?? 0n,
      dust: seen.dust.balance(new Date()),
    };
  };

  // 5. The receiver gives 4 ada back, for a new account on the layer 2.
  const amount = 4_000_000n;
  if (!results.receiver) {
    results.receiver = await holds(BigInt(w.amount));
    write('preview-run.json', results);
  }
  holder = { wallet: receiver.wallet, keystore: receiverKeys.keystore };
  await step('the receiver gives 4 ada back', () => nobody.callTx.giveBack(unhex(l2.returnKey), amount));
  holder = undefined;
  results.receiverAfter = await holds(BigInt(w.amount) - amount);

  // 6. Attestors 1 and 3 sign what they read from the chain.
  now = await onChain();
  const index = 0;
  const entry = now.returns.lookup(BigInt(index));
  const back = { index, key: hex(entry.key), amount: Number(entry.amount) };
  if (now.returnCount !== 1n || back.key !== l2.returnKey || entry.amount !== amount)
    throw new Error('the ledger does not show the return');
  results.return = {
    ...back, sigs: s.attestors.map((x, i) => (i === 1 ? '-' : signReturn(x, results.rollup, back))),
  };
  results.finished = new Date().toISOString();
  write('preview-run.json', results);
  log('the return is signed: now `npm run preprod` again');
  await save();
  await wallet.stop();
  await receiver.wallet.stop();
  process.exit(0);
}
