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

const steps = {
  async load() {
    const response = await fetch('break.wasm');
    if (!response.ok) throw new Error(`break.wasm: ${response.status}`);
    engine = (await WebAssembly.instantiate(await response.arrayBuffer(), {})).instance.exports;
    engine.load_chain();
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
