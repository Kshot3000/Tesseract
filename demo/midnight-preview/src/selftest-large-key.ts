// Full-size check of the large-key request builder (src/large-key-proving.ts):
// byte-identical to Midnight.js's createProvingPayload on stand-in keys up to
// 2^30 bytes, the smallest length in the big-integer encoding that keys over
// 1 GiB use. Run on its own: it grows WebAssembly memory by several GiB.
//
//     npm run compile:split && npm run selftest:large-key
import * as RT from '@midnight-ntwrk/compact-runtime';
import { NodeZkConfigProvider } from '@midnightntwrk/midnight-js-node-zk-config-provider';
import { MANAGED_DIR, loadContract } from './contract.js';
import { LARGE_KEY_BYTES, selfTest } from './large-key-proving.js';
import { caseNamed, loadVectors, unhex } from './vectors.js';
import { newPrivateState, witnesses } from './witnesses.js';

/** A registerPqKey proof preimage from the compiled contract. */
export const contractPreimage = async (): Promise<Uint8Array> => {
  const { Contract } = await loadContract();
  const contract = new Contract(witnesses);
  const me = newPrivateState();
  const COIN = '0'.repeat(64);
  const T0 = Math.floor(Date.now() / 1000);
  const state = (await contract.initialState(RT.createConstructorContext(me, COIN), 0n)).currentContractState;
  const ctx = RT.createCircuitContext({
    circuitId: 'registerPqKey', contractAddress: RT.sampleContractAddress(), coinPublicKeyOrZswapState: COIN,
    contractState: state, privateState: me, time: T0,
  });
  const r = await contract.impureCircuits.registerPqKey(ctx, unhex(caseNamed(loadVectors(), 'valid').key_commitment), 1n, BigInt(T0 + 10));
  const pd = r.context.callProofDataTrace[0];
  return RT.proofDataIntoSerializedPreimage(pd.input, pd.output, pd.publicTranscript, pd.privateTranscriptOutputs, 'registerPqKey');
};

/** The self-test, on a registerPqKey preimage from the compiled contract. */
export const selfTestOnContract = async (maxBytes = LARGE_KEY_BYTES): Promise<number> => {
  const preimage = await contractPreimage();
  const km = await new NodeZkConfigProvider<string>(MANAGED_DIR).get('registerPqKey');
  return selfTest(preimage, { proverKey: km.proverKey, verifierKey: km.verifierKey, ir: km.zkir }, maxBytes);
};

if (process.argv[1]?.endsWith('selftest-large-key.ts')) {
  const n = await selfTestOnContract();
  console.log(`large-key request builder: byte-identical to createProvingPayload on ${n} key sizes up to 2^30 bytes`);
}
