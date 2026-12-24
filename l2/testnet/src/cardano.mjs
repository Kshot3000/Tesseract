// The Cardano side of the testnet run. `l2node` (../src/bin/l2node.rs) plays
// the layer 2; this turns each of its replies into a transaction.
//
//     npm run emulate     # the whole run in Lucid's emulator: no network
//     npm run preprod     # the same on Cardano Preprod
//
// A Preprod run that stops can be started again: it replays the steps whose
// transactions landed and goes on. Results: results/preprod-run.json.
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import {
  CML, Constr, Data, Emulator, Koios, Lucid, applyDoubleCborEncoding, applyParamsToScript,
  getAddressDetails, validatorToAddress, validatorToScriptHash,
} from '@lucid-evolution/lucid';
import { DIR, cardanoAddress, midnightKeys, secrets } from './wallets.mjs';

const mode = process.argv[2];
if (mode !== 'emulator' && mode !== 'preprod') throw new Error('usage: cardano.mjs <emulator|preprod>');
const live = mode === 'preprod';
const here = (p) => new URL(p, import.meta.url).pathname;
const SECOND = 1000;
const MINUTE = 60 * SECOND;
const ADA = 1_000_000n;
// Short enough to watch, far too short to be safe.
const PARAMS = { window: 5 * MINUTE, response: 5 * MINUTE, stale: 60 * MINUTE };
// What the settlement UTxO holds besides the locked funds, for its deposit.
const BASE = 10n * ADA;
const TOKEN = Buffer.from('tesseract-l2').toString('hex');

const s = secrets();
const [operator, vault, payee] = [0, 1, 2].map((i) => cardanoAddress(s.cardanoSeed, i).address);
const keyHash = (a) => getAddressDetails(a).paymentCredential.hash;
// The Midnight receiver's address, as the 32 bytes its contract pays to.
const receiver = Buffer.from(midnightKeys(s.midnightReceiver).keystore.getAddress(), 'hex').toString('hex');

const provider = live
  ? new Koios(process.env.KOIOS_URL ?? 'https://preprod.koios.rest/api/v1')
  : new Emulator([{ address: operator, assets: { lovelace: 1000n * ADA } }]);
// The contract compares times with a slot's exact start, as Preprod has them.
if (!live) provider.time = Math.floor(provider.time / SECOND) * SECOND;
const lucid = await Lucid(provider, live ? 'Preprod' : 'Custom');
lucid.selectWallet.fromSeed(s.cardanoSeed, { addressType: 'Enterprise' });
if (live && lucid.config().protocolParameters.maxTxSize !== 16384)
  console.log('note: this network allows', lucid.config().protocolParameters.maxTxSize, 'bytes a transaction');

const clock = () => (live ? Date.now() : provider.now());
const sleep = async (ms) => {
  if (live) await new Promise((r) => setTimeout(r, ms));
  else provider.awaitSlot(Math.ceil(ms / SECOND));
};
const until = async (t) => {
  if (clock() < t) console.log(`  waiting ${Math.ceil((t - clock()) / SECOND)} s`);
  while (clock() < t) await sleep(Math.min(t - clock(), 30 * SECOND));
};

// --- The run's memory: what landed. ---
const STATE = join(DIR, 'preprod-state.json');
const state = live && existsSync(STATE) ? JSON.parse(readFileSync(STATE, 'utf8')) : { commands: [], txs: [] };
const save = () => {
  if (!live) return;
  writeFileSync(STATE, JSON.stringify(state), { mode: 0o600 });
  mkdirSync(here('../results'), { recursive: true });
  const { commands, sent, ...rest } = state;
  writeFileSync(here('../results/preprod-run.json'), JSON.stringify({
    note: 'Cardano Preprod run of the Tesseract layer 2 prototype. Test funds only; windows are far too short to be safe.',
    network: 'Preprod', params: PARAMS, ...rest,
  }, null, 2) + '\n');
};

// --- The layer 2. ---
const startNode = () => {
  const node = spawn(here('../../target/release/l2node'), { stdio: ['pipe', 'pipe', 'inherit'] });
  const replies = createInterface({ input: node.stdout })[Symbol.asyncIterator]();
  const ask = async (line) => {
    node.stdin.write(line + '\n');
    const { value, done } = await replies.next();
    if (done) throw new Error('l2node stopped');
    const r = JSON.parse(value);
    if (r.error) throw new Error(`${line.split(' ')[0]}: ${r.error}`);
    return r;
  };
  return { ask, stop: () => node.stdin.end() };
};
const { ask, stop } = startNode();

// --- Transactions. ---
const measure = (tx) => {
  const t = tx.toTransaction();
  const reds = t.witness_set().redeemers()?.to_flat_format();
  let [mem, steps] = [0n, 0n];
  for (let i = 0; i < (reds?.len() ?? 0); i++) {
    mem += reds.get(i).ex_units().mem();
    steps += reds.get(i).ex_units().steps();
  }
  return { fee: Number(t.body().fee()), mem: Number(mem), steps: Number(steps) };
};
// Wait for the transaction in `state.sent`, then take on what it changes. It
// is saved before it is sent, so a run that stops in between can go on.
const settle = async () => {
  const { record, changes, command } = state.sent;
  if (!(await provider.awaitTx(record.hash, 5 * SECOND))) throw new Error(`${record.hash} did not land`);
  // Every transaction leaves the operator change; wait until it is listed.
  for (let i = 0; !(await lucid.wallet().getUtxos()).some((u) => u.txHash === record.hash); i++) {
    if (i === 60) throw new Error(`no change listed from ${record.hash}`);
    await sleep(5 * SECOND);
  }
  Object.assign(state, changes);
  if (command) state.commands.push(command);
  state.txs.push(record);
  delete state.sent;
  save();
};
const send = async (what, built, changes, command) => {
  const signed = await built.sign.withWallet().complete();
  const hash = signed.toHash();
  const m = { ...measure(signed), bytes: signed.toCBOR().length / 2 };
  console.log(`${what}\n  ${hash}  ${m.bytes} B, fee ${m.fee}, mem ${m.mem}, steps ${m.steps}`);
  state.sent = { record: { what, hash, ...m }, changes: changes({ txHash: hash, outputIndex: 0 }), command };
  save();
  await signed.submit();
  await settle();
};
const fetchOne = async (ref) => {
  for (let i = 0; i < 30; i++) {
    const [u] = await lucid.utxosByOutRef([ref]);
    if (u) return u;
    await sleep(5 * SECOND);
  }
  throw new Error(`no such output: ${ref.txHash}#${ref.outputIndex}`);
};
const interval = () => {
  const now = Math.floor(clock() / SECOND) * SECOND;
  return live ? [now - 60 * SECOND, now + 2 * MINUTE] : [now, now + 2 * MINUTE];
};

if (state.sent) {
  console.log(`picking up ${state.sent.record.what}: ${state.sent.record.hash}`);
  await settle();
}

// --- The contract, named by the output its token's mint spends. ---
const blueprint = JSON.parse(readFileSync(here('../../cardano/plutus.json'), 'utf8'));
const code = blueprint.validators.find((v) => v.title === 'rollup.rollup.spend').compiledCode;
if (!state.seed) {
  const [u] = (await lucid.wallet().getUtxos()).sort((a, b) => Number(b.assets.lovelace - a.assets.lovelace));
  if (!u) throw new Error(`nothing to spend: fund ${operator}`);
  state.seed = { txHash: u.txHash, outputIndex: u.outputIndex };
}
const script = {
  type: 'PlutusV3',
  script: applyParamsToScript(applyDoubleCborEncoding(code), [new Constr(0, [state.seed.txHash, BigInt(state.seed.outputIndex)])]),
};
const policy = validatorToScriptHash(script);
const address = validatorToAddress(live ? 'Preprod' : 'Custom', script);
const unit = policy + TOKEN;
Object.assign(state, { policy, address });
console.log(`settlement contract ${address}`);

// Mint the token with the genesis record, and publish the script beside it.
if (!state.init) {
  const seed = await fetchOne(state.seed);
  const [from, to] = interval();
  const init = `init ${policy} ${keyHash(operator)} ${PARAMS.window} ${PARAMS.response} ${PARAMS.stale} ${to} ${s.l2Users}`;
  const { datum } = await ask(init);
  const tx = await lucid.newTx()
    .collectFrom([seed])
    .mintAssets({ [unit]: 1n }, Data.void())
    .attach.MintingPolicy(script)
    .pay.ToContract(address, { kind: 'inline', value: datum }, { lovelace: BASE, [unit]: 1n })
    .validFrom(from).validTo(to)
    .complete({ localUPLCEval: true });
  await send('create the rollup', tx, (at) => ({ init, at, locked: '0' }));
} else {
  await ask(state.init);
  for (const c of state.commands) await ask(c);
  console.log(`replayed ${state.commands.length} commands`);
}
if (!state.script) {
  const tx = await lucid.newTx()
    .pay.ToAddressWithData(vault, undefined, {}, script)
    .complete();
  await send('publish the script', tx, (script) => ({ script }));
}
const scriptUtxo = await fetchOne(state.script);

// One layer 2 command as one transaction. `skip` counts what a resumed run
// has done already.
let skip = state.commands.length;
const done = () => skip > 0 && skip--;
const say = async (line) => {
  if (done()) return;
  await ask(line);
  state.commands.push(line);
  save();
};
// In the emulator every step is also tried wrong first, and the script itself
// must be what refuses it.
let refusals = 0;
const refused = async (what, build) => {
  const error = await build().then(() => null, (e) => e);
  if (!error) throw new Error(`the contract allowed ${what}`);
  if (!/failed script execution/.test(String(error))) throw error;
  refusals++;
};
const act = async (what, line) => {
  if (done()) return;
  const [from, to] = interval();
  const [verb, ...rest] = line.split(' ');
  const full = [verb, from, to, ...rest].join(' ');
  const reply = await ask(full);
  const at = await fetchOne(state.at);
  const locked = BigInt(state.locked) + BigInt(reply.in ?? 0) - BigInt(reply.out ?? 0);
  if (reply.out && reply.key_hash !== keyHash(payee)) throw new Error('a payout to someone else');
  const build = ({ datum = reply.datum, kept = 0n, short = 0n, signer = operator, tagged = state.at } = {}) => {
    const tx = lucid.newTx()
      .collectFrom([at], reply.redeemer)
      .readFrom([scriptUtxo])
      .pay.ToContract(address, { kind: 'inline', value: datum }, { lovelace: BASE + locked - kept, [unit]: 1n })
      .validFrom(from).validTo(to);
    if (signer) tx.addSignerKey(keyHash(signer));
    if (reply.out) {
      const tag = Data.to(new Constr(0, [tagged.txHash, BigInt(tagged.outputIndex)]));
      tx.pay.ToAddressWithData(payee, { kind: 'inline', value: tag }, { lovelace: BigInt(reply.out) - short });
    }
    return tx.complete({ localUPLCEval: true });
  };
  if (!live) {
    await refused('the contract left one lovelace short', () => build({ kept: 1n }));
    await refused('the old state kept', () => build({ datum: at.datum }));
    if (verb === 'commit') await refused('a batch the sequencer did not sign', () => build({ signer: null }));
    if (reply.out) {
      await refused('a payout one lovelace short', () => build({ short: 1n }));
      await refused('a payout tagged for another claim', () => build({ tagged: state.seed }));
    }
  }
  await send(what, await build(), (at) => ({
    at, locked: String(locked), ...(verb === 'commit' && { honestAt: to }),
  }), full);
};
// `from` lies a minute back on Preprod, and must be past the window.
const windowOver = async () => {
  if (skip === 0) await until(state.honestAt + PARAMS.window + (live ? 62 : 2) * SECOND);
};

const to = keyHash(payee);
await act('Alice deposits 50 ada', `deposit alice ${50n * ADA}`);
await act('Bob deposits 30 ada', `deposit bob ${30n * ADA}`);
await act('batch 1: both deposits', 'commit');
await windowOver();
await act('batch 1 is final', 'finalize');

for (let i = 0; i < 8; i++) {
  await say(`queue alice transfer bob ${ADA + BigInt(i)}`);
  await say(`queue bob transfer alice ${2n * ADA}`);
}
await say(`queue alice withdraw midnight ${receiver} ${5n * ADA}`);
await say(`queue alice withdraw cardano ${to} ${10n * ADA}`);
await act('batch 2: 16 transfers, a withdrawal to each chain', 'commit');
await act('someone demands the signature of transfer 3', 'demand 2 3');
await act('the sequencer shows it', 'answer 2 3');
await act('batch 3: 280 transfers with made-up balances', 'commit-false 280');
await act('a fraud proof reverts batch 3', 'fraud');
await act('Bob forces an exit through Cardano', `force bob withdraw cardano ${to} ${8n * ADA}`);
await windowOver();
await act('batch 2 is final', 'finalize');
await act('Cardano pays Alice\'s 10 ada', 'claim 1');
await act('batch 3 again: Bob\'s forced exit', 'commit');
await windowOver();
await act('batch 3 is final', 'finalize');
await act('Cardano pays Bob\'s 8 ada', 'claim 2');

const info = await ask('info');
const at = await fetchOne(state.at);
const paid = (await lucid.utxosAt(payee)).reduce((n, u) => n + u.assets.lovelace, 0n);
console.log(`the contract holds ${at.assets.lovelace - BASE} lovelace, the layer 2 owes ${info.owed}, the payee has ${paid}`);
if (at.assets.lovelace - BASE !== BigInt(info.owed) || paid !== 18n * ADA) throw new Error('the books do not balance');
// A resumed run rebuilds the layer 2 from its commands. Check that this gives
// the same one.
const again = startNode();
for (const c of [state.init, ...state.commands]) await again.ask(c);
if (JSON.stringify(await again.ask('info')) !== JSON.stringify(info)) throw new Error('a replay gives another state');
again.stop();
state.final = info;
save();
if (live) writeFileSync(here('../results/withdrawals.json'), JSON.stringify(info, null, 2) + '\n');
const total = state.txs.reduce((n, t) => n + t.fee, 0);
console.log(`done: ${state.txs.length} transactions, ${total / 1e6} ada in fees`);
if (!live) {
  mkdirSync(here('../results'), { recursive: true });
  writeFileSync(here('../results/emulator-run.json'), JSON.stringify({
    note: 'Lucid\'s emulator, not a network: the real contract, its default protocol parameters, made-up time.',
    refused: refusals, txs: state.txs.map(({ hash, ...m }) => m),
  }, null, 2) + '\n');
}
if (!live) console.log(`the contract refused ${refusals} altered transactions`);
stop();
