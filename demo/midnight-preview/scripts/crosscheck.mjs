// Cross-check: a circuit-by-circuit model of contract/tesseract_wots.compact,
// hashing with Compact's own persistentHash, against the Rust reference's
// SHA-256 WOTS+ instance (vectors/wots-sha256.json, from
// `cargo run --example wots_vectors`).
//
//     node scripts/crosscheck.mjs
//
// Every hash goes through @midnight-ntwrk/compact-runtime's persistentHash
// (the function a compiled circuit calls) with the same tuple types the
// contract declares, and the digit arithmetic copies the contract's (no
// bitwise operators: nibbles by comparison, every chain step computed and
// selected). Agreement with the vectors shows the contract's layouts and
// logic compute the Rust instance byte for byte. It does not replace
// compiling the contract: it cannot catch a Compact type error.
import * as rt from '@midnight-ntwrk/compact-runtime';
import { readFileSync } from 'node:fs';

const hex = (b) => Buffer.from(b).toString('hex');
const unhex = (s) => Uint8Array.from(Buffer.from(s, 'hex'));
const enc = new TextEncoder();

// Compact types as compiled contracts describe them. A tuple's descriptor
// concatenates its fields' alignments and values.
const U32 = new rt.CompactTypeUnsignedInteger(4294967295n, 4);
const U64 = new rt.CompactTypeUnsignedInteger(18446744073709551615n, 8);
const B = (n) => new rt.CompactTypeBytes(n);
const Vec = (n, t) => new rt.CompactTypeVector(n, t);
const Tuple = (...types) => ({
  alignment: () => types.flatMap((t) => t.alignment()),
  toValue: (vs) => types.flatMap((t, i) => t.toValue(vs[i])),
});
// pad(n, "s"): the string's UTF-8 bytes, zero-padded to n.
const pad = (n, s) => {
  const out = new Uint8Array(n);
  out.set(enc.encode(s));
  return out;
};
const slice16 = (h) => h.slice(0, 16);
const n = BigInt;

// circuit thF
const T_F = Tuple(U32, B(16), U64, B(16), U64, U64, U64, U64, U64, U64, U64, B(16));
const thF = (ps, layer, period, key, chain, step, x) =>
  slice16(rt.persistentHash(T_F,
    [16n, pad(16, 'tesseract/hkes/f'), 16n, ps, 40n, layer, period, key, chain, step, 16n, x]));

// circuit chainEnd: fold over j = 0..14, step iff j >= d
const chainEnd = (ps, layer, period, key, chain, d, x) => {
  let v = x;
  for (let j = 0; j < 15; j++) {
    const stepped = thF(ps, layer, period, key, chain, n(j), v); // computed either way
    v = j >= d ? stepped : v;
  }
  return v;
};

// circuit hiNibble / nibbles
const hiNibble = (b) =>
  [16, 32, 48, 64, 80, 96, 112, 128, 144, 160, 176, 192, 208, 224, 240]
    .reduce((acc, m) => (b >= m ? acc + 1 : acc), 0);
const nibbles = (b) => {
  const hi = hiNibble(b);
  return [hi, b - hi * 16];
};

// circuit msgDigits / csumDigits
const msgDigits = (digest) => Array.from(digest, nibbles);
const csumDigits = (ds) => {
  const sum = ds.reduce((acc, p) => acc + p[0] + p[1], 0);
  const csum = 480 - sum;
  const c0 = csum >= 256 ? 1 : 0;
  const ls = nibbles(csum - c0 * 256);
  return [c0, ls[0], ls[1]];
};

// circuit compress
const T_PK = Tuple(U32, B(22), U64, B(16), U64, U64, U64, U64, U64, Vec(16, Vec(2, B(16))), Vec(3, B(16)));
const compress = (ps, layer, period, key, msgEnds, csumEnds) =>
  slice16(rt.persistentHash(T_PK,
    [22n, pad(22, 'tesseract/hkes/wots-pk'), 16n, ps, 24n, layer, period, key, 560n, msgEnds, csumEnds]));

// circuit impliedPublicKey
const impliedPublicKey = (ps, layer, period, key, digest, sig) => {
  const ds = msgDigits(digest);
  const cs = csumDigits(ds);
  const msgEnds = sig.msg.map((x, k) => [
    chainEnd(ps, layer, period, key, n(2 * k), ds[k][0], x[0]),
    chainEnd(ps, layer, period, key, n(2 * k + 1), ds[k][1], x[1]),
  ]);
  const csumEnds = sig.csum.map((x, i) => chainEnd(ps, layer, period, key, n(32 + i), cs[i], x));
  return { pk: compress(ps, layer, period, key, msgEnds, csumEnds), digits: [...ds.flat(), ...cs] };
};

// circuit messageDigest
const T_MSG = Tuple(U32, B(18), U64, B(16), U64, U64, U64, U64, B(32));
const messageDigest = (ps, period, offset, message) =>
  slice16(rt.persistentHash(T_MSG,
    [18n, pad(18, 'tesseract/hkes/msg'), 16n, ps, 16n, period, offset, 32n, message]));

// circuit keyCommitment
const T_KC = Tuple(U32, B(17), U64, B(16), U64, B(16));
const keyCommitment = (ps, root) =>
  rt.persistentHash(T_KC, [17n, pad(17, 'tesseract/hkes/pk'), 16n, ps, 16n, root]);

// The split of a 35-value signature into the contract's WotsSig.
const toWotsSig = (sig) => ({
  msg: Array.from({ length: 16 }, (_, k) => [sig[2 * k], sig[2 * k + 1]]),
  csum: sig.slice(32, 35),
});

const v = JSON.parse(readFileSync(new URL('../vectors/wots-sha256.json', import.meta.url)));
const ps = unhex(v.pub_seed);
let failures = 0;
for (const c of v.cases) {
  const [layer, period, offset] = [n(c.layer), n(c.period), n(c.offset)];
  const digest = messageDigest(ps, period, offset, unhex(c.message));
  const { pk, digits } = impliedPublicKey(ps, layer, period, offset, digest, toWotsSig(c.signature.map(unhex)));
  // verifyWots accepts iff the implied key's commitment is the registered one
  const accepted = hex(keyCommitment(ps, pk)) === c.key_commitment;
  const checks = {
    digest: hex(digest) === c.digest,
    digits: JSON.stringify(digits) === JSON.stringify(c.digits),
    implied_public_key: hex(pk) === c.implied_public_key,
    key_commitment: hex(keyCommitment(ps, unhex(c.public_key))) === c.key_commitment,
    th_f_step_example: hex(thF(ps, 1n, 0n, 7n, 0n, 0n, new Uint8Array(16))) === c.th_f_step_example,
    verdict: accepted === c.valid,
  };
  const ok = Object.values(checks).every(Boolean);
  if (!ok) failures++;
  console.log(`${ok ? 'agree' : 'DISAGREE'}  ${c.name.padEnd(20)} valid=${c.valid}`, ok ? '' : checks);
}

// Digit edge cases the vectors may not reach: every byte value's nibbles,
// and the checksum's extremes (all-zero digest: csum 480; all-0xff: 0).
for (let b = 0; b < 256; b++) {
  const [hi, lo] = nibbles(b);
  if (hi !== b >> 4 || lo !== (b & 15)) { failures++; console.log(`DISAGREE nibbles(${b})`); }
}
const edge = (byte, want) => {
  const got = csumDigits(msgDigits(new Uint8Array(16).fill(byte)));
  if (JSON.stringify(got) !== JSON.stringify(want)) { failures++; console.log(`DISAGREE csum(${byte})`, got); }
};
edge(0x00, [1, 14, 0]); // 480 = 0x1e0
edge(0xff, [0, 0, 0]);

if (failures) {
  console.error(`${failures} check(s) disagree`);
  process.exit(1);
}
console.log(`the contract's circuits, modelled over compact-runtime's persistentHash, agree with the Rust SHA-256 instance on all ${v.cases.length} cases and the digit edge cases`);
