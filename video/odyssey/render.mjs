// Render the Tesseract Odyssey video: frames from scene.html (draw(t) at 30
// fps, in headless Chromium via Playwright), music from music.mjs, muxed by
// ffmpeg.
//
//     node video/odyssey/render.mjs site/media/tesseract-odyssey.mp4   # the whole video
//     node video/odyssey/render.mjs --stills dir [t1,t2,...]            # PNGs, to check layout
//
// The Midnight ledger lines come from
// demo/midnight-preview/results/preview-run-tree17.json.
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import * as path from 'node:path';
import { createRequire } from 'node:module';
import { DURATION, SECTIONS } from './timeline.mjs';

// Playwright is pre-installed globally (not a dependency of the demo), which
// require() resolves and an ESM import does not.
const { chromium } = createRequire(import.meta.url)('playwright');
const HERE = path.dirname(new URL(import.meta.url).pathname);
const FPS = 30;
const run = JSON.parse(readFileSync(path.join(HERE, '../../demo/midnight-preview/results/preview-run-tree17.json'), 'utf8'));
const ROWS = [['deploy', 'deploy'], ['registerPqKey', 'register key'], ['verifyWotsTree', 'verify leaf 7'], ['verifyWotsTree[second leaf]', 'verify last leaf']];
for (const [k] of ROWS) if (run[k].status !== 'SucceedEntirely') throw new Error(`${k} did not succeed`);
const data = { ledger: ROWS.map(([k, name]) => ({ name, tx: run[k].txId, block: run[k].blockHeight })) };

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
  const out = process.argv[2] ?? 'tesseract-odyssey.mp4';
  const wav = path.join(tmpdir(), `tesseract-odyssey-music-${process.pid}.wav`);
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
