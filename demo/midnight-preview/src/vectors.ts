// The shared test vectors (examples/wots_vectors.rs) in the shapes the
// contract takes.
import { readFileSync } from 'node:fs';
import { VARIANT, IS_FIELD } from './contract.js';

export type VectorCase = {
  name: string;
  layer: number;
  period: number;
  offset: number;
  message: string;
  digest: string;
  public_key: string;
  key_commitment: string;
  signature: string[];
  valid: boolean;
  /** Tree vectors only: the leaf's authentication path. */
  path?: { sibling: string; parent: number }[];
};

export type Vectors = { instance: string; pub_seed: string; test_secret: string; cases: VectorCase[] };

export const unhex = (s: string): Uint8Array => Uint8Array.from(Buffer.from(s, 'hex'));
export const hex = (b: Uint8Array): string => Buffer.from(b).toString('hex');

/** The vectors for this variant: SHA-256 chains, or field-hash chains
 * (vectors/wots-field.json, from src/vectors-field.ts). */
export const loadVectors = (instance: 'sha256' | 'field' | 'tree' | 'tree17' = IS_FIELD ? (VARIANT as 'field' | 'tree' | 'tree17') : 'sha256'): Vectors =>
  JSON.parse(readFileSync(new URL(`../vectors/wots-${instance}.json`, import.meta.url), 'utf8')) as Vectors;

export const caseNamed = (v: Vectors, name: string): VectorCase => {
  const c = v.cases.find((x) => x.name === name);
  if (!c) throw new Error(`no vector named ${name}`);
  return c;
};

/** The contract's WotsSig (or WotsFieldSig): chains 2k and 2k+1 paired, then
 * 3 checksum chains. Field signatures are decimal strings in the vectors. */
export type WotsSig = { msg: (Uint8Array | bigint)[][]; csum: (Uint8Array | bigint)[] };

export const toWotsSig = (sig: string[], instance = 'sha256'): WotsSig => {
  if (sig.length !== 35) throw new Error('a WOTS+ signature has 35 chain values');
  const xs = instance === 'sha256' || instance === 'blake2b' ? sig.map(unhex) : sig.map(BigInt);
  return {
    msg: Array.from({ length: 16 }, (_, k) => [xs[2 * k], xs[2 * k + 1]]),
    csum: xs.slice(32, 35),
  };
};

/** verifyWots's arguments after the registrant id, for one vector case. */
export const verifyArgs = (v: Vectors, c: VectorCase) => {
  const args = [unhex(v.pub_seed), BigInt(c.layer), BigInt(c.period), BigInt(c.offset), unhex(c.message), toWotsSig(c.signature, v.instance)] as const;
  // The tree variant also takes the leaf's authentication path.
  if (!v.instance.startsWith('tree')) return args;
  return [...args, (c.path ?? []).map((s) => ({ sibling: BigInt(s.sibling), parent: BigInt(s.parent) }))] as const;
};

/** The split contract's inputs for one case: beginVerify's arguments after
 * the registrant id, and verifyChains's 12 groups of 3 chain values (chains
 * 3g..3g+2, in the order wots::sign emits them). The last group's third
 * slot is padding (chain 35 does not exist) and holds zeros. */
export const SPLIT_GROUPS = 12;
export const splitArgs = (v: Vectors, c: VectorCase) => {
  if (c.signature.length !== 35) throw new Error('a WOTS+ signature has 35 chain values');
  const xs = [...c.signature.map(unhex), new Uint8Array(16)];
  return {
    begin: [unhex(v.pub_seed), BigInt(c.layer), BigInt(c.period), BigInt(c.offset), unhex(c.message)] as const,
    groups: Array.from({ length: SPLIT_GROUPS }, (_, g) => xs.slice(3 * g, 3 * g + 3)),
  };
};
