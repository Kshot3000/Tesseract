// Sync the existing Preview wallet and report its balances, to check it is
// funded before the run. Prints balances only: no seed, no key, no address.
import { unshieldedToken } from '@midnightntwrk/midnight-js-protocol/v9';
import { assertPreview } from './config.js';
import { deriveWalletKeys, readSeed } from './keys.js';
import { buildWallet, loadWalletState, saveWalletState, walletStateFile } from './wallet.js';

await assertPreview();
const keys = deriveWalletKeys(readSeed());
const stateFile = walletStateFile(keys);
const wallet = await buildWallet(keys, await loadWalletState(stateFile));
const state = await wallet.waitForSyncedState();
console.log(`tNIGHT (STAR): ${state.unshielded.balances[unshieldedToken().raw] ?? 0n}`);
console.log(`DUST (SPECK): ${state.dust.balance(new Date())}`);
await saveWalletState(wallet, stateFile);
await wallet.stop();
