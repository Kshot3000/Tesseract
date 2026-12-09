// Run the compiled contract locally with compact-runtime: no network, no
// proofs, no wallet. Checks every rule of the contract against the shared
// vectors before anything is spent on Preview.
//
//     npm run compile && npm run simulate
//
// Block time is set explicitly for each call (seconds), so the activation
// delay can be tested without waiting.
import * as RT from '@midnight-ntwrk/compact-runtime';
import { loadContract } from './contract.js';
import { caseNamed, hex, loadVectors, unhex, verifyArgs, type VectorCase } from './vectors.js';
import { newPrivateState, witnesses, type DemoPrivateState } from './witnesses.js';

const DELAY = 60n;
const T0 = 1_800_000_000; // an arbitrary block time, in seconds
const COIN = '0'.repeat(64);

const { Contract, ledger, pureCircuits } = await loadContract();
const contract = new Contract(witnesses);
const addr = RT.sampleContractAddress();
const v = loadVectors();

let failures = 0;
const check = (ok: boolean, what: string) => {
  console.log(`${ok ? 'ok  ' : 'FAIL'}  ${what}`);
  if (!ok) failures++;
};

// One contract, one ledger state threaded through the calls.
const alice: DemoPrivateState = newPrivateState();
const mallory: DemoPrivateState = newPrivateState();
const ctor = await contract.initialState(RT.createConstructorContext(alice, COIN), DELAY);
let state: unknown = ctor.currentContractState;

const call = async (who: DemoPrivateState, circuit: string, time: number, ...args: unknown[]) => {
  const ctx = RT.createCircuitContext({
    circuitId: circuit,
    contractAddress: addr,
    coinPublicKeyOrZswapState: COIN,
    contractState: state as RT.ContractState,
    privateState: who,
    time,
  });
  const r = await contract.impureCircuits[circuit](ctx, ...args);
  state = r.context.callContext.currentQueryContext.state;
  return r;
};

const rejects = async (what: string, msg: string, f: () => Promise<unknown>) => {
  const before = state;
  try {
    await f();
    check(false, `${what}: was accepted`);
  } catch (e) {
    check(String(e).includes(msg), `${what}: refused (${msg})`);
  }
  state = before;
};

const L = () => ledger(state);
const aliceId: Uint8Array = pureCircuits.registrantId(alice.registrantSecret);
const valid = caseNamed(v, 'valid');
const second = caseNamed(v, 'valid-second-key');
const kc = (c: VectorCase) => unhex(c.key_commitment);

// The contract's pure circuits compute the Rust reference's values.
const ps = unhex(v.pub_seed);
for (const c of v.cases) {
  const digest = pureCircuits.messageDigest(ps, BigInt(c.period), BigInt(c.offset), unhex(c.message));
  check(hex(digest) === c.digest, `messageDigest matches the Rust reference (${c.name})`);
  const pk = pureCircuits.impliedPublicKey(ps, BigInt(c.layer), BigInt(c.period), BigInt(c.offset), digest, verifyArgs(v, c)[5]);
  check((hex(pk) === c.public_key) === c.valid, `impliedPublicKey ${c.valid ? 'is' : 'is not'} the key (${c.name})`);
}
check(hex(pureCircuits.keyCommitment(ps, unhex(valid.public_key))) === valid.key_commitment, 'keyCommitment matches the Rust reference');

// Registration: a future notBefore is required; the key is pending until
// notBefore + DELAY.
await rejects('register with notBefore in the past', 'notBefore must be later', () =>
  call(alice, 'registerPqKey', T0, kc(valid), 1n, BigInt(T0 - 1)));
await call(alice, 'registerPqKey', T0, kc(valid), 1n, BigInt(T0 + 10));
check(hex(L().lastRegistrant) === hex(aliceId), 'registration recorded under the registrant id');
const activeAt = T0 + 10 + Number(DELAY);
await rejects('verify before activation', 'no active key yet', () =>
  call(alice, 'verifyWots', activeAt - 1, aliceId, ...verifyArgs(v, valid)));
await rejects('re-register with the same counter', 'counter must exceed the pending', () =>
  call(alice, 'registerPqKey', T0 + 1, kc(second), 1n, BigInt(T0 + 20)));

// Verification after activation.
const t1 = activeAt + 1;
for (const name of ['tampered-signature', 'wrong-message', 'wrong-offset']) {
  await rejects(`verify ${name}`, 'does not verify', () =>
    call(alice, 'verifyWots', t1, aliceId, ...verifyArgs(v, caseNamed(v, name))));
}
await rejects('verify under an unknown registrant', 'unknown registrant', () =>
  call(mallory, 'verifyWots', t1, pureCircuits.registrantId(mallory.registrantSecret), ...verifyArgs(v, valid)));
await call(alice, 'verifyWots', t1, aliceId, ...verifyArgs(v, valid));
check(L().verifications === 1n, 'a valid signature verifies');
check(hex(L().lastDigest) === valid.digest, 'the ledger records the signed digest');
check(hex(L().lastMessage) === valid.message, 'the ledger records the message');
await call(alice, 'verifyWots', t1, aliceId, ...verifyArgs(v, valid));
check(L().verifications === 2n, 'the same signature verifies again (same digest)');
// A genuine signature by the same one-time key on a second message: the
// reuse that lets anyone forge, refused because the key has signed already.
await rejects('verify a second message under the same one-time key', 'already signed a different digest', () =>
  call(alice, 'verifyWots', t1, aliceId, ...verifyArgs(v, caseNamed(v, 'reuse-same-key'))));

// Rotation: a higher counter replaces the key after the delay; the old key
// stays current until then.
await call(alice, 'registerPqKey', t1, kc(second), 2n, BigInt(t1 + 10));
await call(alice, 'verifyWots', t1 + 5, aliceId, ...verifyArgs(v, valid));
check(L().verifications === 3n, 'the old key stays current while the new one is pending');
const t2 = t1 + 10 + Number(DELAY) + 1;
await rejects('verify under the replaced key', 'does not verify', () =>
  call(alice, 'verifyWots', t2, aliceId, ...verifyArgs(v, valid)));
await call(alice, 'verifyWots', t2, aliceId, ...verifyArgs(v, second));
check(L().verifications === 4n, 'the new key is current after the delay');
await rejects('register a lower counter than the current', 'counter must exceed the current', () =>
  call(alice, 'registerPqKey', t2, kc(valid), 2n, BigInt(t2 + 10)));

if (failures) {
  console.error(`${failures} check(s) failed`);
  process.exit(1);
}
console.log('all contract rules hold in local execution');
