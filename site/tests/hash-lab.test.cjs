const { test } = require('node:test');
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { runInNewContext } = require('node:vm');
const { execFileSync } = require('node:child_process');

function element(value = '') {
  return {
    value, children: [], handlers: {}, dataset: {},
    set innerHTML(html) { this.children = Array.from({length: html === '<i></i>'.repeat(256) ? 256 : 0}, () => element()); },
    set textContent(s) { this.text = s; this.children = []; },
    get textContent() { return (this.text || '') + this.children.map(c => typeof c === 'string' ? c : c.textContent).join(''); },
    appendChild(c) { this.children.push(c); },
    append(...c) { this.children.push(...c); },
    addEventListener(k, f) { this.handlers[k] = f; },
    fire(k) { this.handlers[k]({currentTarget: this}); }
  };
}
function setup() {
  const ids = Object.fromEntries(['hash-input','digest','bitgrid','readout','flip','hash-bytes','copy'].map(k => [k, element()]));
  ids['hash-input'].value = 'sample';
  const window = {matchMedia: () => ({matches: true})};
  const document = {getElementById: k => ids[k], querySelectorAll: () => [], querySelector: () => null, createElement: () => element()};
  runInNewContext(readFileSync(require('node:path').join(__dirname, '../app.js'), 'utf8'), {window, document, TextEncoder, Uint8Array, navigator: {}});
  return {ids, window};
}
const reference = bytes => execFileSync('python3', ['-c', 'import hashlib,sys;print(hashlib.blake2b(bytes.fromhex(sys.argv[1]),digest_size=32).hexdigest())', Buffer.from(bytes).toString('hex')], {encoding:'utf8'}).trim();

test('UTF-8 and block-boundary hash vectors match independent hashlib', () => {
  const {window} = setup();
  for (const s of ['', 'abc', 'Θεά 🦉', 'a'.repeat(127), 'a'.repeat(128), 'a'.repeat(129), 'a'.repeat(256), 'a'.repeat(257), 'a'.repeat(385), 'a'.repeat(1000)]) {
    assert.equal(window.tesseractBlake2b256(s), reference(Buffer.from(s)));
  }
});
test('flip toggles exactly one actual byte bit and is reversible for Unicode and controls', () => {
  const {ids} = setup();
  for (const s of ['🦉', 'é', 'a', '\\u000b', 'a'.repeat(128)]) {
    ids['hash-input'].value=s;
    ids['hash-input'].fire('input');
    const raw=Buffer.from(s), original=ids.digest.textContent;
    raw[raw.length-1]^=1;
    ids.flip.fire('click');
    assert.equal(ids.digest.textContent, reference(raw));
    assert.equal(ids['hash-input'].value, s);
    assert.match(ids['hash-bytes'].textContent, /^Modified bytes/);
    ids.flip.fire('click');
    assert.equal(ids.digest.textContent, original);
    assert.match(ids['hash-bytes'].textContent, /^UTF-8 bytes/); // second toggle restored them
    ids['hash-input'].fire('input');
    assert.match(ids.readout.textContent, /0 of 256 bits/);
  }
});
test('empty input hashes correctly without inventing a byte', () => {
  const {ids} = setup();
  ids['hash-input'].value='';
  ids['hash-input'].fire('input');
  assert.equal(ids.flip.disabled,true);
  ids.flip.fire('click');
  assert.equal(ids.digest.textContent,reference(Buffer.alloc(0)));
});

test('page load does not mutate the sample input', () => {
  const {ids} = setup();
  assert.equal(ids['hash-input'].value, 'sample');
  assert.equal(ids.digest.textContent, reference(Buffer.from('sample')));
  assert.match(ids['hash-bytes'].textContent, /^UTF-8 bytes \(6\): 73 61 6d 70 6c 65$/);
});
