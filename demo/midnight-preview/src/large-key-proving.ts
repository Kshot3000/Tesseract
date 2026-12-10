// Proving with prover keys over 1 GiB (finding F7 in ../README.md).
//
// Midnight.js 6.0.0 sends the circuit's prover key to the proof server in
// every /prove request, and builds that request body in 32-bit WebAssembly
// (createProvingPayload). Measured here, that fails with "RuntimeError:
// unreachable" once the prover key is somewhere between 1.00 and 1.25 GiB.
// The split contract's verifyChains key is 1.34 GiB (k = 20).
//
// This module builds the same request body outside WebAssembly: it asks
// createProvingPayload for the body with a small random stand-in key, then
// replaces the stand-in, and its length prefix, with the real key. The
// length prefixes are SCALE-style compact integers. `selfTest` checks the
// result is byte-identical to createProvingPayload's on keys that fit; the
// demo runs it before every use. Keys under 1 GiB go through Midnight.js
// unchanged.
import { randomBytes } from 'node:crypto';
import { httpClientProvingProvider } from '@midnightntwrk/midnight-js-http-client-proof-provider';
import { CostModel, Transaction, createProvingPayload } from '@midnightntwrk/midnight-js-protocol/v9';
import { ProofServerError, createProofProviderFromHandlers, type ProofProvider, type ZKConfigProvider } from '@midnightntwrk/midnight-js-types';

type KeyMaterial = { proverKey: Uint8Array; verifierKey: Uint8Array; ir: Uint8Array };

/** Keys at or above this size bypass createProvingPayload. */
export const LARGE_KEY_BYTES = 2 ** 30;

/** SCALE compact encoding of a length. */
export const compactLength = (n: number): Uint8Array => {
  if (!Number.isSafeInteger(n) || n < 0) throw new Error(`bad length ${n}`);
  if (n < 2 ** 6) return Uint8Array.of(n << 2);
  if (n < 2 ** 14) return Uint8Array.of(((n << 2) | 1) & 0xff, n >> 6);
  if (n < 2 ** 30) {
    const v = n * 4 + 2;
    return Uint8Array.of(v & 0xff, (v >>> 8) & 0xff, (v >>> 16) & 0xff, (v >>> 24) & 0xff);
  }
  const bytes: number[] = [];
  for (let x = n; x > 0; x = Math.floor(x / 256)) bytes.push(x % 256);
  return Uint8Array.of(((bytes.length - 4) << 2) | 3, ...bytes);
};

const STAND_IN_BYTES = 1 << 16; // encodes in 4 bytes, like any key >= 16 KiB

/** createProvingPayload's output, built without passing the prover key
 * through WebAssembly. */
export const provingPayload = (preimage: Uint8Array, bindingInput: bigint | undefined, km: KeyMaterial): Uint8Array => {
  const standIn = randomBytes(STAND_IN_BYTES);
  const base = Buffer.from(createProvingPayload(preimage, bindingInput, { ...km, proverKey: standIn }));
  const at = base.indexOf(standIn);
  const prefix = Buffer.from(compactLength(STAND_IN_BYTES));
  if (at < prefix.length || !base.subarray(at - prefix.length, at).equals(prefix) || base.indexOf(standIn, at + 1) !== -1) {
    throw new Error('proving payload layout is not the one this module expects; refusing to build it');
  }
  return Buffer.concat([
    base.subarray(0, at - prefix.length),
    compactLength(km.proverKey.length),
    km.proverKey,
    base.subarray(at + STAND_IN_BYTES),
  ]);
};

/** Checks provingPayload against createProvingPayload on stand-in keys of
 * sizes that exercise every length encoding, up to `maxBytes` (by default
 * 2^30, the smallest length in the big-integer encoding large keys use, and
 * still within what createProvingPayload can build). Throws on any difference. */
export const selfTest = (preimage: Uint8Array, km: KeyMaterial, maxBytes = LARGE_KEY_BYTES): number => {
  let n = 0;
  for (const size of [10, 63, 64, 1000, 16383, 16384, 70_000, 5_000_000, maxBytes]) {
    const proverKey = randomBytes(size);
    const want = Buffer.from(createProvingPayload(preimage, undefined, { ...km, proverKey }));
    const got = Buffer.from(provingPayload(preimage, undefined, { ...km, proverKey }));
    if (!want.equals(got)) throw new Error(`provingPayload differs from createProvingPayload for a ${size}-byte key`);
    n++;
  }
  return n;
};

const post = async (url: string, body: Uint8Array, timeout: number): Promise<Uint8Array> => {
  const res = await fetch(url, {
    method: 'POST',
    body: body as unknown as BodyInit,
    headers: { 'Content-Type': 'application/octet-stream' },
    redirect: 'manual',
    signal: AbortSignal.timeout(timeout),
  });
  if (!res.ok) throw new ProofServerError(`Failed Proof Server response: url="${url}", code="${res.status}"`, res.status);
  return new Uint8Array(await res.arrayBuffer());
};

/** httpClientProvingProvider, with prove() building the request itself for
 * prover keys of `threshold` bytes or more. The default is the Midnight.js
 * limit; the Preview run passes a lower one, because WebAssembly memory
 * grown to hold a large key is never returned, and the proof server needs
 * that memory (F7). */
export const largeKeyProvingProvider = (url: string, zk: ZKConfigProvider<string>, timeout: number, threshold = LARGE_KEY_BYTES) => {
  const inner = httpClientProvingProvider(url, zk, { timeout });
  const proveUrl = `${url.replace(/\/$/, '')}/prove`;
  return {
    check: (preimage: Uint8Array, keyLocation: string) => inner.check(preimage, keyLocation, timeout),
    lookupKey: (keyLocation: string) => inner.lookupKey(keyLocation),
    async prove(preimage: Uint8Array, keyLocation: string, bindingInput?: bigint): Promise<Uint8Array> {
      const km = (await inner.lookupKey(keyLocation)) as KeyMaterial | undefined;
      if (!km || km.proverKey.length < threshold) return inner.prove(preimage, keyLocation, bindingInput, timeout);
      return post(proveUrl, provingPayload(preimage, bindingInput, km), timeout);
    },
  };
};

/** httpClientProofProvider (ledger 9 only), over largeKeyProvingProvider. */
export const largeKeyProofProvider = (url: string, zk: ZKConfigProvider<string>, timeout: number, threshold = LARGE_KEY_BYTES): ProofProvider => {
  const pp = largeKeyProvingProvider(url, zk, timeout, threshold);
  return createProofProviderFromHandlers({
    v8: async () => {
      throw new Error('ledger 8 transactions are not supported; Preview runs ledger 9');
    },
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    v9: (tx: any) => tx.deserialize({ v9: Transaction }).prove(pp, CostModel.initialCostModel()),
  });
};
