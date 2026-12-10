// Measure proving cost with no wallet, no network and no fee: execute each
// circuit locally on the shared vectors, then prove its call with the local
// proof server (Midnight's proof server, ledger 9). Writes
// results/local-proving.json.
//
//     npm run compile            # with proving keys (no --skip-zk)
//     docker run ... proof-server:9.0.2   # on 127.0.0.1:6300
//     npm run prove-local
//
// With DEMO_VARIANT=split (npm run prove-local:split) it proves the split
// contract's circuits instead: registerPqKey, beginVerify, verifyChains for
// every group, and finishVerify; results/local-proving-split.json. With
// DEMO_VARIANT=field (npm run prove-local:field) it proves the field-hash
// contract's registerPqKey and verifyWotsField; results/local-proving-field.json.
//
// This measures the proof a Preview transaction would carry. It does not
// submit anything; on-chain inclusion is measured by `npm run demo`.
import { mkdirSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import * as RT from '@midnight-ntwrk/compact-runtime';
import { LargeFileZkConfigProvider } from './large-key-loader.js';
import { CONFIG } from './config.js';
import { largeKeyProvingProvider, selfTest } from './large-key-proving.js';
import { CIRCUITS, MANAGED_DIR, SUFFIX, VARIANT, VERIFY_CIRCUIT, loadContract, type DemoCircuit } from './contract.js';
import { caseNamed, loadVectors, splitArgs, unhex, verifyArgs } from './vectors.js';
import { newPrivateState, witnesses } from './witnesses.js';

const RUNS = Number(process.env.PROVE_RUNS ?? '3');
// Circuits to prove (default all); a circuit without proving keys is skipped.
const ONLY = process.env.PROVE_CIRCUITS ? process.env.PROVE_CIRCUITS.split(',') : [...CIRCUITS];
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

// NodeZkConfigProvider, except that prover keys over 2 GiB load too (F7).
const zk = new LargeFileZkConfigProvider<DemoCircuit>(MANAGED_DIR);
// Prover keys over 1 GiB cannot go through Midnight.js's request builder
// (F7); largeKeyProvingProvider builds those requests itself.
// PROVE_SPLICE_THRESHOLD_BYTES lowers the size from which requests are built
// that way (the Preview run uses 64 MiB).
const SPLICE_THRESHOLD = process.env.PROVE_SPLICE_THRESHOLD_BYTES ? Number(process.env.PROVE_SPLICE_THRESHOLD_BYTES) : undefined;
const prover = largeKeyProvingProvider(CONFIG.proofServer, zk, 2 * 60 * 60 * 1000, SPLICE_THRESHOLD);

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

// registerPqKey: activation at once (delay 0) so verification can follow.
const want = (c: DemoCircuit) => ONLY.includes(c) && hasKeys(c);
const SKIPPED = 'not proven (no keys or not selected)';
const measured: Record<string, unknown> = {};
const reg = await run('registerPqKey', T0, unhex(valid.key_commitment), 1n, BigInt(T0 + 10));
const km = await zk.get('registerPqKey');
// A small self-test only: WebAssembly memory never shrinks, so testing at
// 2^30 here would leave gigabytes held while the proof server needs them
// (`npm run selftest:large-key` runs the full-size test on its own).
const selfTestCases = selfTest(reg.preimage, { proverKey: km.proverKey, verifierKey: km.verifierKey, ir: km.zkir }, 64 * 2 ** 20);
console.log(`large-key request builder agrees with createProvingPayload on ${selfTestCases} key sizes`);
measured.registerPqKey = want('registerPqKey') ? await measure('registerPqKey', reg.preimage, reg.executeMs) : SKIPPED;
if (VARIANT !== 'split') {
  const ver = await run(VERIFY_CIRCUIT, T0 + 20, id, ...verifyArgs(v, valid));
  measured[VERIFY_CIRCUIT] = want(VERIFY_CIRCUIT) ? await measure(VERIFY_CIRCUIT, ver.preimage, ver.executeMs) : SKIPPED;
} else {
  // Every group is proven (they share one circuit, so their times should
  // agree); RUNS applies to group 0 only, the others are proven once.
  const { begin, groups } = splitArgs(v, valid);
  const b = await run('beginVerify', T0 + 20, id, ...begin);
  measured.beginVerify = want('beginVerify') ? await measure('beginVerify', b.preimage, b.executeMs) : SKIPPED;
  const gs: unknown[] = [];
  for (const [g, sigs] of groups.entries()) {
    const c = await run('verifyChains', T0 + 20, id, BigInt(g), sigs);
    if (!want('verifyChains')) gs.push(SKIPPED);
    else if (g === 0) gs.push(await measure('verifyChains', c.preimage, c.executeMs));
    else {
      const t0 = performance.now();
      const proof = await prover.prove(c.preimage, 'verifyChains');
      const ms = Math.round(performance.now() - t0);
      console.log(`verifyChains group ${g}: proof in ${ms} ms, ${proof.length} bytes`);
      gs.push({ executeMs: Math.round(c.executeMs), preimageBytes: c.preimage.length, proofBytes: proof.length, proveMs: [ms] });
    }
  }
  measured.verifyChains = gs;
  const f = await run('finishVerify', T0 + 20, id);
  measured.finishVerify = want('finishVerify') ? await measure('finishVerify', f.preimage, f.executeMs) : SKIPPED;
}

const proofServerVersion = await (await fetch(`${CONFIG.proofServer}/version`)).text();
const out = {
  note: 'Local proving of the demo circuits with Midnight\'s proof server. No transaction was submitted.',
  measuredAt: new Date().toISOString(),
  proofServer: proofServerVersion.trim(),
  compiler: '0.37.0',
  machine: { cpus: (await import('node:os')).cpus().length, memGiB: Math.round((await import('node:os')).totalmem() / 2 ** 30) },
  variant: VARIANT,
  largeKeyRequestBuilder: `byte-identical to createProvingPayload on ${selfTestCases} key sizes up to 64 MiB`,
  ...measured,
  keyBytes: sizes(`${MANAGED_DIR}/keys`),
};
mkdirSync('results', { recursive: true });
// A partial run (PROVE_CIRCUITS or a splice threshold) does not overwrite
// the full results.
const partial = process.env.PROVE_CIRCUITS || SPLICE_THRESHOLD !== undefined;
writeFileSync(`results/local-proving${SUFFIX}${partial ? '-partial' : ''}.json`, JSON.stringify(out, null, 2) + '\n');
console.log(JSON.stringify(out, null, 2));
