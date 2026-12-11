// Chromium runner: node tests/browser.mjs <module.wasm> <vectors-dir>
//
// Serves the module, the wrapper, the suite and the vectors from a local
// HTTP server, opens a page in headless Chromium (Playwright) and runs the
// same suite as node.mjs inside it: the module is fetched and compiled by
// the browser, and every check and timing happens in the page.
import { createServer } from "node:http";
import { readFileSync, existsSync } from "node:fs";
import { join, resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const { chromium } = require("playwright");

const [wasmPath, dir] = process.argv.slice(2);
if (!wasmPath || !dir) {
  console.error("usage: node tests/browser.mjs <module.wasm> <vectors-dir>");
  process.exit(2);
}
const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const routes = {
  "/tesseract.wasm": [resolve(wasmPath), "application/wasm"],
  "/js/tesseract.mjs": [join(root, "js/tesseract.mjs"), "text/javascript"],
  "/tests/suite.mjs": [join(root, "tests/suite.mjs"), "text/javascript"],
  "/": [null, "text/html"],
};
for (const kes of ["anchored", "wots"]) {
  for (const f of ["genesis.bin", "blocks.bin", "bad-registration.bin", "next.bin", "expected.json"]) {
    routes[`/v/${kes}/${f}`] = [join(dir, kes, f), "application/octet-stream"];
  }
}
const hasMainnet = existsSync(join(dir, "mainnet.json"));
if (hasMainnet) routes["/v/mainnet.json"] = [join(dir, "mainnet.json"), "application/json"];

const page = `<!doctype html><meta charset="utf-8"><title>Tesseract light client</title>
<script type="module">
import { load } from "/js/tesseract.mjs";
import { run } from "/tests/suite.mjs";
const bin = async (p) => new Uint8Array(await (await fetch(p)).arrayBuffer());
const json = async (p) => (await fetch(p)).json();
const chain = async (kes) => ({
  genesis: await bin("/v/" + kes + "/genesis.bin"),
  blocks: await bin("/v/" + kes + "/blocks.bin"),
  badRegistration: await bin("/v/" + kes + "/bad-registration.bin"),
  next: await bin("/v/" + kes + "/next.bin"),
  expected: await json("/v/" + kes + "/expected.json"),
});
try {
  const files = { anchored: await chain("anchored"), wots: await chain("wots") };
  if (${hasMainnet}) files.mainnet = await json("/v/mainnet.json");
  const lc = await load(await bin("/tesseract.wasm"));
  window.result = await run(lc, files, () => performance.now());
} catch (e) {
  window.result = { failures: 1, report: ["page error: " + (e && e.stack || e)] };
}
</script>`;

const server = createServer((req, res) => {
  const route = routes[req.url];
  if (!route) {
    res.writeHead(404).end();
    return;
  }
  const [path, type] = route;
  res.writeHead(200, { "content-type": type });
  res.end(path ? readFileSync(path) : page);
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const url = `http://127.0.0.1:${server.address().port}/`;

const browser = await chromium.launch();
let failures = 1;
try {
  const p = await browser.newPage();
  p.on("pageerror", (e) => console.error("pageerror:", e.message));
  await p.goto(url);
  await p.waitForFunction(() => window.result !== undefined, null, { timeout: 120_000 });
  const result = await p.evaluate(() => window.result);
  console.log(`chromium ${browser.version()}`);
  for (const line of result.report) console.log(line);
  failures = result.failures;
} finally {
  await browser.close();
  server.close();
}
process.exit(failures ? 1 : 0);
