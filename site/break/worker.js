'use strict';
// Runs the ledger's rules off the page's own thread.
let engine;

const put = (bytes) => {
  // Making room can move the memory, so it comes before the view of it.
  const at = engine.input(bytes.length);
  new Uint8Array(engine.memory.buffer, at, bytes.length).set(bytes);
};
const answer = () => JSON.parse(new TextDecoder().decode(
  new Uint8Array(engine.memory.buffer, engine.text_at(), engine.text_len())));

async function get(name) {
  const response = await fetch(name);
  if (!response.ok) throw new Error(`${name}: ${response.status}`);
  return response.arrayBuffer();
}

const steps = {
  async load() {
    const [code, chain] = await Promise.all([get('break.wasm'), get('chain.bin')]);
    engine = (await WebAssembly.instantiate(code, {})).instance.exports;
    put(new Uint8Array(chain));
    if (!engine.load_chain()) throw new Error('chain.bin does not decode');
    return answer();
  },
  forge({from, says, power}) {
    put(new TextEncoder().encode(says));
    engine.forge(from, power);
    return answer();
  },
};

let line = Promise.resolve();
self.onmessage = ({data: {id, step, ...input}}) => {
  line = line.then(async () => {
    try {
      self.postMessage({id, result: await steps[step](input)});
    } catch (error) {
      self.postMessage({id, error: String(error.message || error)});
    }
  });
};
