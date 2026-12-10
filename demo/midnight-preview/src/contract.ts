// The compiled contract module, loaded at run time so the rest of the demo
// typechecks before the contract has been compiled.
//
// Four variants of the same contract, chosen with DEMO_VARIANT:
//   single (default)  managed/tesseract_wots: verifyWots checks a signature in
//                     one transaction (one k = 23 circuit).
//   split             managed/tesseract_wots_split: beginVerify, 12 x
//                     verifyChains and finishVerify check it in 14
//                     transactions (largest circuit k = 19).
//   field             managed/tesseract_wots_field: verifyWotsField checks
//                     a signature whose chains run over transientHash, in
//                     one transaction (k = 17). Different keys (F8).
//   tree              managed/tesseract_wots_tree: verifyWotsTree, the same
//                     under a tree of 2^10 one-time keys, one registration
//                     for 1,024 signatures (k = 17).
//   tree17            managed/tesseract_wots_tree17: the same at height 17,
//                     the size of Tesseract's bottom tree: 131,072
//                     signatures per registration (k = 17).
import { existsSync } from 'node:fs';

export type Variant = 'single' | 'split' | 'field' | 'tree' | 'tree17';
const v = process.env.DEMO_VARIANT ?? 'single';
if (v !== 'single' && v !== 'split' && v !== 'field' && v !== 'tree' && v !== 'tree17') throw new Error(`DEMO_VARIANT must be single, split, field, tree or tree17, not ${v}`);
export const VARIANT: Variant = v;
/** A many-time key: a tree of one-time keys under one registration. */
export const IS_TREE = VARIANT === 'tree' || VARIANT === 'tree17';
/** The field-hash instance (field, tree, tree17). */
export const IS_FIELD = VARIANT === 'field' || IS_TREE;
/** The tree's height, for the tree variants. */
export const TREE_HEIGHT = VARIANT === 'tree17' ? 17 : 10;

const NAMES = { single: 'tesseract_wots', split: 'tesseract_wots_split', field: 'tesseract_wots_field', tree: 'tesseract_wots_tree', tree17: 'tesseract_wots_tree17' } as const;
const ALL_CIRCUITS = {
  single: ['registerPqKey', 'verifyWots'],
  split: ['registerPqKey', 'beginVerify', 'verifyChains', 'finishVerify'],
  field: ['registerPqKey', 'verifyWotsField'],
  tree: ['registerPqKey', 'verifyWotsTree'],
  tree17: ['registerPqKey', 'verifyWotsTree'],
} as const;

export const CONTRACT_NAME = NAMES[VARIANT];
export const MANAGED_DIR = new URL(`../managed/${CONTRACT_NAME}`, import.meta.url).pathname;
export const CIRCUITS: readonly string[] = ALL_CIRCUITS[VARIANT];
export type DemoCircuit = string;
/** The one-transaction verification circuit (not used by the split variant). */
export const VERIFY_CIRCUIT = { single: 'verifyWots', split: 'verifyWots', field: 'verifyWotsField', tree: 'verifyWotsTree', tree17: 'verifyWotsTree' }[VARIANT];
/** Suffix of this variant's results files and npm scripts. */
export const SUFFIX = VARIANT === 'single' ? '' : `-${VARIANT}`;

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
  if (!existsSync(entry)) throw new Error(`${entry} not found: run \`npm run compile${VARIANT === 'single' ? '' : `:${VARIANT}`}\` first`);
  return (await import(entry)) as ContractModule;
};
