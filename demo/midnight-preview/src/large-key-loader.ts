// Loading prover keys over 2 GiB (finding F7 in ../README.md).
//
// Midnight.js's NodeZkConfigProvider reads every artifact with fs.readFile,
// and Node refuses to read a file over 2 GiB that way
// (ERR_FS_FILE_TOO_LARGE). An extrapolated k=23 prover key is about 11.5 GB.
//
// LargeFileZkConfigProvider serves the same compactc output directory as
// NodeZkConfigProvider and delegates everything to it, except a prover key
// whose file is 2 GiB or more. That key it reads in chunks into one buffer,
// then puts through Midnight.js's own integrity check
// (verifyZkArtifactIntegrity: size and SHA-256 against compactc's
// compiler/contract-manifest.json), under the same options and the same
// default ('require') as NodeZkConfigProvider. A key that fails the check is
// refused exactly as NodeZkConfigProvider would refuse it.
import { open, readFile, stat } from 'node:fs/promises';
import * as path from 'node:path';
import { NodeZkConfigProvider } from '@midnightntwrk/midnight-js-node-zk-config-provider';
import {
  ZKConfigProvider,
  createProverKey,
  type ProverKey,
  type VerifierKey,
  type ZKIR,
} from '@midnightntwrk/midnight-js-types';
import {
  ZK_MANIFEST_DIR,
  ZK_MANIFEST_FILE_NAME,
  ZkArtifactIntegrityError,
  assertManifestHash,
  assertSafeName,
  parseZkArtifactManifest,
  verifyZkArtifactIntegrity,
} from '@midnightntwrk/midnight-js-utils';

/** Node's fs.readFile limit: files of this size or more need chunked reads. */
export const READ_FILE_LIMIT = 2 ** 31 - 1;
/** Bytes per read; one read may not exceed 2 GiB either. */
const CHUNK = 2 ** 30;

type IntegrityOptions = ConstructorParameters<typeof NodeZkConfigProvider>[1];

/** Reads a whole file of any size into one buffer, in chunks. */
export const readLargeFile = async (file: string): Promise<Buffer> => {
  const { size } = await stat(file);
  const out = Buffer.allocUnsafe(size);
  const fh = await open(file, 'r');
  try {
    let done = 0;
    while (done < size) {
      const { bytesRead } = await fh.read(out, done, Math.min(CHUNK, size - done), done);
      if (bytesRead === 0) throw new Error(`${file} ended after ${done} of ${size} bytes`);
      done += bytesRead;
    }
  } finally {
    await fh.close();
  }
  return out;
};

export class LargeFileZkConfigProvider<K extends string> extends ZKConfigProvider<K> {
  private readonly inner: NodeZkConfigProvider<K>;

  constructor(
    private readonly directory: string,
    private readonly integrityOptions: NonNullable<IntegrityOptions> = {},
  ) {
    super();
    this.inner = new NodeZkConfigProvider<K>(directory, integrityOptions);
  }

  getZKIR(circuitId: K): Promise<ZKIR> {
    return this.inner.getZKIR(circuitId);
  }

  getVerifierKey(circuitId: K): Promise<VerifierKey> {
    return this.inner.getVerifierKey(circuitId);
  }

  getArtifactRuntimeVersion(): Promise<string> {
    return this.inner.getArtifactRuntimeVersion();
  }

  async getProverKey(circuitId: K): Promise<ProverKey> {
    assertSafeName(circuitId, 'circuitId');
    const file = path.resolve(this.directory, 'keys', `${circuitId}.prover`);
    if (path.dirname(file) !== path.resolve(this.directory, 'keys')) throw new Error(`Invalid circuitId: ${JSON.stringify(circuitId)}`);
    const { size } = await stat(file);
    if (size < READ_FILE_LIMIT) return this.inner.getProverKey(circuitId);
    const bytes = await readLargeFile(file);
    verifyZkArtifactIntegrity({
      manifest: await this.manifest(),
      relativePath: `keys/${circuitId}.prover`,
      bytes,
      mode: this.integrityOptions.verify ?? 'require',
      onWarn: this.integrityOptions.onWarn,
    });
    return createProverKey(bytes);
  }

  /** compactc's manifest, read and checked as NodeZkConfigProvider does. */
  private async manifest() {
    const file = path.resolve(this.directory, ZK_MANIFEST_DIR, ZK_MANIFEST_FILE_NAME);
    let bytes: Buffer;
    try {
      bytes = await readFile(file);
    } catch (e) {
      if ((e as NodeJS.ErrnoException).code !== 'ENOENT') throw e;
      if (this.integrityOptions.expectedManifestHash !== undefined) {
        throw new ZkArtifactIntegrityError(`Expected ZK artifact manifest at ${file} but it was not found`, { cause: e });
      }
      return undefined;
    }
    if (this.integrityOptions.expectedManifestHash !== undefined) assertManifestHash(bytes, this.integrityOptions.expectedManifestHash);
    return parseZkArtifactManifest(bytes.toString('utf-8'));
  }
}
