// Render the Tesseract evidence video: frames from scene.html (draw(t) at
// 30 fps, in headless Chromium via Playwright), music from music.mjs, muxed
// by ffmpeg.
//
//     node video/evidence/render.mjs site/media/tesseract-evidence.mp4   # the whole video
//     node video/evidence/render.mjs --stills dir [t1,t2,...]             # PNGs, to check layout
//
// Data the scene shows that is not typed into it: every transaction of the
// four Midnight Preview runs (demo/midnight-preview/results), the Blake2b-256
// digests (blake2b.mjs, the site's code), and the Rust test count, which
// RUST_TESTS sets from `cargo test` (the number passed at the last render
// otherwise).
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import * as path from 'node:path';
import { createRequire } from 'node:module';
import { DURATION, SECTIONS } from './timeline.mjs';
import { blake2b256 } from './blake2b.mjs';

const RUST_TESTS = 255; // root crate, `cargo test --release`, 2026-12-11: 255 passed, 0 failed

// Playwright is pre-installed globally (not a dependency of the demo), which
// require() resolves and an ESM import does not.
const { chromium } = createRequire(import.meta.url)('playwright');
const HERE = path.dirname(new URL(import.meta.url).pathname);
const FPS = 30;
const RESULTS = path.join(HERE, '../../demo/midnight-preview/results');
const RUNS = [
  ['split', ['WOTS+ over SHA-256, Tesseract\'s own', 'one verification split over 14 transactions']],
  ['field', ["WOTS+ over Midnight's field hash", 'one verification, one transaction']],
  ['tree', ['A tree of 1,024 keys, one registration', 'two leaves verified']],
  ['tree17', ['A tree of 131,072 keys, one registration', 'leaves 7 and 131,071 verified']],
];
const runs = RUNS.map(([name, what]) => {
  const run = JSON.parse(readFileSync(path.join(RESULTS, `preview-run-${name}.json`), 'utf8'));
  if (run.network !== 'preview') throw new Error(`${name}: not a Preview run`);
  const txs = Object.values(run).filter((v) => v && typeof v === 'object' && 'status' in v);
  const heights = txs.map((v) => v.blockHeight);
  return { name, what, txs: txs.length, ok: txs.filter((v) => v.status === 'SucceedEntirely').length,
    first: Math.min(...heights), last: Math.max(...heights), verifications: Number(run.ledgerAfter.verifications) };
});
// The site's hash-lab sample; each step flips one bit of one character.
const flip = (s, i) => s.slice(0, i) + String.fromCharCode(s.charCodeAt(i) ^ 1) + s.slice(i + 1);
const inputs = ['slot 142857, epoch 412, pool 7f3b'];
for (const i of [32, 10, 19]) inputs.push(flip(inputs.at(-1), i));
const data = {
  runs,
  total: runs.reduce((a, r) => a + r.txs, 0),
  ok: runs.reduce((a, r) => a + r.ok, 0),
  digests: inputs.map((input) => ({ input, hex: blake2b256(input) })),
  rust: Number(process.env.RUST_TESTS ?? RUST_TESTS),
};
console.log(`Midnight Preview: ${data.ok} of ${data.total} transactions succeeded; ${data.rust} Rust tests`);

const server = createServer((req, res) => {
  const f = path.join(HERE, decodeURIComponent(new URL(req.url, 'http://x').pathname));
  if (!f.startsWith(HERE)) return res.writeHead(403).end();
  try {
    const body = readFileSync(f);
    res.writeHead(200, { 'Content-Type': f.endsWith('.html') ? 'text/html' : 'text/javascript' }).end(body);
  } catch {
    res.writeHead(404).end();
  }
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1280, height: 720 }, deviceScaleFactor: 1 });
await page.goto(`http://127.0.0.1:${server.address().port}/scene.html`);
await page.waitForFunction(() => window.ready === true, null, { timeout: 60000 });
await page.evaluate((d) => window.setData(d), data);
const frame = async (t, type = 'jpeg') =>
  Buffer.from(
    (await page.evaluate(([t, type]) => {
      window.draw(t);
      return document.getElementById('c').toDataURL(`image/${type}`, 0.95).split(',')[1];
    }, [t, type])),
    'base64',
  );

if (process.argv[2] === '--stills') {
  const dir = process.argv[3] ?? 'stills';
  mkdirSync(dir, { recursive: true });
  const times = process.argv[4] ? process.argv[4].split(',').map(Number) : Object.values(SECTIONS).map((s) => s + 3.5);
  for (const t of times) writeFileSync(path.join(dir, `t${t.toFixed(1)}.png`), await frame(t, 'png'));
  console.log(`wrote ${times.length} stills to ${dir}`);
} else {
  const out = process.argv[2] ?? 'tesseract-evidence.mp4';
  const wav = path.join(tmpdir(), `tesseract-evidence-music-${process.pid}.wav`);
  await new Promise((ok, no) => spawn('node', [path.join(HERE, 'music.mjs'), wav], { stdio: 'inherit' }).on('exit', (c) => (c ? no(c) : ok())));
  const ff = spawn('ffmpeg', ['-y', '-loglevel', 'error', '-f', 'image2pipe', '-framerate', String(FPS), '-c:v', 'mjpeg', '-i', '-', '-i', wav,
    '-c:v', 'libx264', '-preset', 'slow', '-crf', '21', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-b:a', '192k',
    '-shortest', '-movflags', '+faststart', out], { stdio: ['pipe', 'inherit', 'inherit'] });
  const n = Math.round(DURATION * FPS);
  for (let i = 0; i < n; i++) {
    const buf = await frame(i / FPS);
    if (!ff.stdin.write(buf)) await new Promise((r) => ff.stdin.once('drain', r));
    if (i % 300 === 0) console.log(`frame ${i}/${n}`);
  }
  ff.stdin.end();
  await new Promise((ok, no) => ff.on('exit', (c) => (c ? no(new Error(`ffmpeg exited ${c}`)) : ok())));
  console.log(`wrote ${out}`);
}
await browser.close();
server.close();
