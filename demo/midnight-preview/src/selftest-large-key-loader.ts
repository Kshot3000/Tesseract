// Checks the prover-key path for keys over 2 GiB (finding F7), on a real
// file of that size: no k=23 key exists yet, so it builds a synthetic
// compactc bundle whose "big" circuit has a random prover key of
// LOADER_TEST_BYTES (default 2.2 GiB), entered in a copy of compactc's real
// manifest with its size and SHA-256. Then:
//
//  1. Midnight.js's NodeZkConfigProvider fails on it (the finding);
//  2. LargeFileZkConfigProvider returns it byte for byte, and small keys
//     unchanged;
//  3. a key with one byte flipped, and a key the manifest does not list,
//     are refused under the default integrity mode;
//  4. largeKeyProvingProvider sends the whole /prove request intact to a
//     stand-in proof server, which hashes what it receives.
//
//     npm run compile:split && npm run selftest:large-key-loader
//
// Needs about LOADER_TEST_BYTES times 2.5 of memory (measured at 2.2 GiB:
// see the README) and that much disk
// under the system temporary directory; it deletes its files afterwards.
import { createHash, randomBytes } from 'node:crypto';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { mkdirSync, mkdtempSync, copyFileSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { open } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import * as path from 'node:path';
import { NodeZkConfigProvider } from '@midnightntwrk/midnight-js-node-zk-config-provider';
import { ZkArtifactIntegrityError } from '@midnightntwrk/midnight-js-utils';
import { MANAGED_DIR } from './contract.js';
import { LargeFileZkConfigProvider, READ_FILE_LIMIT } from './large-key-loader.js';
import { largeKeyProvingProvider, provingPayload } from './large-key-proving.js';
import { contractPreimage } from './selftest-large-key.js';

const SIZE = Number(process.env.LOADER_TEST_BYTES ?? String(Math.round(2.2 * 2 ** 30)));
if (SIZE < READ_FILE_LIMIT) throw new Error('LOADER_TEST_BYTES must be at least 2 GiB to test anything');
// Node's Hash.update also refuses inputs over 2 GiB, so hash in chunks.
const sha = (b: Uint8Array) => {
  const h = createHash('sha256');
  for (let i = 0; i < b.length; i += 2 ** 30) h.update(b.subarray(i, Math.min(b.length, i + 2 ** 30)));
  return h.digest('hex');
};

let failures = 0;
const check = (ok: boolean, what: string) => {
  console.log(`${ok ? 'ok  ' : 'FAIL'}  ${what}`);
  if (!ok) failures++;
};
const rejects = async (what: string, f: () => Promise<unknown>, test: (e: unknown) => boolean) => {
  try {
    await f();
    check(false, `${what}: was accepted`);
  } catch (e) {
    check(test(e), `${what}: refused (${String(e).slice(0, 90)})`);
  }
};

// The synthetic bundle: the real registerPqKey artifacts, plus "big".
const dir = mkdtempSync(path.join(tmpdir(), 'tesseract-large-key-'));
try {
  for (const d of ['compiler', 'keys', 'zkir']) mkdirSync(path.join(dir, d));
  copyFileSync(path.join(MANAGED_DIR, 'compiler/contract-info.json'), path.join(dir, 'compiler/contract-info.json'));
  for (const f of ['keys/registerPqKey.prover', 'keys/registerPqKey.verifier', 'zkir/registerPqKey.bzkir']) {
    copyFileSync(path.join(MANAGED_DIR, f), path.join(dir, f));
  }
  copyFileSync(path.join(MANAGED_DIR, 'keys/registerPqKey.verifier'), path.join(dir, 'keys/big.verifier'));
  copyFileSync(path.join(MANAGED_DIR, 'zkir/registerPqKey.bzkir'), path.join(dir, 'zkir/big.bzkir'));

  const bigFile = path.join(dir, 'keys/big.prover');
  const h = createHash('sha256');
  const fh = await open(bigFile, 'w');
  for (let done = 0; done < SIZE; ) {
    const chunk = randomBytes(Math.min(64 * 2 ** 20, SIZE - done));
    h.update(chunk);
    await fh.write(chunk, 0, chunk.length, done);
    done += chunk.length;
  }
  await fh.close();
  const bigHash = h.digest('hex');

  const manifest = JSON.parse(readFileSync(path.join(MANAGED_DIR, 'compiler/contract-manifest.json'), 'utf8'));
  const entry = (file: string) => ({ type: 'file', size: readFileSync(file).length, hash: sha(readFileSync(file)) });
  manifest.keys['big.prover'] = { type: 'file', size: SIZE, hash: bigHash };
  manifest.keys['big.verifier'] = entry(path.join(dir, 'keys/big.verifier'));
  manifest.zkir['big.bzkir'] = entry(path.join(dir, 'zkir/big.bzkir'));
  writeFileSync(path.join(dir, 'compiler/contract-manifest.json'), JSON.stringify(manifest, null, 2));
  console.log(`synthetic bundle: a ${SIZE}-byte prover key, sha-256 ${bigHash.slice(0, 16)}...`);

  // 1. The finding.
  await rejects('NodeZkConfigProvider on the large key', () => new NodeZkConfigProvider<string>(dir).getProverKey('big'),
    (e) => (e as NodeJS.ErrnoException).code === 'ERR_FS_FILE_TOO_LARGE');

  // 2. The loader.
  const zk = new LargeFileZkConfigProvider<string>(dir);
  // Each large buffer is dropped once checked, so that at most two copies
  // of the key are alive at a time.
  let t0 = performance.now();
  let key: Uint8Array | undefined = await zk.getProverKey('big');
  const loadMs = Math.round(performance.now() - t0);
  check(key.length === SIZE && sha(key) === bigHash, `LargeFileZkConfigProvider returns the large key byte for byte (${loadMs} ms, integrity check included)`);
  key = undefined;
  const small = await zk.getProverKey('registerPqKey');
  check(sha(small) === sha(readFileSync(path.join(dir, 'keys/registerPqKey.prover'))), 'small keys are served unchanged');

  // 4 (before the tamper test changes the file). The whole /prove request,
  // through the stand-in proof server.
  const received: { bytes: number; hash: string }[] = [];
  const server = createServer((req, res) => {
    const rh = createHash('sha256');
    let n = 0;
    req.on('data', (c: Buffer) => {
      rh.update(c);
      n += c.length;
    });
    req.on('end', () => {
      received.push({ bytes: n, hash: rh.digest('hex') });
      res.writeHead(200, { 'Content-Type': 'application/octet-stream' }).end(Buffer.from('stand-in proof'));
    });
  });
  await new Promise<void>((r) => server.listen(0, '127.0.0.1', r));
  const url = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
  const preimage = await contractPreimage();
  // The request the proof server should receive, built first and kept only
  // as its length and hash.
  let km: { proverKey: Uint8Array; verifierKey: Uint8Array; zkir: Uint8Array } | undefined = await zk.get('big');
  let want: Uint8Array | undefined = provingPayload(preimage, undefined, { proverKey: km.proverKey, verifierKey: km.verifierKey, ir: km.zkir });
  const wantBytes = want.length;
  const wantHash = sha(want);
  km = undefined;
  want = undefined;
  t0 = performance.now();
  const proof = await largeKeyProvingProvider(url, zk, 30 * 60 * 1000).prove(preimage, 'big');
  const sendMs = Math.round(performance.now() - t0);
  server.close();
  check(Buffer.from(proof).toString() === 'stand-in proof', 'prove() returns the proof server\'s answer');
  check(received.length === 1 && received[0].bytes === wantBytes && received[0].hash === wantHash,
    `the proof server receives the whole request, ${wantBytes} bytes, intact (${sendMs} ms to load, build and send)`);

  // 3. Refusals.
  const tf = await open(bigFile, 'r+');
  const at = Math.floor(SIZE / 2);
  const b = Buffer.alloc(1);
  await tf.read(b, 0, 1, at);
  await tf.write(Buffer.of(b[0] ^ 1), 0, 1, at);
  await tf.close();
  await rejects('a large key with one byte flipped', () => new LargeFileZkConfigProvider<string>(dir).getProverKey('big'),
    (e) => e instanceof ZkArtifactIntegrityError);
  delete manifest.keys['big.prover'];
  writeFileSync(path.join(dir, 'compiler/contract-manifest.json'), JSON.stringify(manifest, null, 2));
  await rejects('a large key the manifest does not list', () => new LargeFileZkConfigProvider<string>(dir).getProverKey('big'),
    (e) => e instanceof ZkArtifactIntegrityError);
} finally {
  rmSync(dir, { recursive: true, force: true });
}

if (failures) {
  console.error(`${failures} check(s) failed`);
  process.exit(1);
}
console.log('prover keys over 2 GiB load, verify and send intact');
