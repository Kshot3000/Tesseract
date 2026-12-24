// Run the compiled exit contract locally with compact-runtime, against the
// layer 2 state the Rust reference built (vectors/exit.json): no network, no
// proofs, no wallet.
//
//     npm run compile && npm run simulate
import { readFileSync } from 'node:fs';
import { returnDigest } from './return.mjs';
import * as RT from '@midnight-ntwrk/compact-runtime';
import { Contract, ledger, pureCircuits } from '../managed/exit/contract/index.js';

const v = JSON.parse(readFileSync(new URL('../vectors/exit.json', import.meta.url)));
const unhex = (s) => Uint8Array.from(Buffer.from(s, 'hex'));
const hex = (b) => Buffer.from(b).toString('hex');
const COIN = '0'.repeat(64);

let failures = 0;
const check = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'FAIL'}  ${what}`);
  if (!ok) failures++;
};

const secrets = [1, 2, 3, 4].map((n) => new Uint8Array(32).fill(n));
const ids = secrets.map((s) => pureCircuits.attestorId(s));
const contract = new Contract({
  attestorSecret: ({ privateState }) => [privateState, privateState],
});
const deploy = async (...args) =>
  (await contract.initialState(RT.createConstructorContext(secrets[0], COIN), ...args)).currentContractState;

const addr = RT.sampleContractAddress();
let state = await deploy(ids[0], ids[1], ids[2], 2n);
const L = () => ledger(state);
const call = async (who, circuit, ...args) => {
  const ctx = RT.createCircuitContext({
    circuitId: circuit,
    contractAddress: addr,
    coinPublicKeyOrZswapState: COIN,
    contractState: state,
    privateState: secrets[who],
    time: 1_800_000_000,
  });
  const r = await contract.impureCircuits[circuit](ctx, ...args);
  state = r.context.callContext.currentQueryContext.state;
  return r;
};
const refuses = async (what, msg, f) => {
  const before = state;
  try {
    await f();
    check(false, `${what}: was accepted`);
  } catch (e) {
    check(String(e).includes(msg), `${what}: refused (${msg})${String(e).includes(msg) ? '' : ` but got ${e}`}`);
  }
  state = before;
};

await refuses('quorum of 1', 'quorum must be', () => deploy(ids[0], ids[1], ids[2], 1n));
await refuses('one attestor twice', 'attestors must differ', () => deploy(ids[0], ids[0], ids[2], 2n));

// The circuits hash what the Rust reference hashes.
const path = (w) =>
  w.path.map((h, l) => ({ hash: unhex(h), left: ((w.index >> l) & 1) === 1 }));
const midnight = v.withdrawals.filter((w) => w.chain === 1);
const cardano = v.withdrawals.find((w) => w.chain === 0);
for (const w of midnight) {
  const leaf = pureCircuits.withdrawalLeaf(BigInt(w.index), unhex(w.dest), BigInt(w.amount));
  check(hex(leaf) === w.leaf, `withdrawal ${w.index}: leaf matches the Rust reference`);
  check(hex(pureCircuits.rootOf(leaf, path(w))) === v.state.wd_root, `withdrawal ${w.index}: root matches`);
}

const root = unhex(v.state.wd_root);
const n = BigInt(v.batch);
const claim = (w, x = {}) => {
  const y = { ...w, ...x };
  return call(3, 'claim', BigInt(y.index), unhex(y.dest), BigInt(y.amount), path(w));
};
const [first, second] = midnight;

await refuses('claim before any attestation', 'not a final withdrawal', () => claim(first));
await refuses('attestation by a stranger', 'not an attestor', () => call(3, 'attest', n, root));
await call(0, 'attest', n, root);
check(L().batch === 0n, 'one attestation is not a quorum');
await refuses('the same attestor again', 'already attested', () => call(0, 'attest', n, root));
await refuses('the same attestor for another root', 'already attested', () =>
  call(0, 'attest', n, new Uint8Array(32).fill(9)));
await refuses('claim on one attestation', 'not a final withdrawal', () => claim(first));

// Two attestors who disagree accept nothing; the third settles it.
await call(1, 'attest', n, new Uint8Array(32).fill(9));
check(L().batch === 0n, 'two different roots are not a quorum');
await call(2, 'attest', n, root);
check(L().batch === n && hex(L().withdrawalRoot) === v.state.wd_root, 'two of three accept the root');
await refuses('an old batch', 'batch is not newer', () => call(1, 'attest', n, root));

await refuses('a larger amount', 'not a final withdrawal', () => claim(first, { amount: first.amount + 1 }));
await refuses('another receiver', 'not a final withdrawal', () => claim(first, { dest: 'aa'.repeat(32) }));
await refuses('another index', 'not a final withdrawal', () => claim(first, { index: 9 }));
await refuses('a withdrawal to Cardano', 'not a final withdrawal', () => claim(cardano));

// The caller is a stranger to the withdrawal: it only pays the fee.
const effects = (r) =>
  JSON.stringify(r.context.callContext.currentQueryContext.effects, (_, x) =>
    x instanceof Map ? [...x] : typeof x === 'bigint' ? x.toString() : x instanceof Uint8Array ? hex(x) : x,
  );
const minted = effects(await claim(first));
check(minted.includes(String(first.amount)) && minted.includes(first.dest), 'the mint pays the amount to the receiver');
check(L().claimed.member(BigInt(first.index)), 'the withdrawal is marked claimed');
await refuses('claiming twice', 'already claimed', () => claim(first));
await claim(second);
check(L().claimed.size() === 2n, 'the other withdrawal is claimed too');

// The way back.
const give = (key, amount) => call(3, 'giveBack', unhex(key), BigInt(amount));
const back = v.return;
const token = RT.rawTokenType(new TextEncoder().encode('tesseract/l2/ada'.padEnd(32, '\0')), addr);
await refuses('giving back less than 2 ada', 'less than 2 ada', () => give(back.key, 1_999_999));
check(L().returnCount === 0n, 'a refused return takes no number');
await give('ab'.repeat(32), 2_000_000);
const taken = effects(await give(back.key, back.amount));
check(taken.includes(token) && taken.includes(String(back.amount)), 'the contract takes in its own token');
check(!taken.includes('ab'.repeat(32)), 'and says nothing of the earlier return');
const kept = L().returns.lookup(BigInt(back.index));
check(
  L().returnCount === 2n && hex(kept.key) === back.key && kept.amount === BigInt(back.amount),
  'returns are numbered in order',
);
check(
  hex(returnDigest(back.rollup, back.index, hex(kept.key), kept.amount)) === back.digest,
  'attestors sign what the Rust reference signs',
);

console.log(failures === 0 ? 'all checks passed' : `${failures} checks FAILED`);
process.exit(failures === 0 ? 0 : 1);
