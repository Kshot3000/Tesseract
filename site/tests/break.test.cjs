'use strict';
// Runs the attacks of site/break on the files the page serves.
const {test} = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const file = (name) => fs.readFileSync(path.join(__dirname, '../break', name));

test('each attacker rewrites what the page says', async () => {
  const {instance: {exports: engine}} = await WebAssembly.instantiate(file('break.wasm'), {});
  const put = (bytes) => {
    const at = engine.input(bytes.length);
    new Uint8Array(engine.memory.buffer, at, bytes.length).set(bytes);
  };
  const answer = () => JSON.parse(Buffer.from(engine.memory.buffer, engine.text_at(), engine.text_len()).toString());

  put(file('chain.bin').subarray(0, 1000));
  assert.equal(engine.load_chain(), 0, 'a cut file is refused');
  put(file('chain.bin'));
  assert.equal(engine.load_chain(), 1);
  const chain = answer();

  const nothing = 0;
  const quantum = 1;
  const flaw = 2;
  const ed25519 = 'BadClassicalSignature';
  const kes = 'BadKesSignature';
  // For each era: the error that stops the first block, or how it goes on.
  const expected = [
    [nothing, [ed25519, ed25519, kes]],
    [quantum, ['era', kes, kes]],
    [flaw, [ed25519, ed25519, 'end']],
    [quantum | flaw, ['end', 'end', 'end']],
  ];
  for (const [power, results] of expected) {
    results.forEach((result, era) => {
      const from = chain.findIndex((b) => b.era === era) + 2;
      const after = chain.filter((b, i) => i >= from && b.era === era).length;
      put(Buffer.from('"Ana" pays me 5000 ₳'));
      engine.forge(from, power);
      const outcome = answer();
      const name = `power ${power}, era ${era}`;
      if (result === 'end') assert.deepEqual(outcome, {from, accepted: chain.length - from, refused: null}, name);
      else if (result === 'era') assert.deepEqual(outcome, {from, accepted: after, refused: kes}, name);
      else assert.deepEqual(outcome, {from, accepted: 0, refused: result}, name);
    });
  }
});
