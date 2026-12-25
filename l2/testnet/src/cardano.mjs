// The Cardano side of the testnet run. `l2node` (../src/bin/l2node.rs) plays
// the layer 2; this turns each of its replies into a transaction.
//
//     npm run emulate     # the whole run in Lucid's emulator: no network
//     npm run preprod     # the same on Cardano Preprod
//
// On Preprod it stops halfway, for `npm run preview` to pay a withdrawal on
// Midnight and take part of it back. Run it again to bring that part home.
// A Preprod run that stops can be started again: it replays the steps whose
// transactions landed and goes on. Results: results/preprod-run.json.
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import {
  CML, Constr, Data, Emulator, Koios, Lucid, applyDoubleCborEncoding, applyParamsToScript, credentialToAddress,
  getAddressDetails, validatorToAddress, validatorToScriptHash,
} from '@lucid-evolution/lucid';
import { attestorKey, signReturn } from './attestors.mjs';
import { DIR, cardanoAddress, midnightKeys, secrets } from './wallets.mjs';

const mode = process.argv[2];
if (mode !== 'emulator' && mode !== 'preprod') throw new Error('usage: cardano.mjs <emulator|preprod>');
const live = mode === 'preprod';
// Emulated rollups all have one id, so their attestors start afresh.
const ATTESTORS = live ? DIR : mkdtempSync(join(tmpdir(), 'tesseract-attestors-'));
const here = (p) => new URL(p, import.meta.url).pathname;
const SECOND = 1000;
const MINUTE = 60 * SECOND;
const ADA = 1_000_000n;
// What the settlement UTxO holds besides the locked funds, for its deposit.
const BASE = 10n * ADA;
const TOKEN = Buffer.from('tesseract-l2').toString('hex');

const s = secrets();
const people = [0, 1, 2, 3, 4].map((i) => cardanoAddress(s.cardanoSeed, i));
const [operator, vault, payee, watcher, standIn] = people.map((p) => p.address);
const keyHash = (a) => getAddressDetails(a).paymentCredential.hash;
// The Midnight receiver's address, as the 32 bytes its contract pays to.
const receiver = Buffer.from(midnightKeys(s.midnightReceiver).keystore.getAddress(), 'hex').toString('hex');

const provider = live
  ? new Koios(process.env.KOIOS_URL ?? 'https://preprod.koios.rest/api/v1')
  : new Emulator([{ address: operator, assets: { lovelace: 3000n * ADA } }]);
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
  const { commands, sent, init, ...rest } = state; // init holds the users' secret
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
// The defaults (../src/defaults.rs), except for windows short enough to watch
// and far too short to be safe.
const PARAMS = { ...(await ask('defaults')), window: 5 * MINUTE, response: 5 * MINUTE, stale: 60 * MINUTE, notice: MINUTE };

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
// is saved before it is sent, so a run that stops in between can go on. False
// if it can no longer land.
const settle = async () => {
  const { record, changes, command, expires } = state.sent;
  // Koios' own wait fails on its transaction listing (Lucid 0.8.9), so on
  // Preprod the operator's change, which every transaction leaves, shows that
  // it landed.
  if (!live) await provider.awaitTx(record.hash);
  while (!(await lucid.wallet().getUtxos()).some((u) => u.txHash === record.hash)) {
    if (clock() > expires + 5 * MINUTE) {
      delete state.sent;
      save();
      return false;
    }
    await sleep(5 * SECOND);
  }
  Object.assign(state, changes);
  if (command) state.commands.push(command);
  state.txs.push(record);
  delete state.sent;
  save();
  return true;
};
const send = async (what, built, expires, changes, command, key) => {
  // The wallet signs only for the outputs Koios says it has, and Koios can be
  // behind. So check that the operator's signature is there.
  const signs = (tx) => {
    const w = tx.toTransaction().witness_set().vkeywitnesses();
    return Array.from({ length: w?.len() ?? 0 }, (_, i) => w.get(i).vkey().hash().to_hex());
  };
  let signed;
  for (let i = 0; ; i++) {
    const signing = built.sign.withWallet();
    signed = await (key ? signing.sign.withPrivateKey(key) : signing).complete();
    if (signs(signed).includes(keyHash(operator))) break;
    if (i === 4) throw new Error(`${what}: the wallet did not sign`);
    console.log('  the wallet did not sign, trying again');
    await sleep(10 * SECOND);
  }
  const hash = signed.toHash();
  const m = { ...measure(signed), bytes: signed.toCBOR().length / 2 };
  console.log(`${what}\n  ${hash}  ${m.bytes} B, fee ${m.fee}, mem ${m.mem}, steps ${m.steps}`);
  state.sent = { record: { what, hash, ...m }, changes: changes({ txHash: hash, outputIndex: 0 }), command, expires };
  save();
  for (;;) {
    try {
      await signed.submit();
      break;
    } catch (e) {
      // A node takes the last block's time for now. When blocks are slow, a
      // transaction can be early. And Koios may have lost its own node.
      const again = ['OutsideValidityIntervalUTxO', 'TxSubmitConnectionError'].find((x) => String(e).includes(x));
      if (!live || !again || clock() > expires) throw e;
      console.log(`  ${again}, sending again`);
      await sleep(15 * SECOND);
    }
  }
  if (!(await settle())) throw new Error(`${hash} did not land in time`);
};
// By address, since Koios' lookup by reference reads the same listing.
const fetchOne = async (ref, holder) => {
  for (let i = 0; i < 30; i++) {
    const u = (await lucid.utxosAt(holder)).find((x) => x.txHash === ref.txHash && x.outputIndex === ref.outputIndex);
    if (u) return u;
    await sleep(5 * SECOND);
  }
  throw new Error(`no such output: ${ref.txHash}#${ref.outputIndex}`);
};
// How far a transaction's interval starts behind the clock on Preprod.
const BEHIND = 90 * SECOND;
const interval = () => {
  const now = Math.floor(clock() / SECOND) * SECOND;
  return [now - (live ? BEHIND : 0), now + 3 * MINUTE];
};

if (state.sent) {
  console.log(`picking up ${state.sent.record.what}: ${state.sent.record.hash}`);
  if (!(await settle())) console.log('  it never landed; making it again');
}

// --- The contract, named by the output its token's mint spends. ---
const blueprint = JSON.parse(readFileSync(here('../../cardano/plutus.json'), 'utf8'));
const code = (name) =>
  applyDoubleCborEncoding(blueprint.validators.find((v) => v.title === `rollup.${name}`).compiledCode);
const noticeScript = { type: 'PlutusV3', script: code('notice.mint') };
const notices = validatorToScriptHash(noticeScript);
const signatureScript = { type: 'PlutusV3', script: code('signature.mint') };
const signatures = validatorToScriptHash(signatureScript);
if (!state.seed) {
  if (!(await lucid.wallet().getUtxos()).length) throw new Error(`nothing to spend: fund ${operator}`);
  const [from, to] = interval();
  const tx = await lucid.newTx()
    .pay.ToAddress(operator, { lovelace: 5n * ADA })
    .validFrom(from).validTo(to)
    .complete();
  await send('set an output aside to name the rollup', tx, to, (seed) => ({ seed }));
}
const script = {
  type: 'PlutusV3',
  script: applyParamsToScript(code('rollup.spend'), [new Constr(0, [state.seed.txHash, BigInt(state.seed.outputIndex)]), notices, signatures]),
};
const policy = validatorToScriptHash(script);
const address = validatorToAddress(live ? 'Preprod' : 'Custom', script);
const unit = policy + TOKEN;
Object.assign(state, { policy, address });
console.log(`settlement contract ${address}`);

const payeeHolds = async () => (await lucid.utxosAt(payee)).reduce((n, u) => n + u.assets.lovelace, 0n);

// Publish the scripts, without spending the output the rollup is named by. Each
// is too long to go along with anything else.
for (const [name, what, published] of [
  ['signatureScript', 'publish the check of a signature', signatureScript],
  ['script', 'publish the settlement script', script],
]) {
  if (state[name]) continue;
  const [from, to] = interval();
  const others = (await lucid.wallet().getUtxos()).filter(
    (u) => u.txHash !== state.seed.txHash || u.outputIndex !== state.seed.outputIndex);
  const tx = await lucid.newTx()
    .pay.ToAddressWithData(vault, undefined, {}, published)
    .validFrom(from).validTo(to)
    .complete({ presetWalletInputs: others });
  await send(what, tx, to, (at) => ({ [name]: at }));
}
const scriptUtxo = await fetchOne(state.script, vault);
const signatureUtxo = await fetchOne(state.signatureScript, vault);

// Mint the token with the genesis record.
if (!state.init) {
  const seed = await fetchOne(state.seed, operator);
  const [from, to] = interval();
  const init = `init ${policy} ${keyHash(operator)} ${[0, 1, 2].map((i) => attestorKey(ATTESTORS, i, policy)).join(' ')} ${PARAMS.quorum} ${PARAMS.window} ${PARAMS.response} ${PARAMS.stale} ${PARAMS.bond} ${PARAMS.demand} ${PARAMS.notice} ${to} ${s.l2Users}`;
  const { datum } = await ask(init);
  const tx = await lucid.newTx()
    .collectFrom([seed])
    .mintAssets({ [unit]: 1n }, Data.void())
    .readFrom([scriptUtxo])
    .pay.ToContract(address, { kind: 'inline', value: datum }, { lovelace: BASE, [unit]: 1n })
    .validFrom(from).validTo(to)
    .complete({ localUPLCEval: true });
  // An earlier run may have paid the same payee.
  const payeeHeld = String(await payeeHolds());
  await send('create the rollup', tx, to, (at) => ({ init, at, locked: '0', payeeHeld }));
} else {
  await ask(state.init);
  for (const c of state.commands) await ask(c);
  console.log(`replayed ${state.commands.length} commands`);
}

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
// The watcher's notice, a token. What it is of stays hidden until its proof.
const notice = async (what, line) => {
  if (!done()) {
    const [from, to] = interval();
    const full = `notice ${from} ${to} ${keyHash(watcher)} ${line}`;
    const { hash, token } = await ask(full);
    const assets = { [notices + token]: 1n };
    const build = (until = to) => lucid.newTx()
      .mintAssets(assets, Data.to(hash))
      .attach.MintingPolicy(noticeScript)
      .pay.ToAddress(watcher, assets)
      .validFrom(from).validTo(until)
      .complete({ localUPLCEval: true });
    if (!live) await refused('a backdated notice', () => build(to + SECOND));
    await send(what, await build(), to, (at) => ({ notice: { at, to } }), full);
  }
  // It counts from the end of its transaction's interval.
  if (skip === 0) await until(state.notice.to + PARAMS.notice + (live ? BEHIND : 0));
};
// The two halves of the check of the signature that `line` needs. Each makes a
// token, the second one only if it sees the first's.
const check = async (what, line) => {
  const full = `prove ${line}`;
  for (const [half, order] of [['first', 'first'], ['second', 'other']]) {
    if (done()) continue;
    const proof = await ask(full);
    const name = { first: proof.half, second: proof.fact }[half];
    const seen = half === 'second' ? [await fetchOne(state.half, vault)] : [];
    const [from, to] = interval();
    const build = ({ redeemer = proof[half], token = name, show = seen } = {}) => {
      const assets = { [signatures + token]: 1n };
      return lucid.newTx()
        .mintAssets(assets, redeemer)
        .readFrom([signatureUtxo, ...show])
        .pay.ToAddress(vault, assets)
        .validFrom(from).validTo(to)
        .complete({ localUPLCEval: true });
    };
    if (!live) {
      // One bit of each of its fields.
      const { index, fields } = Data.from(proof[half]);
      for (const [i, field] of fields.entries()) {
        if (typeof field !== 'string') continue;
        const bent = (parseInt(field[1], 16) ^ 1).toString(16);
        await refused(`field ${i} of the ${half} half with a bit turned`, () => build({
          redeemer: Data.to(new Constr(index, fields.with(i, field[0] + bent + field.slice(2)))),
        }));
      }
      await refused('a token of another signature', () => build({ token: 'ee'.repeat(32) }));
      if (half === 'first') await refused('half a check for the whole', () => build({ token: proof.fact }));
      else await refused('the second half without the first', () => build({ show: [] }));
    }
    await send(`${what}: the ${order} half of its check`, await build(), to,
      (at) => ({ [half === 'first' ? 'half' : 'signed']: at }), full);
  }
};
const act = async (what, line) => {
  if (done()) return;
  const [from, to] = interval();
  const [verb, ...rest] = line.split(' ');
  // Demands and stand-in batches name who made them; the operator does the
  // rest, and pays for all of it.
  const author = (['demand', 'step-in'].includes(verb) && people.find((p) => keyHash(p.address) === rest[0])) || people[0];
  const full = [verb, from, to, ...rest].join(' ');
  const reply = await ask(full);
  const at = await fetchOne(state.at, address);
  const locked = BigInt(state.locked) + BigInt(reply.in ?? 0) - BigInt(reply.out ?? 0);
  // A proof or a demand may come with a notice, in its last field but one or
  // its last.
  const action = Data.from(reply.redeemer);
  const noticeAt = { demand: 3, fraud: 5 }[verb];
  const noticed = noticeAt !== undefined && action.fields[noticeAt].index === 0;
  const signed = ['force', 'answer'].includes(verb);
  const shown = noticed ? [await fetchOne(state.notice.at, watcher)]
    : signed ? [await fetchOne(state.signed, vault)] : [];
  const paidTo = reply.out && credentialToAddress(live ? 'Preprod' : 'Custom', { type: 'Key', hash: reply.key_hash });
  const build = ({
    datum = reply.datum, redeemer = reply.redeemer, kept = 0n, short = 0n, signer = author.address, tagged = state.at,
    start = from, seen = shown, payTo = paidTo,
  } = {}) => {
    const tx = lucid.newTx()
      .collectFrom([at], redeemer)
      .readFrom([scriptUtxo, ...seen])
      .pay.ToContract(address, { kind: 'inline', value: datum }, { lovelace: BASE + locked - kept, [unit]: 1n })
      .validFrom(start).validTo(to);
    if (signer) tx.addSignerKey(keyHash(signer));
    if (reply.out) {
      const tag = Data.to(new Constr(0, [tagged.txHash, BigInt(tagged.outputIndex)]));
      tx.pay.ToAddressWithData(payTo, { kind: 'inline', value: tag }, { lovelace: BigInt(reply.out) - short });
    }
    return tx.complete({ localUPLCEval: true });
  };
  if (!live) {
    await refused('the contract left one lovelace short', () => build({ kept: 1n }));
    await refused('the old state kept', () => build({ datum: at.datum }));
    if (verb === 'commit') await refused('a batch the sequencer did not sign', () => build({ signer: null }));
    if (verb === 'return') {
      const [key, amount, path, sigs] = action.fields;
      const other = (...fields) => refused(`another return: ${fields}`, () =>
        build({ redeemer: Data.to(new Constr(action.index, fields)) }));
      await other(key, amount, path, [sigs[0], '', '']);
      await other(key, amount, path, [sigs[0], sigs[0], '']);
      await other(key, amount + 1n, path, sigs);
      await other('ee'.repeat(32), amount, path, sigs);
    }
    if (signed) {
      await refused('a signature nobody checked', () => build({ seen: [] }));
      const half = await fetchOne(state.half, vault);
      await refused('a signature that is half checked', () => build({ seen: [half] }));
    }
    if (noticed) {
      const told = (n) => Data.to(new Constr(action.index, action.fields.with(noticeAt, n)));
      const [, at, salt] = action.fields[noticeAt].fields[0].fields;
      const copy = told(new Constr(0, [new Constr(0, [keyHash(standIn), at, salt])]));
      await refused('a copier\'s name on the notice', () => build({ redeemer: copy, payTo: reply.out && standIn }));
      await refused('a notice that is not shown', () => build({ seen: [] }));
      await refused('a notice that is too new', () => build({ start: state.notice.to + PARAMS.notice - SECOND }));
      if (reply.out) await refused('a reward without notice', () => build({ redeemer: told(new Constr(1, [])) }));
    }
    if (reply.out) {
      await refused('a payout one lovelace short', () => build({ short: 1n }));
      await refused('a payout tagged for another claim', () => build({ tagged: state.seed }));
    }
  }
  await send(what, await build(), to, (at) => ({
    at, locked: String(locked), ...(['commit', 'step-in'].includes(verb) && { honestAt: to }),
  }), full, author === people[0] ? undefined : author.paymentKey);
};
// The interval's start must be past the window.
const windowOver = async () => {
  if (skip === 0) await until(state.honestAt + PARAMS.window + (live ? BEHIND : 0) + 2 * SECOND);
};

const to = keyHash(payee);
await act('the sequencer locks its bond', `bond ${PARAMS.bond}`);
await act('Alice deposits 50 ada', `deposit alice ${50n * ADA}`);
await act('Bob deposits 200 ada', `deposit bob ${200n * ADA}`);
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
await act('someone demands the signature of transfer 10', `demand ${keyHash(standIn)} 2 1 3`);
await check('Bob\'s signature of it', 'answer 2 1 3');
await act('the sequencer shows it', 'answer 2 1 3');
await act('batch 3: 820 transfers with made-up balances', `commit-false 820 ${25n * ADA}`);
await notice('a watcher gives notice of a proof', 'fraud');
await act('the watcher\'s fraud proof reverts batch 3', `fraud ${keyHash(watcher)}`);
await act('the sequencer locks another bond', `bond ${PARAMS.bond}`);
await check('Bob\'s signature of an exit', `force bob withdraw cardano ${to} ${8n * ADA}`);
await act('Bob forces an exit through Cardano', `force bob withdraw cardano ${to} ${8n * ADA}`);
await windowOver();
await act('batch 2 is final', 'finalize');
await act('Cardano pays Alice\'s 10 ada', 'claim 1');
await act('batch 3 again: Bob\'s forced exit', 'commit');
await windowOver();
await act('batch 3 is final', 'finalize');
await act('Cardano pays Bob\'s 8 ada', 'claim 2');

const balanced = async (expected) => {
  const info = await ask('info');
  const at = await fetchOne(state.at, address);
  const paid = (await payeeHolds()) - BigInt(state.payeeHeld);
  console.log(`the contract holds ${at.assets.lovelace - BASE} lovelace: ${info.owed} for the layer 2, ${info.held} at stake, ${info.forfeited} in penalties. It paid out ${paid}`);
  if (at.assets.lovelace - BASE !== BigInt(info.owed + info.held + info.forfeited) || paid !== expected) throw new Error('the books do not balance');
  return info;
};

// The way back. Carol, new to the layer 2, gets what the receiver gives back
// on Midnight. `toMidnight` is what the Midnight side needs to know.
if (!state.toMidnight) {
  state.toMidnight = { ...(await balanced(18n * ADA)), returnKey: (await ask('key carol')).key };
  save();
}
const { returnKey } = state.toMidnight;
const PREVIEW = here('../results/preview-run.json');
let back;
if (!live) {
  back = { index: 0, key: returnKey, amount: 4n * ADA };
  back.sigs = [0, 2].reduce((l, i) => l.with(i, signReturn(ATTESTORS, i, policy, back)), ['-', '-', '-']);
} else {
  const midnight = existsSync(PREVIEW) ? JSON.parse(readFileSync(PREVIEW, 'utf8')) : {};
  if (midnight.settlement !== address || !midnight.return) {
    console.log('the Cardano side is ready: now `npm run preview`, then this again');
    stop();
    process.exit(0);
  }
  back = midnight.return;
}
if (back.key !== returnKey) throw new Error('a return for someone else');
await act('two attestors bring 4 ada back from Midnight', `return carol ${back.amount} ${back.sigs.join(' ')}`);
await act('batch 4: it opens Carol\'s account', 'commit');
await say(`queue carol withdraw cardano ${to} ${4n * ADA}`);
await act('batch 5: Carol leaves for Cardano', 'commit');
await windowOver();
await act('batch 4 is final', 'finalize');
await act('batch 5 is final', 'finalize');
await act('Cardano pays Carol\'s 4 ada', 'claim 3');
await act('the sequencer takes its bond back', 'unbond');

const info = await balanced(22n * ADA);
// A resumed run rebuilds the layer 2 from its commands. Check that this gives
// the same one.
const again = startNode();
for (const c of [state.init, ...state.commands]) await again.ask(c);
if (JSON.stringify(await again.ask('info')) !== JSON.stringify(info)) throw new Error('a replay gives another state');
again.stop();
state.final = info;
save();
if (!live) {
  // The sequencer goes silent and someone else steps in. Then it is back with
  // a batch whose signature nobody can show.
  await until(state.honestAt + PARAMS.stale + 2 * PARAMS.window);
  await say(`queue alice transfer bob ${ADA}`);
  await act('someone steps in for the silent sequencer', `step-in ${keyHash(standIn)}`);
  await windowOver();
  await act('their batch is final and their bond comes back', 'finalize');
  await act('the sequencer is back', `bond ${PARAMS.bond}`);
  await act('a small false batch', `commit-false 1 ${ADA}`);
  await notice('a watcher gives notice of a demand', 'demand 7 0 0');
  await act('the watcher demands its signature', `demand ${keyHash(watcher)} 7 0 0`);
  await until(clock() + PARAMS.response + 4 * MINUTE);
  await act('nobody could show it', 'timeout 7 0 0');
  await act('another bond', `bond ${PARAMS.bond}`);
  // A proof against a full batch, behind more batches than used to fit.
  for (let i = 0; i < 9; i++) {
    await say(`queue alice transfer bob ${ADA}`);
    await act(`filler batch ${i + 1}`, 'commit');
  }
  await act('the tenth batch in a row, with made-up balances', `commit-false 820 ${25n * ADA}`);
  await notice('a watcher gives notice again', 'fraud');
  await act('a fraud proof still fits', `fraud ${keyHash(watcher)}`);
  await balanced(22n * ADA);
}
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
