// Measure proving cost with no wallet, no network and no fee: execute each
// circuit locally on the shared vectors, then prove its call with the local
// proof server (Midnight's proof server, ledger 9). Writes
// results/local-proving.json.
//
//     npm run compile            # with proving keys (no --skip-zk)
//     docker run ... proof-server:9.0.2   # on 127.0.0.1:6300
//     npm run prove-local
//
// This measures the proof a Preview transaction would carry. It does not
// submit anything; on-chain inclusion is measured by `npm run demo`.
import { mkdirSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import * as RT from '@midnight-ntwrk/compact-runtime';
import { httpClientProvingProvider } from '@midnightntwrk/midnight-js-http-client-proof-provider';
import { NodeZkConfigProvider } from '@midnightntwrk/midnight-js-node-zk-config-provider';
import { CONFIG } from './config.js';
import { MANAGED_DIR, loadContract, type DemoCircuit } from './contract.js';
import { caseNamed, loadVectors, unhex, verifyArgs } from './vectors.js';
import { newPrivateState, witnesses } from './witnesses.js';

const RUNS = Number(process.env.PROVE_RUNS ?? '3');
// Circuits to prove (default both); a circuit without proving keys is skipped.
const ONLY = (process.env.PROVE_CIRCUITS ?? 'registerPqKey,verifyWots').split(',');
const hasKeys = (c: DemoCircuit) => {
  try {
    return statSync(`${MANAGED_DIR}/keys/${c}.prover`).size > 0;
  } catch {
    return false;
  }
};
const T0 = Math.floor(Date.now() / 1000);
const COIN = '0'.repeat(64);

const { Contract, pureCircuits } = await loadContract();
const contract = new Contract(witnesses);
const addr = RT.sampleContractAddress();
const v = loadVectors();
const valid = caseNamed(v, 'valid');
const me = newPrivateState();
const id = pureCircuits.registrantId(me.registrantSecret);

let state: unknown = (await contract.initialState(RT.createConstructorContext(me, COIN), 0n)).currentContractState;
const run = async (circuit: DemoCircuit, time: number, ...args: unknown[]) => {
  const ctx = RT.createCircuitContext({
    circuitId: circuit, contractAddress: addr, coinPublicKeyOrZswapState: COIN,
    contractState: state as RT.ContractState, privateState: me, time,
  });
  const t0 = performance.now();
  const r = await contract.impureCircuits[circuit](ctx, ...args);
  const executeMs = performance.now() - t0;
  state = r.context.callContext.currentQueryContext.state;
  const pd = r.context.callProofDataTrace[0];
  const preimage = RT.proofDataIntoSerializedPreimage(pd.input, pd.output, pd.publicTranscript, pd.privateTranscriptOutputs, circuit);
  return { preimage, executeMs };
};

const zk = new NodeZkConfigProvider<DemoCircuit>(MANAGED_DIR);
const prover = httpClientProvingProvider(CONFIG.proofServer, zk, { timeout: 2 * 60 * 60 * 1000 });

const sizes = (dir: string) =>
  Object.fromEntries(readdirSync(dir).map((f) => [f, statSync(`${dir}/${f}`).size]));

const measure = async (circuit: DemoCircuit, preimage: Uint8Array, executeMs: number) => {
  await prover.check(preimage, circuit);
  const times: number[] = [];
  let proofBytes = 0;
  for (let i = 0; i < RUNS; i++) {
    const t0 = performance.now();
    const proof = await prover.prove(preimage, circuit);
    times.push(Math.round(performance.now() - t0));
    proofBytes = proof.length;
    console.log(`${circuit}: proof ${i + 1}/${RUNS} in ${times[i]} ms, ${proofBytes} bytes`);
  }
  return { executeMs: Math.round(executeMs), preimageBytes: preimage.length, proofBytes, proveMs: times };
};

// registerPqKey: activation at once (delay 0) so verifyWots can follow.
const want = (c: DemoCircuit) => ONLY.includes(c) && hasKeys(c);
const reg = await run('registerPqKey', T0, unhex(valid.key_commitment), 1n, BigInt(T0 + 10));
const regM = want('registerPqKey') ? await measure('registerPqKey', reg.preimage, reg.executeMs) : 'not proven (no keys or not selected)';
const ver = await run('verifyWots', T0 + 20, id, ...verifyArgs(v, valid));
const verM = want('verifyWots') ? await measure('verifyWots', ver.preimage, ver.executeMs) : 'not proven (no keys or not selected)';

const proofServerVersion = await (await fetch(`${CONFIG.proofServer}/version`)).text();
const out = {
  note: 'Local proving of the demo circuits with Midnight\'s proof server. No transaction was submitted.',
  measuredAt: new Date().toISOString(),
  proofServer: proofServerVersion.trim(),
  compiler: '0.37.0',
  machine: { cpus: (await import('node:os')).cpus().length, memGiB: Math.round((await import('node:os')).totalmem() / 2 ** 30) },
  registerPqKey: regM,
  verifyWots: verM,
  keyBytes: sizes(`${MANAGED_DIR}/keys`),
};
mkdirSync('results', { recursive: true });
writeFileSync('results/local-proving.json', JSON.stringify(out, null, 2) + '\n');
console.log(JSON.stringify(out, null, 2));
