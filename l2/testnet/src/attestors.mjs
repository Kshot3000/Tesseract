// The three attestors of the testnet run: keys of one test wallet, not three
// parties. Each has a Midnight id and an Ed25519 key for the way back, both
// from the same secret.
import { createHash, createPrivateKey, createPublicKey, sign } from 'node:crypto';
import { returnDigest } from '../../midnight/src/return.mjs';

const ed25519 = (secret) => {
  const seed = createHash('sha256').update('tesseract/l2/testnet-attestor').update(Buffer.from(secret, 'hex')).digest();
  // The fixed PKCS #8 header of an Ed25519 key.
  const der = Buffer.concat([Buffer.from('302e020100300506032b657004220420', 'hex'), seed]);
  return createPrivateKey({ key: der, format: 'der', type: 'pkcs8' });
};

/** The attestor's Ed25519 key, as the Cardano contract holds it. */
export const verifyingKey = (secret) =>
  createPublicKey(ed25519(secret)).export({ format: 'der', type: 'spki' }).subarray(-32).toString('hex');

/** Its signature on entry `index` of the Midnight contract's `returns`. */
export const signReturn = (secret, rollup, { index, key, amount }) =>
  sign(null, returnDigest(rollup, index, key, amount), ed25519(secret)).toString('hex');
