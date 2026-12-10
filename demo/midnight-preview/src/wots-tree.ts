// A Merkle tree of field-hash WOTS+ keys (2^10, or 2^17 as in
// Tesseract's bottom tree), off chain: the shape of
// Tesseract's hash-KES bottom tree (src/hashkes.rs, Tree and
// root_from_path), with every hash over transientHash. Written against
// compact-runtime's builtins, independently of the contract
// (contract/tesseract_wots_tree.compact); vectors-tree.ts checks they agree.
import * as RT from '@midnight-ntwrk/compact-runtime';
import * as WF from './wots-field.js';


type T<A> = RT.CompactType<A>;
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
const U64 = new RT.CompactTypeUnsignedInteger(18446744073709551615n, 8);
const NODE = new Tuple([new RT.CompactTypeBytes(32), new RT.CompactTypeBytes(16), U64, U64, U64, U64, RT.CompactTypeField, RT.CompactTypeField] as T<unknown>[]);

/** th_F("tesseract/hkes-fh/node", ps, [layer, period, level, parent], [l, r]) */
export const node = (ps: Uint8Array, layer: bigint, period: bigint, level: number, parent: number, l: bigint, r: bigint): bigint =>
  RT.transientHash(NODE, [WF.pad32('tesseract/hkes-fh/node'), ps, layer, period, BigInt(level), BigInt(parent), l, r]);

/** Leaf j: the one-time public key at key index j. */
export const leaf = (secret: Uint8Array, ps: Uint8Array, layer: bigint, period: bigint, j: number): bigint =>
  WF.publicKey(secret, { ps, layer, period, key: BigInt(j) });

/** All levels of the tree over `leaves` (a power of two), leaves first. */
export const levels = (ps: Uint8Array, layer: bigint, period: bigint, leaves: bigint[]): bigint[][] => {
  const height = Math.log2(leaves.length);
  if (!Number.isInteger(height) || height < 1) throw new Error('a tree has a power of two leaves');
  const out = [leaves];
  for (let lvl = 0; lvl < height; lvl++) {
    const prev = out[lvl];
    out.push(Array.from({ length: prev.length / 2 }, (_, k) => node(ps, layer, period, lvl, k, prev[2 * k], prev[2 * k + 1])));
  }
  return out;
};

export type PathStep = { sibling: bigint; parent: bigint };

/** The authentication path of leaf `index`: each sibling and parent index. */
export const path = (lv: bigint[][], index: number): PathStep[] => {
  const p: PathStep[] = [];
  let i = index;
  for (let lvl = 0; lvl < lv.length - 1; lvl++) {
    p.push({ sibling: lv[lvl][i ^ 1], parent: BigInt(i >> 1) });
    i >>= 1;
  }
  return p;
};

/** The root a leaf and its path imply, or undefined if the path's parent
 * indices do not follow from `index`. */
export const rootFromPath = (ps: Uint8Array, layer: bigint, period: bigint, leafValue: bigint, index: number, p: PathStep[]): bigint | undefined => {
  let acc = leafValue;
  let i = BigInt(index);
  for (const [lvl, s] of p.entries()) {
    const right = i === 2n * s.parent + 1n;
    if (!right && i !== 2n * s.parent) return undefined;
    acc = right ? node(ps, layer, period, lvl, Number(s.parent), s.sibling, acc) : node(ps, layer, period, lvl, Number(s.parent), acc, s.sibling);
    i = s.parent;
  }
  return i === 0n ? acc : undefined;
};
