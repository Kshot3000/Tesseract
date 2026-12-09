// Wallet keys from the existing Preview wallet's secret, read from the
// environment at run time. Follows Midnight's "Run a wallet in Node.js"
// guide (wallet SDK 2.0.1).
//
// The secret is never written, printed or logged by this demo, and it must
// never be committed: supply it as an environment secret.
import { Buffer } from 'node:buffer';
import { HDWallet, Roles, createKeystore, validateMnemonic } from '@midnightntwrk/wallet-sdk';
import { mnemonicToSeedSync } from '@scure/bip39';
import { NETWORK_ID } from './config.js';

export const seedFromMnemonic = (phrase: string): Uint8Array => {
  const mnemonic = phrase.trim().toLowerCase().split(/\s+/).join(' ');
  if (!validateMnemonic(mnemonic)) throw new Error('Not a valid BIP-39 recovery phrase.');
  return mnemonicToSeedSync(mnemonic);
};

/** Decode a hex seed, rejecting anything Buffer.from would silently truncate. */
export const seedFromHex = (hex: string): Uint8Array => {
  if (!/^(?:[0-9a-fA-F]{2}){16,64}$/.test(hex))
    throw new Error('A hex seed must be 32 to 128 hex characters.');
  return Buffer.from(hex, 'hex');
};

/** WALLET_MNEMONIC (24 words) or WALLET_SEED (hex), from the environment. */
export const readSeed = (): Uint8Array => {
  if (process.env.WALLET_MNEMONIC) return seedFromMnemonic(process.env.WALLET_MNEMONIC);
  if (process.env.WALLET_SEED) return seedFromHex(process.env.WALLET_SEED.trim());
  throw new Error('Set WALLET_MNEMONIC or WALLET_SEED (as an environment secret, never in a file in this repo).');
};

export const deriveWalletKeys = (seed: Uint8Array) => {
  const hd = HDWallet.fromSeed(seed);
  if (hd.type !== 'seedOk') throw new Error('Invalid seed');
  const result = hd.hdWallet
    .selectAccount(0)
    .selectRoles([Roles.Zswap, Roles.NightExternal, Roles.Dust])
    .deriveKeysAt(0);
  if (result.type !== 'keysDerived') throw new Error('Key derivation failed');
  hd.hdWallet.clear();
  const seeds = {
    shielded: result.keys[Roles.Zswap],
    unshielded: result.keys[Roles.NightExternal],
    dust: result.keys[Roles.Dust],
  };
  return {
    seeds,
    unshieldedKeystore: createKeystore({ kind: 'schnorr', secret: seeds.unshielded }, NETWORK_ID),
  };
};

export type WalletKeys = ReturnType<typeof deriveWalletKeys>;
