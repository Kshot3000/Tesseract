// The Preview run: deploy the contract, register a WOTS+ key commitment,
// wait out the activation delay, verify a WOTS+ signature on chain, and
// record what it cost. Midnight Preview only; test funds only.
//
//     WALLET_MNEMONIC=... PRIVATE_STATE_PASSWORD=... npm run demo
//
// Both variables are secrets: supply them from a secret store, never from
// a file in this repository. The script never prints or writes either.
// Results go to results/preview-run.json: transaction ids, block heights,
// proof times and transaction sizes; no key, seed or wallet address.
//
// Follows Midnight's "Run a wallet in Node.js" and "Deploy and operate a
// contract" guides (Midnight.js 6.0.0, wallet SDK 2.0.1).
import { mkdirSync, writeFileSync } from 'node:fs';
import * as Rx from 'rxjs';
import { deployContract, findDeployedContract } from '@midnightntwrk/midnight-js-contracts';
import { indexerPublicDataProvider } from '@midnightntwrk/midnight-js-indexer-public-data-provider';
import { levelPrivateStateProvider } from '@midnightntwrk/midnight-js-level-private-state-provider';
import { LargeFileZkConfigProvider } from './large-key-loader.js';
import { CompiledContract } from '@midnightntwrk/midnight-js-protocol/v9/compact-js';
import { ContractState } from '@midnightntwrk/midnight-js-protocol/v9/compact-runtime';
import {
  createLedger9MidnightProvider,
  createLedger9WalletProvider,
  type MidnightProviders,
} from '@midnightntwrk/midnight-js-types';
import { ttlOneHour } from '@midnightntwrk/midnight-js-utils';
import { CONFIG, EXPLORERS, NETWORK_ID, assertPreview } from './config.js';
import { CIRCUITS, CONTRACT_NAME, MANAGED_DIR, SUFFIX, VARIANT, VERIFY_CIRCUIT, loadContract, type DemoCircuit } from './contract.js';
import { deriveWalletKeys, readSeed } from './keys.js';
import { largeKeyProofProvider } from './large-key-proving.js';
import { selfTestOnContract } from './selftest-large-key.js';
import { mark, recordingMidnightProvider, since, timedProofProvider } from './measure.js';
import { caseNamed, hex, loadVectors, splitArgs, unhex, verifyArgs } from './vectors.js';
import { buildWallet, loadWalletState, saveWalletState, submitWithRetry, walletStateFile } from './wallet.js';
import { newPrivateState, witnesses } from './witnesses.js';

const ACTIVATION_DELAY = BigInt(process.env.ACTIVATION_DELAY_SECONDS ?? '60');
// notBefore must still be later than the block time when the registration
// lands, so it leads the wall clock by enough to cover proving and inclusion.
const NOT_BEFORE_LEAD = Number(process.env.NOT_BEFORE_LEAD_SECONDS ?? '600');
const FEE_BUDGET = BigInt(process.env.FEE_BUDGET_SPECK ?? '5000000000000000'); // 5 DUST
const PROOF_TIMEOUT_MS = Number(process.env.PROOF_TIMEOUT_MS ?? String(60 * 60 * 1000));
const PRIVATE_STATE_ID = 'tesseractWotsDemo';
const LARGE_KEY_THRESHOLD = 64 * 2 ** 20;

const password = process.env.PRIVATE_STATE_PASSWORD;
if (!password) throw new Error('Set PRIVATE_STATE_PASSWORD (a secret, at least 16 characters).');

const log = (s: string) => console.log(`[${new Date().toISOString()}] ${s}`);
const nowSeconds = () => Math.floor(Date.now() / 1000);
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

await assertPreview();
log('node reports chain "Midnight Preview"');
log(`large-key request builder agrees with createProvingPayload on ${await selfTestOnContract(LARGE_KEY_THRESHOLD)} key sizes`);

// 1. Wallet: the existing Preview wallet, from the environment secret.
const keys = deriveWalletKeys(readSeed());
const { unshieldedKeystore } = keys;
const stateFile = walletStateFile(keys);
const wallet = await buildWallet(keys, await loadWalletState(stateFile));
let state = await wallet.waitForSyncedState();
log('wallet synced');

// 2. DUST for fees: register any unregistered tNIGHT, then wait for enough.
const unregistered = state.unshielded.availableCoins.filter((c) => c.meta?.registeredForDustGeneration !== true);
if (unregistered.length > 0) {
  const { fee } = await wallet.estimateRegistration(unregistered);
  await wallet.waitForGeneratedDust(unregistered, fee);
  const recipe = await wallet.registerNightUtxosForDustGeneration(
    unregistered,
    unshieldedKeystore.getPublicKey(),
    (payload) => unshieldedKeystore.signDataAsync(payload),
  );
  await submitWithRetry(wallet, await wallet.finalizeRecipe(recipe));
  log(`registered ${unregistered.length} tNIGHT UTXO(s) for DUST generation`);
}
log(`waiting for ${FEE_BUDGET} SPECK of DUST`);
state = await Rx.firstValueFrom(
  wallet.state().pipe(
    Rx.filter((s) => s.isSynced),
    Rx.filter((s) => s.dust.balance(new Date()) >= FEE_BUDGET),
  ),
);
log(`DUST balance ${state.dust.balance(new Date())} SPECK`);

// 3. Providers, with proof timing and transaction-size recording.
const { coinPublicKey, encryptionPublicKey } = state.shielded;
const walletProvider = createLedger9WalletProvider({
  getCoinPublicKey: () => coinPublicKey.toHexString(),
  getEncryptionPublicKey: () => encryptionPublicKey.toHexString(),
  balanceTx: async (tx, ttl = ttlOneHour()) => {
    const unbound = wallet.adoptTransaction(tx.serialize(), 'Unbound');
    const recipe = await wallet.balanceUnboundTransaction(unbound, { ttl });
    return await wallet.finalizeRecipe(recipe);
  },
});
const midnightProvider = recordingMidnightProvider(
  createLedger9MidnightProvider((tx) => submitWithRetry(wallet, wallet.adoptTransaction(tx.serialize(), 'Finalized'))),
);
// NodeZkConfigProvider, except that prover keys over 2 GiB load too (F7).
const zkConfigProvider = new LargeFileZkConfigProvider<DemoCircuit>(MANAGED_DIR);
const providers: MidnightProviders<DemoCircuit> = {
  privateStateProvider: levelPrivateStateProvider({
    privateStateStoreName: 'tesseract-wots-private-state',
    signingKeyStoreName: 'tesseract-wots-signing-keys',
    privateStoragePasswordProvider: () => password,
    accountId: unshieldedKeystore.getBech32Address().asString(),
  }),
  publicDataProvider: indexerPublicDataProvider(CONFIG.indexerHttpUrl, CONFIG.indexerWsUrl),
  zkConfigProvider,
  // Requests for prover keys of 64 MiB or more are built outside
  // WebAssembly (F7), after a check that the result is byte-identical to
  // Midnight.js's own.
  proofProvider: timedProofProvider(
    largeKeyProofProvider(CONFIG.proofServer, zkConfigProvider, PROOF_TIMEOUT_MS, LARGE_KEY_THRESHOLD),
  ),
  walletProvider,
  midnightProvider,
  config: { networkId: NETWORK_ID, ttlSeconds: 3600 },
};

// 4. The contract: deploy a fresh instance, or attach to CONTRACT_ADDRESS
// (to resume a run whose registration already landed).
const { Contract, ledger, pureCircuits } = await loadContract();
// The module is loaded at run time (src/contract.ts), so its precise types
// are not known here; the compiled code checks arguments itself.
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const compiledContract: any = CompiledContract.make(CONTRACT_NAME, Contract).pipe(
  // eslint-disable-next-line @typescript-eslint/no-explicit-any

  CompiledContract.withWitnesses(witnesses as any),
  CompiledContract.withCompiledFileAssets(MANAGED_DIR),
);
const results: Record<string, unknown> = {
  note: `Midnight Preview testnet run of demo/midnight-preview. Proves Tesseract WOTS+ (${VARIANT === 'field' || VARIANT === 'tree' ? `field-hash instance${VARIANT === 'tree' ? ', a tree of 2^10 one-time keys' : ''}: hashes over transientHash, which is not guaranteed to persist between Midnight upgrades` : 'SHA-256 instance'}) executes on Midnight; does not deploy Tesseract consensus.`,
  network: NETWORK_ID,
  chain: 'Midnight Preview',
  started: new Date().toISOString(),
  activationDelaySeconds: Number(ACTIVATION_DELAY),
  variant: VARIANT,
  contract: CONTRACT_NAME,
  circuits: CIRCUITS,
  explorers: EXPLORERS,
};
const record = (what: string, tx: { txId: string; txHash: string; blockHeight: number; blockTimestamp: number; status: unknown }, m: readonly [number, number]) => {
  results[what] = { txId: tx.txId, txHash: tx.txHash, blockHeight: tx.blockHeight, blockTimestamp: tx.blockTimestamp, status: tx.status, ...since(m) };
  log(`${what}: tx ${tx.txId} in block ${tx.blockHeight} (${JSON.stringify(since(m))})`);
};
const RESULTS_FILE = `results/preview-run${SUFFIX}.json`;
const save = () => {
  mkdirSync('results', { recursive: true });
  writeFileSync(RESULTS_FILE, JSON.stringify(results, (_, x) => (typeof x === 'bigint' ? x.toString() : x), 2) + '\n');
};

// eslint-disable-next-line @typescript-eslint/no-explicit-any
let contract: any;
if (process.env.CONTRACT_ADDRESS) {
  contract = await findDeployedContract(providers, {
    contractAddress: process.env.CONTRACT_ADDRESS,
    compiledContract,
    privateStateId: PRIVATE_STATE_ID,
  });
  log(`attached to ${process.env.CONTRACT_ADDRESS}`);
} else {
  const m = mark();
  contract = await deployContract(providers, {
    compiledContract,
    privateStateId: PRIVATE_STATE_ID,
    initialPrivateState: newPrivateState(),
    args: [ACTIVATION_DELAY],
  });
  record('deploy', contract.deployTxData.public, m);
}
const contractAddress: string = contract.deployTxData.public.contractAddress;
results.contractAddress = contractAddress;
save();

const readLedger = async () => {
  const s = await providers.publicDataProvider.queryContractState(contractAddress);
  return ledger(s!.contractState.deserialize({ v9: ContractState }).data);
};
const privateState = await providers.privateStateProvider.forContract(contractAddress).get(PRIVATE_STATE_ID);
if (!privateState) throw new Error('no private state for this contract on this machine');
const id: Uint8Array = pureCircuits.registrantId((privateState as { registrantSecret: Uint8Array }).registrantSecret);
results.registrantId = hex(id);

// 5. Registration of the "valid" vector's one-time key commitment.
const v = loadVectors();
const valid = caseNamed(v, 'valid');
const commitment = unhex(valid.key_commitment);
let ledgerNow = await readLedger();
const existing = ledgerNow.keys.member(id) ? ledgerNow.keys.lookup(id) : undefined;
let activatesAt: number;
if (existing && (hex(existing.pending) === valid.key_commitment || hex(existing.current) === valid.key_commitment)) {
  activatesAt = hex(existing.current) === valid.key_commitment ? 0 : Number(existing.pendingActivatesAt);
  log('key commitment already registered for this registrant');
} else {
  const counter = existing ? (existing.hasPending ? existing.pendingCounter : existing.currentCounter) + 1n : 1n;
  const notBefore = BigInt(nowSeconds() + NOT_BEFORE_LEAD);
  const m = mark();
  const reg = await contract.callTx.registerPqKey(commitment, counter, notBefore);
  record('registerPqKey', reg.public, m);
  activatesAt = Number(notBefore + ACTIVATION_DELAY);
}
results.keyActivatesAt = activatesAt;
save();

// 6. Wait out the activation delay (block time, with a margin).
while (nowSeconds() < activatesAt + 30) {
  log(`key activates at ${new Date(activatesAt * 1000).toISOString()}; waiting`);
  await sleep(Math.min(60_000, (activatesAt + 30 - nowSeconds()) * 1000));
}
// 7. Once the key is active, a tampered signature is refused before
// anything is proven or paid: the signature check's assertion fails in
// local execution. (Checked earlier, it would be refused by the activation
// rule instead.) In the split contract a tampered chain value is only
// caught by finishVerify, after 13 paid transactions, so this run does not
// spend them; `npm run simulate:split` checks that refusal.
if (VARIANT !== 'split') {
  try {
    await contract.callTx[VERIFY_CIRCUIT](id, ...verifyArgs(v, caseNamed(v, 'tampered-signature')));
    results.tamperedSignature = 'ACCEPTED (unexpected)';
  } catch (e) {
    results.tamperedSignature = `refused locally: ${String(e).slice(0, 200)}`;
  }
} else {
  results.tamperedSignature = 'not submitted in the split run: finishVerify refuses it (npm run simulate:split)';
}
log(`tampered signature: ${results.tamperedSignature}`);

// 8. Verify.
if (VARIANT !== 'split') {
  const m = mark();
  const ver = await contract.callTx[VERIFY_CIRCUIT](id, ...verifyArgs(v, valid));
  record(VERIFY_CIRCUIT, ver.public, m);
  if (VARIANT === 'tree') {
    // A second leaf of the same tree: a second signature, no new registration.
    save();
    const m2 = mark();
    const other = await contract.callTx[VERIFY_CIRCUIT](id, ...verifyArgs(v, caseNamed(v, 'valid-other-leaf')));
    record(`${VERIFY_CIRCUIT}[second leaf]`, other.public, m2);
  }
} else {
  // 14 transactions. A resumed run (CONTRACT_ADDRESS) continues an open
  // session on the same digest and skips the groups already verified.
  const { begin, groups } = splitArgs(v, valid);
  const sid: Uint8Array = pureCircuits.sessionId(id, id);
  ledgerNow = await readLedger();
  const open = ledgerNow.sessions.member(sid) && hex(ledgerNow.sessions.lookup(sid).digest) === valid.digest;
  if (open) {
    log('resuming the open verification session');
  } else {
    const m = mark();
    const b = await contract.callTx.beginVerify(id, ...begin);
    record('beginVerify', b.public, m);
    save();
  }
  for (const [g, sigs] of groups.entries()) {
    ledgerNow = await readLedger();
    const gk: Uint8Array = pureCircuits.groupKey(sid, BigInt(g));
    if (open && ledgerNow.groups.member(gk) && ledgerNow.groups.lookup(gk).done) {
      log(`group ${g} already verified`);
      continue;
    }
    const m = mark();
    const c = await contract.callTx.verifyChains(id, BigInt(g), sigs);
    record(`verifyChains[${g}]`, c.public, m);
    save();
  }
  const m = mark();
  const f = await contract.callTx.finishVerify(id);
  record('finishVerify', f.public, m);
}
ledgerNow = await readLedger();
results.ledgerAfter = {
  verifications: ledgerNow.verifications,
  lastDigest: hex(ledgerNow.lastDigest),
  lastMessage: hex(ledgerNow.lastMessage),
  expectedDigest: VARIANT === 'tree' ? caseNamed(v, 'valid-other-leaf').digest : valid.digest,
};
results.finished = new Date().toISOString();
save();
log(`done: ${RESULTS_FILE}`);

await wallet.waitForSyncedState();
await saveWalletState(wallet, stateFile);
await wallet.stop();
