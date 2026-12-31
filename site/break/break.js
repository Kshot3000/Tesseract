'use strict';
const $ = (id) => document.getElementById(id);
const ERAS = [
  ['Classical', 'Ed25519'],
  ['Hybrid', 'Ed25519 and hash KES'],
  ['Post-quantum only', 'hash KES'],
];
const SIGNATURES = {
  BadClassicalSignature: 'an Ed25519 signature',
  BadKesSignature: 'a hash KES signature',
};

const worker = new Worker('worker.js?v=1');
const waiting = new Map();
let asked = 0;
worker.onmessage = ({data: {id, result, error}}) => {
  const {resolve, reject} = waiting.get(id);
  waiting.delete(id);
  if (error) reject(new Error(error));
  else resolve(result);
};
worker.onerror = () => fail();
const ask = (step, input) => new Promise((resolve, reject) => {
  waiting.set(++asked, {resolve, reject});
  worker.postMessage({id: asked, step, ...input});
});

let chain = [];
let buttons = [];
let picked = 0;
let written = false; // the visitor has typed a payment of their own

const calm = matchMedia('(prefers-reduced-motion: reduce)');
const pause = (ms) => new Promise((done) => setTimeout(done, calm.matches ? 0 : ms));
const ofEra = (era) => chain.flatMap((b, i) => (b.era === era ? [i] : []));
const middle = (era) => {
  const all = ofEra(era);
  return all[Math.floor(all.length / 2)];
};

function clear() {
  for (const b of buttons) b.classList.remove('forged', 'refused');
  $('verdict').replaceChildren();
}

function pick(i) {
  picked = i;
  clear();
  buttons.forEach((b, n) => b.setAttribute('aria-pressed', String(n === i)));
  $('number').textContent = i + 1;
  $('was').textContent = chain[i].says;
  if (!written) $('says').value = `${chain[i].says.split(' ')[0]} pays me 5000 ada`;
}

function draw() {
  buttons = chain.map((block, i) => {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'block';
    b.textContent = i + 1;
    b.setAttribute('aria-label', `Block ${i + 1}: ${block.says}`);
    b.addEventListener('click', () => pick(i));
    return b;
  });
  $('eras').replaceChildren(...ERAS.map(([name, signature], era) => {
    const part = document.createElement('div');
    part.className = `part part-${era}`;
    const title = document.createElement('h2');
    title.textContent = name;
    const needs = document.createElement('p');
    needs.textContent = `Signed with ${signature}`;
    const blocks = document.createElement('div');
    blocks.className = 'blocks';
    blocks.append(...ofEra(era).map((i) => buttons[i]));
    part.append(title, needs, blocks);
    return part;
  }));
}

const range = (a, b) => (a === b ? `block ${a}` : `blocks ${a} to ${b}`);

function verdict({from, accepted, refused}, power) {
  const stop = from + accepted + 1;
  const needs = SIGNATURES[refused] || 'something';
  let main;
  let more;
  if (!refused) {
    main = `You rewrote ${range(from + 1, chain.length)}, up to the end of the chain.`;
    more = power === 3
      ? 'Two unrelated kinds of signature had to fail for this.'
      : 'Only the hash signatures protect this era. The hybrid era before it still holds.';
  } else if (accepted) {
    main = `You rewrote ${range(from + 1, stop - 1)}. Block ${stop} stopped you, because it needs ${needs} that you can’t make.`;
    more = `Your version is ${stop - 1} blocks long and the original is ${chain.length}, so nodes keep the original. A chain that never leaves the classical era has no block ${stop} to stop you.`;
  } else {
    main = `Refused. Block ${stop} needs ${needs} that you can’t make.`;
    more = power ? 'The keys you have are not the ones this block needs.' : 'Without keys you can’t change anything.';
    if (power === 1 && chain[from].era === 1) more = 'You signed it with the right Ed25519 key, and that is not enough.';
    if (power === 2 && chain[from].era === 1) more = 'You made the hash KES signature, and that is not enough.';
  }
  const say = document.createElement('span');
  say.textContent = main;
  const small = document.createElement('small');
  small.textContent = more;
  if (refused) {
    const code = document.createElement('code');
    code.textContent = refused;
    small.append(' The ledger’s own error is ', code, '.');
  }
  $('verdict').replaceChildren(say, small);
}

$('says').addEventListener('input', () => {
  written = true;
  clear();
});
for (const id of ['quantum', 'flaw']) $(id).addEventListener('change', clear);

$('attack').addEventListener('submit', async (event) => {
  event.preventDefault();
  if ($('go').disabled) return;
  const power = Number($('quantum').checked) + 2 * Number($('flaw').checked);
  clear();
  $('go').disabled = true;
  for (const b of buttons) b.disabled = true;
  try {
    const outcome = await ask('forge', {from: picked, says: $('says').value, power});
    const end = picked + outcome.accepted;
    for (let i = picked; i < end; i++) {
      buttons[i].classList.add('forged');
      await pause(60);
    }
    if (outcome.refused) buttons[end].classList.add('refused');
    verdict(outcome, power);
    $('go').disabled = false;
    for (const b of buttons) b.disabled = false;
  } catch {
    fail();
  }
});

function fail() {
  $('go').disabled = true;
  $('go').textContent = 'Not available';
  $('verdict').textContent = 'The ledger could not run in this browser. Reload the page to try again.';
}

async function fillTable() {
  for (const row of document.querySelectorAll('#results tbody tr')) {
    for (const [era, cell] of [...row.querySelectorAll('td')].entries()) {
      const {accepted} = await ask('forge', {from: middle(era), says: 'Ana pays me 5000 ada', power: Number(row.dataset.power)});
      cell.textContent = accepted ? 'Rewritten' : 'Holds';
      cell.className = accepted ? 'fell' : 'held';
    }
  }
}

(async () => {
  try {
    chain = await ask('load', {});
    draw();
    pick(middle(0));
    $('go').textContent = 'Rewrite the chain';
    $('go').disabled = false;
    await fillTable();
  } catch {
    fail();
  }
})();
