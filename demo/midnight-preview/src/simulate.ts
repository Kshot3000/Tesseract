// Run the compiled contract locally with compact-runtime: no network, no
// proofs, no wallet. Checks every rule of the contract against the shared
// vectors before anything is spent on Preview.
//
//     npm run compile && npm run simulate
//     npm run compile:split && npm run simulate:split
//     npm run compile:field && npm run vectors:field && npm run simulate:field
//     npm run compile:tree && npm run vectors:tree && npm run simulate:tree
//
// The split variant runs every verification as beginVerify, 12 x
// verifyChains and finishVerify, and adds checks of its own (sessions,
// groups).
//
// Block time is set explicitly for each call (seconds), so the activation
// delay can be tested without waiting.
import * as RT from '@midnight-ntwrk/compact-runtime';
import { VARIANT, VERIFY_CIRCUIT, loadContract } from './contract.js';
import { caseNamed, hex, loadVectors, splitArgs, unhex, verifyArgs, type VectorCase } from './vectors.js';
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

// Verify case `c` under `registrant`: one verifyWots call, or the
// 14 calls of the split contract.
const verify = async (who: DemoPrivateState, time: number, registrant: Uint8Array, c: VectorCase) => {
  if (VARIANT !== 'split') return call(who, VERIFY_CIRCUIT, time, registrant, ...verifyArgs(v, c));
  const { begin, groups } = splitArgs(v, c);
  await call(who, 'beginVerify', time, registrant, ...begin);
  for (const [g, sigs] of groups.entries()) await call(who, 'verifyChains', time, registrant, BigInt(g), sigs);
  return call(who, 'finishVerify', time, registrant);
};
const aliceId: Uint8Array = pureCircuits.registrantId(alice.registrantSecret);
const valid = caseNamed(v, 'valid');
const second = caseNamed(v, 'valid-second-key');
const kc = (c: VectorCase) => unhex(c.key_commitment);

// The contract's pure circuits compute the reference's values (the Rust
// reference; for the field variant, src/wots-field.ts, which
// vectors-field.ts checks circuit by circuit).
const ps = unhex(v.pub_seed);
if (VARIANT === 'field' || VARIANT === 'tree') {
  for (const c of v.cases) {
    const digest = pureCircuits.messageDigest(ps, BigInt(c.period), BigInt(c.offset), unhex(c.message));
    check(hex(digest) === c.digest, `messageDigest matches the Rust reference (${c.name})`);
    let root: bigint | undefined = pureCircuits.fhImpliedPublicKey(ps, BigInt(c.layer), BigInt(c.period), BigInt(c.offset), digest, verifyArgs(v, c)[5]);
    if (VARIANT === 'tree') {
      try {
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        root = pureCircuits.fhRootFromPath(ps, BigInt(c.layer), BigInt(c.period), root, BigInt(c.offset), (verifyArgs(v, c) as any)[6]);
      } catch {
        root = undefined;
      }
    }
    check((root?.toString() === c.public_key) === c.valid, `the implied ${VARIANT === 'tree' ? 'root' : 'key'} ${c.valid ? 'is' : 'is not'} the key (${c.name})`);
  }
  check(hex(pureCircuits.fhKeyCommitment(ps, BigInt(valid.public_key))) === valid.key_commitment, 'fhKeyCommitment matches the reference');
} else for (const c of v.cases) {
  const digest = pureCircuits.messageDigest(ps, BigInt(c.period), BigInt(c.offset), unhex(c.message));
  check(hex(digest) === c.digest, `messageDigest matches the Rust reference (${c.name})`);
  const pk = pureCircuits.impliedPublicKey(ps, BigInt(c.layer), BigInt(c.period), BigInt(c.offset), digest, verifyArgs(v, c)[5]);
  check((hex(pk) === c.public_key) === c.valid, `impliedPublicKey ${c.valid ? 'is' : 'is not'} the key (${c.name})`);
}
if (VARIANT !== 'field' && VARIANT !== 'tree') check(hex(pureCircuits.keyCommitment(ps, unhex(valid.public_key))) === valid.key_commitment, 'keyCommitment matches the Rust reference');

// Registration: a future notBefore is required; the key is pending until
// notBefore + DELAY.
await rejects('register with notBefore in the past', 'notBefore must be later', () =>
  call(alice, 'registerPqKey', T0, kc(valid), 1n, BigInt(T0 - 1)));
await call(alice, 'registerPqKey', T0, kc(valid), 1n, BigInt(T0 + 10));
check(hex(L().lastRegistrant) === hex(aliceId), 'registration recorded under the registrant id');
const activeAt = T0 + 10 + Number(DELAY);
await rejects('verify before activation', 'no active key yet', () =>
  verify(alice, activeAt - 1, aliceId, valid));
await rejects('re-register with the same counter', 'counter must exceed the pending', () =>
  call(alice, 'registerPqKey', T0 + 1, kc(second), 1n, BigInt(T0 + 20)));

// Verification after activation.
const t1 = activeAt + 1;
for (const name of ['tampered-signature', 'wrong-message', 'wrong-offset']) {
  await rejects(`verify ${name}`, 'does not verify', () =>
    verify(alice, t1, aliceId, caseNamed(v, name)));
}
await rejects('verify under an unknown registrant', 'unknown registrant', () =>
  verify(mallory, t1, pureCircuits.registrantId(mallory.registrantSecret), valid));
await verify(alice, t1, aliceId, valid);
check(L().verifications === 1n, 'a valid signature verifies');
check(hex(L().lastDigest) === valid.digest, 'the ledger records the signed digest');
check(hex(L().lastMessage) === valid.message, 'the ledger records the message');
await verify(alice, t1, aliceId, valid);
check(L().verifications === 2n, 'the same signature verifies again (same digest)');
// A genuine signature by the same one-time key on a second message: the
// reuse that lets anyone forge, refused because the key has signed already.
await rejects('verify a second message under the same one-time key', 'already signed a different digest', () =>
  verify(alice, t1, aliceId, caseNamed(v, 'reuse-same-key')));

// Rotation: a higher counter replaces the key after the delay; the old key
// stays current until then.
await call(alice, 'registerPqKey', t1, kc(second), 2n, BigInt(t1 + 10));
await verify(alice, t1 + 5, aliceId, valid);
check(L().verifications === 3n, 'the old key stays current while the new one is pending');
const t2 = t1 + 10 + Number(DELAY) + 1;
await rejects('verify under the replaced key', 'does not verify', () =>
  verify(alice, t2, aliceId, valid));
await verify(alice, t2, aliceId, second);
check(L().verifications === 4n, 'the new key is current after the delay');
await rejects('register a lower counter than the current', 'counter must exceed the current', () =>
  call(alice, 'registerPqKey', t2, kc(valid), 2n, BigInt(t2 + 10)));

// Split-only rules: sessions belong to their caller, every group must be
// verified before finishing, and finishing closes the session.
if (VARIANT === 'split') {
  const t3 = t2 + 1;
  const { begin, groups } = splitArgs(v, second);
  await call(alice, 'beginVerify', t3, aliceId, ...begin);
  for (const g of [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]) await call(alice, 'verifyChains', t3, aliceId, BigInt(g), groups[g]);
  await rejects('finish with a chain group unverified', 'has not been verified yet', () =>
    call(alice, 'finishVerify', t3, aliceId));
  await rejects('verify a chain group that does not exist', 'no such chain group', () =>
    call(alice, 'verifyChains', t3, aliceId, 12n, groups[11]));
  await rejects("write a group of another caller's session", 'no open session', () =>
    call(mallory, 'verifyChains', t3, aliceId, 11n, groups[11]));
  await rejects("finish another caller's session", 'no open session', () =>
    call(mallory, 'finishVerify', t3, aliceId));
  // A wrong value in one group: the group is accepted (a circuit cannot know
  // the right end on its own), and finishVerify refuses the whole signature.
  const flip = (gr: Uint8Array[], slot: number) =>
    gr.map((x, j) => (j === slot ? Uint8Array.from(x, (b, i) => (i === 0 ? b ^ 1 : b)) : x));
  await call(alice, 'verifyChains', t3, aliceId, 11n, flip(groups[11], 0));
  await rejects('finish with a tampered chain value', 'does not verify', () => call(alice, 'finishVerify', t3, aliceId));
  // The padding slot (chain 35, which does not exist) takes no part.
  await call(alice, 'verifyChains', t3, aliceId, 11n, flip(groups[11], 2));
  await call(alice, 'finishVerify', t3, aliceId);
  check(L().verifications === 5n, 'a session completes once every group holds the right ends');
  check(L().sessions.size() === 0n && L().groups.size() === 0n, 'finishing closes the session and removes its groups');
  await rejects('finish a closed session', 'no open session', () => call(alice, 'finishVerify', t3, aliceId));
}

// Tree-only rules: one registration covers every leaf of its tree, each
// leaf signs one digest, and the path must lead from the offset's leaf to
// the registered root.
if (VARIANT === 'tree') {
  const t3 = t2 + 1;
  await call(alice, 'registerPqKey', t3, kc(valid), 3n, BigInt(t3 + 10));
  const t4 = t3 + 10 + Number(DELAY) + 1;
  await verify(alice, t4, aliceId, caseNamed(v, 'valid-other-leaf'));
  check(L().verifications === 5n, 'a second leaf of a registered tree verifies, with no new registration');
  await verify(alice, t4, aliceId, valid);
  check(L().verifications === 6n, "the first leaf's signature still verifies (same digest)");
  await rejects('a second digest on a used leaf, after rotating back', 'already signed a different digest', () =>
    verify(alice, t4, aliceId, caseNamed(v, 'reuse-same-key')));
  await rejects('verify with a wrong sibling in the path', 'does not verify', () =>
    verify(alice, t4, aliceId, caseNamed(v, 'wrong-path')));
  await rejects("verify with parent indices that do not follow from the offset", 'path does not match the index', () =>
    verify(alice, t4, aliceId, caseNamed(v, 'path-index-mismatch')));
}

if (failures) {
  console.error(`${failures} check(s) failed`);
  process.exit(1);
}
console.log('all contract rules hold in local execution');
