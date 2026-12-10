// The compiled contract module, loaded at run time so the rest of the demo
// typechecks before the contract has been compiled.
//
// Two variants of the same contract, chosen with DEMO_VARIANT:
//   single (default)  managed/tesseract_wots: verifyWots checks a signature in
//                     one transaction (one k = 23 circuit).
//   split             managed/tesseract_wots_split: beginVerify, 7 x
//                     verifyChains and finishVerify check it in nine
//                     transactions (largest circuit k = 20).
import { existsSync } from 'node:fs';

export type Variant = 'single' | 'split';
const v = process.env.DEMO_VARIANT ?? 'single';
if (v !== 'single' && v !== 'split') throw new Error(`DEMO_VARIANT must be single or split, not ${v}`);
export const VARIANT: Variant = v;

const NAMES = { single: 'tesseract_wots', split: 'tesseract_wots_split' } as const;
const ALL_CIRCUITS = {
  single: ['registerPqKey', 'verifyWots'],
  split: ['registerPqKey', 'beginVerify', 'verifyChains', 'finishVerify'],
} as const;

export const CONTRACT_NAME = NAMES[VARIANT];
export const MANAGED_DIR = new URL(`../managed/${CONTRACT_NAME}`, import.meta.url).pathname;
export const CIRCUITS: readonly string[] = ALL_CIRCUITS[VARIANT];
export type DemoCircuit = string;

export type ContractModule = {
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  Contract: new (witnesses: any) => any;
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  ledger: (state: unknown) => any;
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  pureCircuits: any;
};

export const loadContract = async (): Promise<ContractModule> => {
  const entry = `${MANAGED_DIR}/contract/index.js`;
  if (!existsSync(entry)) throw new Error(`${entry} not found: run \`npm run compile${VARIANT === 'split' ? ':split' : ''}\` first`);
  return (await import(entry)) as ContractModule;
};
