// The three attestors of the testnet run: keys on one machine, not three
// parties. `l2attestor` (../src/bin/l2attestor.rs) keeps each one's hash-based
// key for the way back. The ids they have on Midnight are in wallets.mjs.
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';

const tool = new URL('../../target/release/l2attestor', import.meta.url).pathname;
const run = (base, i, ...args) =>
  execFileSync(tool, [join(base, `attestor-${i + 1}`), ...args.map(String)], { encoding: 'utf8' }).trim();

/** What the Cardano contract holds for attestor `i` of `rollup`. */
export const attestorKey = (base, i, rollup) => run(base, i, 'key', rollup);

/** Its signature on entry `index` of the Midnight contract's `returns`. */
export const signReturn = (base, i, rollup, { index, key, amount }) =>
  run(base, i, 'sign', rollup, index, key, amount);
