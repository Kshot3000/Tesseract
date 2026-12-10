// Private state and the one witness: the registrant's secret. The registrant
// id on the ledger is persistentHash(pad(32, "tesseract/demo/registrant"),
// secret). The secret is generated once, kept in the encrypted private
// state store (midnight-level-db/, git-ignored), and never printed.
import { randomBytes } from 'node:crypto';
import type { WitnessContext } from '@midnight-ntwrk/compact-runtime';

export type DemoPrivateState = { readonly registrantSecret: Uint8Array };

export const newPrivateState = (): DemoPrivateState => ({ registrantSecret: new Uint8Array(randomBytes(32)) });

export const witnesses = {
  registrantSecret: ({ privateState }: WitnessContext<unknown, DemoPrivateState>): [DemoPrivateState, Uint8Array] => [
    privateState,
    privateState.registrantSecret,
  ],
};
