// Generate vectors/wots-tree.json: field-hash WOTS+ signatures under a
// tree of 2^10 one-time keys (src/wots-tree.ts), on the shared cases of
// vectors/wots-sha256.json (same secret, public seed, messages, and the
// Rust reference's digests), plus cases of the tree's own. Then check that
// the contract's pure circuits compute the same values.
//
//     npm run compile:tree && npm run vectors:tree
//
// Building one tree is 1,024 WOTS+ key generations (about 540,000 hashes,
// some 6 minutes in one process here), so the leaves are computed by 4
// child processes and cached in the system's temporary directory.
import { spawn } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import * as path from 'node:path';
import { hex, loadVectors, unhex, type VectorCase } from './vectors.js';
import * as WF from './wots-field.js';
import * as WT from './wots-tree.js';

const sha = loadVectors('sha256');
const ps = unhex(sha.pub_seed);
const secret = unhex(sha.test_secret);
const LAYER = 1n;

// Child mode: compute leaves [from, to) of one period's tree.
if (process.argv[2] === '--leaves') {
  const [period, from, to, out] = [BigInt(process.argv[3]), Number(process.argv[4]), Number(process.argv[5]), process.argv[6]];
  const ls: string[] = [];
  for (let j = from; j < to; j++) ls.push(WT.leaf(secret, ps, LAYER, period, j).toString());
  writeFileSync(out, JSON.stringify(ls));
  process.exit(0);
}

const WORKERS = 4;
const leavesOf = async (period: bigint): Promise<bigint[]> => {
  const cache = path.join(tmpdir(), `tesseract-wots-tree-${sha.pub_seed}-${LAYER}-${period}.json`);
  if (!existsSync(cache)) {
    const t0 = performance.now();
    const per = WT.LEAVES / WORKERS;
    const parts = Array.from({ length: WORKERS }, (_, w) => `${cache}.${w}`);
    await Promise.all(parts.map((out, w) => new Promise<void>((ok, no) =>
      spawn(process.execPath, [...process.execArgv, process.argv[1], '--leaves', String(period), String(w * per), String((w + 1) * per), out], { stdio: 'inherit' })
        .on('exit', (c) => (c ? no(new Error(`leaf worker exited ${c}`)) : ok())))));
    writeFileSync(cache, JSON.stringify(parts.flatMap((p) => JSON.parse(readFileSync(p, 'utf8')))));
    console.log(`period ${period}: ${WT.LEAVES} leaves in ${Math.round((performance.now() - t0) / 1000)} s`);
  }
  return (JSON.parse(readFileSync(cache, 'utf8')) as string[]).map(BigInt);
};

const named = (n: string) => sha.cases.find((c) => c.name === n)!;
const trees = new Map<bigint, bigint[][]>();
for (const period of [0n, 3n]) trees.set(period, WT.levels(ps, LAYER, period, await leavesOf(period)));
const root = (period: bigint) => trees.get(period)!.at(-1)![0];
const P = 52435875175126190479447740508185965837690552500527637822603658699938581184513n;

type Spec = {
  name: string;
  from: VectorCase; //          period, offset, message and digest presented to the contract
  signer: VectorCase; //        the key (period, offset) and digest actually signed
  pathFor?: number; //          whose path to present (default: the presented offset)
  tamper?: 'sig' | 'sibling' | 'parent';
  note: string;
};
// "wrong-offset" in the SHA-256 vectors is the valid message at offset 8.
// Signed by leaf 8 it is a genuine second signature under the same tree.
const specs: Spec[] = [
  { name: 'valid', from: named('valid'), signer: named('valid'), note: 'leaf 7 of the period-0 tree' },
  { name: 'valid-other-leaf', from: named('wrong-offset'), signer: named('wrong-offset'), note: 'leaf 8 of the same tree: a second signature under one registration' },
  { name: 'valid-second-key', from: named('valid-second-key'), signer: named('valid-second-key'), note: 'leaf 1 of the period-3 tree' },
  { name: 'tampered-signature', from: named('valid'), signer: named('valid'), tamper: 'sig', note: 'chain 5 of the signature changed' },
  { name: 'wrong-message', from: named('wrong-message'), signer: named('valid'), note: 'the valid signature on another message' },
  { name: 'wrong-offset', from: named('wrong-offset'), signer: named('valid'), note: "leaf 7's signature presented at offset 8, with leaf 8's path" },
  { name: 'reuse-same-key', from: named('reuse-same-key'), signer: named('reuse-same-key'), note: 'leaf 7 signing a second digest' },
  { name: 'wrong-path', from: named('valid'), signer: named('valid'), tamper: 'sibling', note: 'sibling at level 3 changed' },
  { name: 'path-index-mismatch', from: named('valid'), signer: named('valid'), tamper: 'parent', note: "a parent index that does not follow from the offset" },
];

const cases = specs.map((s) => {
  const a: WF.KeyAddr = { ps, layer: LAYER, period: BigInt(s.signer.period), key: BigInt(s.signer.offset) };
  let sig = WF.sign(secret, a, unhex(s.signer.digest));
  if (s.tamper === 'sig') sig = sig.map((x, i) => (i === 5 ? (x + 1n) % P : x));
  const presentedTree = trees.get(BigInt(s.from.period))!;
  let p = WT.path(presentedTree, s.pathFor ?? s.from.offset);
  if (s.tamper === 'sibling') p = p.map((x, i) => (i === 3 ? { ...x, sibling: (x.sibling + 1n) % P } : x));
  if (s.tamper === 'parent') p = p.map((x, i) => (i === 0 ? { ...x, parent: x.parent + 1n } : x));
  const leafValue = WF.impliedPublicKey({ ...a, period: BigInt(s.from.period), key: BigInt(s.from.offset) }, unhex(s.from.digest), sig);
  const implied = WT.rootFromPath(ps, LAYER, BigInt(s.from.period), leafValue, s.from.offset, p);
  const registered = root(BigInt(s.signer.period));
  return {
    name: s.name,
    note: s.note,
    layer: Number(LAYER),
    period: s.from.period,
    offset: s.from.offset,
    message: s.from.message,
    digest: s.from.digest,
    public_key: registered.toString(),
    key_commitment: hex(WF.keyCommitment(ps, registered)),
    signature: sig.map(String),
    path: p.map((x) => ({ sibling: x.sibling.toString(), parent: Number(x.parent) })),
    implied_root: implied === undefined ? null : implied.toString(),
    valid: implied === registered,
  };
});

const expect: Record<string, boolean> = {
  valid: true, 'valid-other-leaf': true, 'valid-second-key': true, 'reuse-same-key': true,
  'tampered-signature': false, 'wrong-message': false, 'wrong-offset': false, 'wrong-path': false, 'path-index-mismatch': false,
};
for (const c of cases) if (c.valid !== expect[c.name]) throw new Error(`${c.name}: valid is ${c.valid}, expected ${expect[c.name]}`);

writeFileSync(new URL('../vectors/wots-tree.json', import.meta.url), JSON.stringify({
  instance: 'tree',
  note: "Field-hash WOTS+ (vectors/wots-field.json's scheme) under a Merkle tree of 2^10 one-time keys, the shape of Tesseract's hash-KES bottom tree, every hash over Midnight's transientHash. Generated by src/vectors-tree.ts. Not a Tesseract key format, and transientHash is not guaranteed to persist between Midnight upgrades.",
  params: { w: 16, len: 35, height: WT.HEIGHT, chain_value: 'BLS12-381 scalar field element (decimal)' },
  test_secret: sha.test_secret,
  pub_seed: sha.pub_seed,
  roots: { '0': root(0n).toString(), '3': root(3n).toString() },
  cases,
}, null, 2) + '\n');
console.log(`wrote vectors/wots-tree.json: ${cases.length} cases`);

// The contract's circuits against this implementation.
const { pureCircuits } = await import(new URL('../managed/tesseract_wots_tree/contract/index.js', import.meta.url).pathname);
let failures = 0;
const check = (ok: boolean, what: string) => {
  console.log(`${ok ? 'ok  ' : 'FAIL'}  ${what}`);
  if (!ok) failures++;
};
const lv0 = trees.get(0n)!;
check(pureCircuits.fhNode(ps, LAYER, 0n, 4n, 2n, 11n, 12n) === WT.node(ps, LAYER, 0n, 4, 2, 11n, 12n), 'fhNode matches');
for (const c of cases) {
  const sig = WF.toFieldSig(c.signature.map(BigInt));
  const leafValue = pureCircuits.fhImpliedPublicKey(ps, LAYER, BigInt(c.period), BigInt(c.offset), unhex(c.digest), sig);
  const p = c.path.map((x) => ({ sibling: BigInt(x.sibling), parent: BigInt(x.parent) }));
  let r: string | null;
  try {
    r = pureCircuits.fhRootFromPath(ps, LAYER, BigInt(c.period), leafValue, BigInt(c.offset), p).toString();
  } catch {
    r = null;
  }
  check(r === c.implied_root, `fhRootFromPath matches (${c.name}${r === null ? ': refused' : ''})`);
}
check(lv0.at(-1)![0] === root(0n), 'tree root');
if (failures) {
  console.log(`${failures} check(s) failed`);
  process.exit(1);
}
console.log('the contract agrees with src/wots-tree.ts');
