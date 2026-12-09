// The compiled contract module (managed/tesseract_wots, from `npm run
// compile`), loaded at run time so the rest of the demo typechecks before
// the contract has been compiled.
import { existsSync } from 'node:fs';

export const MANAGED_DIR = new URL('../managed/tesseract_wots', import.meta.url).pathname;
export const CIRCUITS = ['registerPqKey', 'verifyWots'] as const;
export type DemoCircuit = (typeof CIRCUITS)[number];

// eslint-disable-next-line @typescript-eslint/no-explicit-any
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
  if (!existsSync(entry)) throw new Error(`${entry} not found: run \`npm run compile\` first`);
  return (await import(entry)) as ContractModule;
};
