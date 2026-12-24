// What an attestor signs for one entry of `returns`: return_digest of
// l2/src/settlement.rs. `rollup` (the settlement script hash) and `key` are hex.
import { createHash } from 'node:crypto';

const u64 = (n) => {
  const b = Buffer.alloc(8);
  b.writeBigUInt64LE(BigInt(n));
  return b;
};
const u32 = (n) => u64(n).subarray(0, 4);

export function returnDigest(rollup, index, key, amount) {
  const domain = Buffer.from('tesseract/l2/return');
  const body = Buffer.concat([Buffer.from(rollup, 'hex'), u64(index), Buffer.from(key, 'hex'), u64(amount)]);
  return createHash('sha256')
    .update(Buffer.concat([u32(domain.length), domain, u64(body.length), body]))
    .digest();
}
