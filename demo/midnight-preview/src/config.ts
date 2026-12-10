// Midnight Preview only. This demo refuses every other network: see
// assertPreview below, which every script calls before it builds a wallet.
//
// Endpoints from Midnight's environment reference (docs: guides/
// networks-and-environments, Preview tab). The proof server runs locally,
// as on every network, because it sees the private inputs.
export const NETWORK_ID = 'preview';

export const CONFIG = {
  indexerHttpUrl: 'https://indexer.preview.midnight.network/api/v4/graphql',
  indexerWsUrl: 'wss://indexer.preview.midnight.network/api/v4/graphql/ws',
  node: 'https://rpc.preview.midnight.network',
  proofServer: process.env.PROOF_SERVER_URL ?? 'http://127.0.0.1:6300',
};

/**
 * Preview block explorers, from the same reference. Transaction ids are
 * recorded as returned; look them up in any of these.
 */
export const EXPLORERS = [
  'https://preview.midnightexplorer.com/',
  'https://midnight-preview.subscan.io/',
  'https://explorer.1am.xyz/?network=preview',
];

/**
 * Refuse to run against anything but Midnight Preview: the node must
 * identify itself as `Midnight Preview` over RPC (`system_chain`).
 */
export const assertPreview = async (): Promise<void> => {
  const res = await fetch(CONFIG.node, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'system_chain', params: [] }),
  });
  const { result } = (await res.json()) as { result?: string };
  if (result !== 'Midnight Preview') {
    throw new Error(`Refusing to run: node reports chain ${JSON.stringify(result)}, not "Midnight Preview".`);
  }
};
