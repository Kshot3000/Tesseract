// Node runner: node tests/node.mjs <module.wasm> <vectors-dir>
import { readFileSync, existsSync } from "node:fs";
import { join } from "node:path";
import { performance } from "node:perf_hooks";
import { load } from "../js/tesseract.mjs";
import { run } from "./suite.mjs";

const [wasmPath, dir] = process.argv.slice(2);
if (!wasmPath || !dir) {
  console.error("usage: node tests/node.mjs <module.wasm> <vectors-dir>");
  process.exit(2);
}
const bytes = (p) => new Uint8Array(readFileSync(p));
const chain = (kes) => ({
  genesis: bytes(join(dir, kes, "genesis.bin")),
  blocks: bytes(join(dir, kes, "blocks.bin")),
  badRegistration: bytes(join(dir, kes, "bad-registration.bin")),
  next: bytes(join(dir, kes, "next.bin")),
  expected: JSON.parse(readFileSync(join(dir, kes, "expected.json"), "utf8")),
});
const files = { anchored: chain("anchored"), wots: chain("wots") };
const mainnet = join(dir, "mainnet.json");
if (existsSync(mainnet)) files.mainnet = JSON.parse(readFileSync(mainnet, "utf8"));

const wasm = readFileSync(wasmPath);
const lc = await load(wasm);
console.log(`node ${process.version}: module ${(wasm.length / 1024).toFixed(0)} KiB`);
const { failures, report } = await run(lc, files, () => performance.now());
for (const line of report) console.log(line);
process.exit(failures ? 1 : 0);
