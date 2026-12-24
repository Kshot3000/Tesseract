// Test wallets for the testnet run: made once, kept outside the repository
// in ~/.tesseract-testnet (readable by its owner only), never printed.
//
//     npm run wallets     # make them if needed, print the addresses to fund
//
// They are for Cardano Preprod and Midnight Preview and must never hold
// anything of value.
import { randomBytes } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { generateSeedPhrase, walletFromSeed } from '@lucid-evolution/lucid';
import { HDWallet, Roles, createKeystore } from '@midnightntwrk/wallet-sdk';

export const DIR = process.env.TESSERACT_TESTNET_DIR ?? join(homedir(), '.tesseract-testnet');
const FILE = join(DIR, 'secrets.json');

/** The run's secrets. */
export const secrets = () => {
  if (!existsSync(FILE)) {
    mkdirSync(DIR, { recursive: true, mode: 0o700 });
    const hex = () => randomBytes(32).toString('hex');
    const made = {
      cardanoSeed: generateSeedPhrase(),
      l2Users: hex(),
      midnightOperator: hex(),
      midnightReceiver: hex(),
      attestors: [hex(), hex(), hex()],
      privateStatePassword: `T3st-${randomBytes(18).toString('base64url')}`,
    };
    writeFileSync(FILE, JSON.stringify(made), { mode: 0o600, flag: 'wx' });
  }
  return JSON.parse(readFileSync(FILE, 'utf8'));
};

/** The operator pays every Cardano fee; the vault keeps the script; the
 *  payee only ever receives. */
export const cardanoAddress = (seed, accountIndex) =>
  walletFromSeed(seed, { accountIndex, addressType: 'Enterprise', network: 'Preprod' });

export const midnightKeys = (seedHex) => {
  const hd = HDWallet.fromSeed(Buffer.from(seedHex, 'hex'));
  if (hd.type !== 'seedOk') throw new Error('invalid seed');
  const got = hd.hdWallet
    .selectAccount(0)
    .selectRoles([Roles.Zswap, Roles.NightExternal, Roles.Dust])
    .deriveKeysAt(0);
  if (got.type !== 'keysDerived') throw new Error('key derivation failed');
  hd.hdWallet.clear();
  const seeds = {
    shielded: got.keys[Roles.Zswap],
    unshielded: got.keys[Roles.NightExternal],
    dust: got.keys[Roles.Dust],
  };
  return { seeds, keystore: createKeystore({ kind: 'schnorr', secret: seeds.unshielded }, 'preview') };
};

if (import.meta.url === `file://${process.argv[1]}`) {
  const s = secrets();
  console.log('Cardano Preprod, operator: ', cardanoAddress(s.cardanoSeed, 0).address);
  console.log('Midnight Preview, operator:', midnightKeys(s.midnightOperator).keystore.getBech32Address().asString());
}
