#!/usr/bin/env node
// Render the Quantum Leios paper's share card and PDF from the built site.
//   python3 scripts/build_quantum_leios.py && node scripts/render_quantum_leios_assets.js
// Needs Playwright with Chromium. Serves the repository on a local port while it renders.
const http = require('http');
const fs = require('fs');
const path = require('path');
const { chromium } = require('playwright');

const ROOT = path.resolve(__dirname, '..');
const TYPES = { '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript', '.png': 'image/png', '.pdf': 'application/pdf', '.svg': 'image/svg+xml' };

function serve() {
  const server = http.createServer((req, res) => {
    let p = decodeURIComponent(new URL(req.url, 'http://x').pathname);
    if (p.endsWith('/')) p += 'index.html';
    const file = path.join(ROOT, p);
    if (!file.startsWith(ROOT) || !fs.existsSync(file)) { res.writeHead(404); return res.end(); }
    res.writeHead(200, { 'Content-Type': TYPES[path.extname(file)] || 'application/octet-stream' });
    fs.createReadStream(file).pipe(res);
  });
  return new Promise((ok) => server.listen(0, '127.0.0.1', () => ok(server)));
}

(async () => {
  const html = fs.readFileSync(path.join(ROOT, 'site/quantum-leios/index.html'), 'utf8');
  const version = html.match(/quantum-leios-draft-([\d.]+)\.pdf/)[1];
  const server = await serve();
  const base = `http://127.0.0.1:${server.address().port}`;
  const browser = await chromium.launch();

  // Share card, 1200 x 630.
  const card = await browser.newPage({ viewport: { width: 1200, height: 630 }, deviceScaleFactor: 1, colorScheme: 'light', reducedMotion: 'reduce' });
  await card.goto(`${base}/scripts/quantum-leios-card.html?still`, { waitUntil: 'networkidle' });
  await card.evaluate(() => document.fonts.ready);
  await card.waitForTimeout(400);
  await card.screenshot({ path: path.join(ROOT, 'site/quantum-leios/card.png') });

  // PDF: the same page, printed, with every figure on its still frame.
  const page = await browser.newPage({ colorScheme: 'light', reducedMotion: 'reduce' });
  await page.goto(`${base}/site/quantum-leios/?still`, { waitUntil: 'networkidle' });
  await page.evaluate(() => document.fonts.ready);
  await page.emulateMedia({ media: 'print' });
  await page.waitForTimeout(600);
  const out = path.join(ROOT, `site/quantum-leios/quantum-leios-draft-${version}.pdf`);
  await page.pdf({
    path: out, format: 'A4', printBackground: true, preferCSSPageSize: true,
    displayHeaderFooter: true,
    headerTemplate: '<span></span>',
    footerTemplate: `<div style="font:8px Inter,system-ui,sans-serif;color:#8a8f9c;width:100%;padding:0 17mm;display:flex;justify-content:space-between"><span>Quantum Leios, draft ${version}</span><span><span class="pageNumber"></span> / <span class="totalPages"></span></span></div>`,
  });
  await browser.close();
  server.close();
  console.log(`wrote site/quantum-leios/card.png and ${path.relative(ROOT, out)}`);
})();
