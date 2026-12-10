// WOTS+ over Midnight's field hash (transientHash), off chain: key
// generation, signing and verification, written against compact-runtime's
// hash builtins and independently of the contract's circuits
// (contract/wots_field_core.compact). vectors-field.ts checks that the two
// agree.
//
// The scheme is the SHA-256 instance's (w = 16, 35 chains of 15 steps, the
// same message digest, digits and checksum); only the chain hash and the
// key compression change. Chain values are field elements.
import * as RT from '@midnight-ntwrk/compact-runtime';

type T<A> = RT.CompactType<A>;

/** A Compact tuple's runtime type, built from its element types. */
class Tuple implements T<unknown[]> {
  constructor(private readonly ts: T<unknown>[]) {}
  alignment(): RT.Alignment {
    return this.ts.flatMap((t) => t.alignment());
  }
  fromValue(v: RT.Value): unknown[] {
    return this.ts.map((t) => t.fromValue(v));
  }
  toValue(xs: unknown[]): RT.Value {
    return this.ts.flatMap((t, i) => t.toValue(xs[i]));
  }
}

const B16 = new RT.CompactTypeBytes(16);
const B32 = new RT.CompactTypeBytes(32);
const U64 = new RT.CompactTypeUnsignedInteger(18446744073709551615n, 8);
const F = RT.CompactTypeField;
const VF2 = new RT.CompactTypeVector(2, F);
const VF16x2 = new RT.CompactTypeVector(16, VF2);
const VF3 = new RT.CompactTypeVector(3, F);

const STEP = new Tuple([B32, B16, U64, U64, U64, U64, U64, F] as T<unknown>[]);
const SECRET = new Tuple([B32, B32, B16, U64, U64, U64, U64] as T<unknown>[]);
const COMPRESS = new Tuple([B32, B16, U64, U64, U64, VF16x2, VF3] as T<unknown>[]);
const COMMIT = new Tuple([B32, B16, B32] as T<unknown>[]);

/** Compact's pad(32, s): s in UTF-8, zero-filled to 32 bytes. */
export const pad32 = (s: string): Uint8Array => {
  const out = new Uint8Array(32);
  out.set(new TextEncoder().encode(s));
  return out;
};

export const LEN = 35;
export const W = 16;

/** Which one-time key: the address the chains are hashed under. */
export type KeyAddr = { ps: Uint8Array; layer: bigint; period: bigint; key: bigint };

/** th_F("tesseract/hkes-fh/f", ps, [layer, period, key, chain, step], x) */
export const step = (a: KeyAddr, chain: number, j: number, x: bigint): bigint =>
  RT.transientHash(STEP, [pad32('tesseract/hkes-fh/f'), a.ps, a.layer, a.period, a.key, BigInt(chain), BigInt(j), x]);

/** Walk chain `chain` from position `from` to position `to`. */
export const walk = (a: KeyAddr, chain: number, x: bigint, from: number, to: number): bigint => {
  for (let j = from; j < to; j++) x = step(a, chain, j, x);
  return x;
};

/** The 35 base-16 digits of a 16-byte digest: 32 nibbles, high first, then
 * the checksum sum(15 - d) in three big-endian digits. */
export const digits = (digest: Uint8Array): number[] => {
  const ds = [...digest].flatMap((b) => [b >> 4, b & 15]);
  const csum = ds.reduce((s, d) => s + (W - 1 - d), 0);
  return [...ds, (csum >> 8) & 15, (csum >> 4) & 15, csum & 15];
};

/** Chain i's secret start, derived from a 32-byte secret (off chain only). */
export const secretStart = (secret: Uint8Array, a: KeyAddr, chain: number): bigint =>
  RT.transientHash(SECRET, [pad32('tesseract/hkes-fh/sk'), secret, a.ps, a.layer, a.period, a.key, BigInt(chain)]);

/** The compressed public key of 35 chain ends. */
export const compress = (a: KeyAddr, ends: bigint[]): bigint =>
  RT.transientHash(COMPRESS, [
    pad32('tesseract/hkes-fh/wots-pk'), a.ps, a.layer, a.period, a.key,
    Array.from({ length: 16 }, (_, k) => [ends[2 * k], ends[2 * k + 1]]),
    ends.slice(32, 35),
  ]);

/** The 32 bytes a registration publishes for a public key root. */
export const keyCommitment = (ps: Uint8Array, root: bigint): Uint8Array =>
  RT.persistentHash(COMMIT, [pad32('tesseract/hkes-fh/pk'), ps, RT.upgradeFromTransient(root)]);

export const publicKey = (secret: Uint8Array, a: KeyAddr): bigint =>
  compress(a, Array.from({ length: LEN }, (_, i) => walk(a, i, secretStart(secret, a, i), 0, W - 1)));

export const sign = (secret: Uint8Array, a: KeyAddr, digest: Uint8Array): bigint[] =>
  digits(digest).map((d, i) => walk(a, i, secretStart(secret, a, i), 0, d));

export const impliedPublicKey = (a: KeyAddr, digest: Uint8Array, sig: bigint[]): bigint =>
  compress(a, digits(digest).map((d, i) => walk(a, i, sig[i], d, W - 1)));

/** The contract's WotsFieldSig: chains 2k and 2k+1 paired, then 3 checksum chains. */
export const toFieldSig = (sig: bigint[]) => {
  if (sig.length !== LEN) throw new Error('a WOTS+ signature has 35 chain values');
  return { msg: Array.from({ length: 16 }, (_, k) => [sig[2 * k], sig[2 * k + 1]]), csum: sig.slice(32, 35) };
};
