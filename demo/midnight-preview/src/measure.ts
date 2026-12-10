// Measurement wrappers: time every proof, record every transaction's size.
// Nothing here sees a key or a seed.
import type { MidnightProvider, ProofProvider } from '@midnightntwrk/midnight-js-types';

export type ProofRecord = { ms: number; unprovenBytes: number; provenBytes: number };
export type SubmitRecord = { txId: string; finalizedBytes: number };

export const proofLog: ProofRecord[] = [];
export const submitLog: SubmitRecord[] = [];

export const timedProofProvider = (inner: ProofProvider): ProofProvider => ({
  supportedEras: inner.supportedEras,
  proveTx: async (unproven, config) => {
    const t0 = performance.now();
    const proven = await inner.proveTx(unproven, config);
    proofLog.push({
      ms: Math.round(performance.now() - t0),
      unprovenBytes: unproven.serialize().length,
      provenBytes: proven.serialize().length,
    });
    return proven;
  },
});

export const recordingMidnightProvider = (inner: MidnightProvider): MidnightProvider => ({
  supportedEras: inner.supportedEras,
  submitTx: async (tx) => {
    const finalizedBytes = tx.serialize().length;
    const txId = await inner.submitTx(tx);
    submitLog.push({ txId, finalizedBytes });
    return txId;
  },
});

/** Take the records added since `mark` (a pair of log lengths). */
export const mark = () => [proofLog.length, submitLog.length] as const;
export const since = (m: readonly [number, number]) => ({
  proofs: proofLog.slice(m[0]),
  submits: submitLog.slice(m[1]),
});
