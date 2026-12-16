// JavaScript wrapper for the Tesseract WebAssembly light client
// (tesseract_wasm.wasm). No dependencies; runs in Node 18+ and browsers.
//
//   import { load } from "./tesseract.mjs";
//   const lc = await load(wasmBytes);          // ArrayBuffer, Uint8Array or Module
//   const chain = lc.openChain(genesisBytes);  // throws if the genesis is refused
//   chain.apply(blockBytes);                   // { ok, code, error }
//   chain.tip();                               // { hash, blockNo, slot } or null
//   chain.nonce(epoch);                        // hex
//   chain.close();
//
// All byte inputs are Uint8Arrays; hashes come back as lowercase hex.
// The module holds no secrets and cannot sign: it only verifies.

export const OK = 0;
export const INVALID = 1;
export const ERR_NULL = -1;
export const ERR_PARAM = -2;
export const ERR_DECODE = -5;

const CODE_NAMES = {
  [OK]: "ok",
  [INVALID]: "invalid",
  [ERR_NULL]: "null",
  [ERR_PARAM]: "param",
  [ERR_DECODE]: "decode",
};

export function codeName(code) {
  return CODE_NAMES[code] ?? `code ${code}`;
}

// The hex codec is strict in both directions (issue #245). parseInt alone
// is not a hex check: it stops at the first invalid character and accepts
// signs and whitespace, so "-1" decoded as ff and "1g", " 1" and "+1" all
// decoded as 01 -- malformed or corrupted hex silently became bytes the
// caller never wrote in canonical form. Likewise hex() of a plain array
// emitted "100" for [256] and "-1" for [-1]. Bytes here are Uint8Arrays,
// as everywhere else in this wrapper.
export function hex(v) {
  if (!(v instanceof Uint8Array)) throw new TypeError("hex: bytes must be a Uint8Array");
  let s = "";
  for (const b of v) s += b.toString(16).padStart(2, "0");
  return s;
}

export function unhex(s) {
  if (typeof s !== "string") throw new TypeError("unhex: hex must be a string");
  if (s.length % 2) throw new Error("odd-length hex");
  if (!/^[0-9a-fA-F]*$/.test(s)) throw new Error("bad hex");
  const out = new Uint8Array(s.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = parseInt(s.substr(2 * i, 2), 16);
  return out;
}

const decoder = new TextDecoder();

// The exports are a C-style contract: fixed-size pointers the module reads
// 32 bytes from, and u32/u64 parameters. WebAssembly conversion would
// silently wrap an out-of-range JavaScript number (a period of 2**32
// arrives as period 0, an epoch of 2**64 as epoch 0) and truncate a
// fraction, and a short key would be read past its allocation. This
// wrapper is the safe API, so it checks every argument before any call:
// a bad length, type or range is ERR_PARAM and the module is not called.
const bytes = (v) => v instanceof Uint8Array;
// Hashes, hash-KES and iVRF keys and the SLH-DSA cold key are all 32 bytes.
const hash = (v) => bytes(v) && v.length === 32;

// A u32 parameter, or null. Numbers must be integers; BigInts in range.
function u32(v) {
  if (typeof v === "bigint") return v >= 0n && v <= 0xffffffffn ? Number(v) : null;
  return Number.isInteger(v) && v >= 0 && v <= 0xffffffff ? v : null;
}

// A u64 parameter as a BigInt, or null. Numbers must be safe integers, so
// a value a Number cannot hold exactly has to arrive as a BigInt.
function u64(v) {
  if (typeof v === "bigint") return v >= 0n && v <= 0xffffffffffffffffn ? v : null;
  return Number.isSafeInteger(v) && v >= 0 ? BigInt(v) : null;
}

export async function load(source) {
  const module =
    source instanceof WebAssembly.Module ? source : await WebAssembly.compile(source);
  const instance = await WebAssembly.instantiate(module, {});
  return new LightClient(instance.exports);
}

export class LightClient {
  constructor(exports) {
    this.x = exports;
    if (this.x.tw_abi_version() !== 1) {
      throw new Error(`unsupported light-client ABI ${this.x.tw_abi_version()}`);
    }
  }

  // Run `f` with each input copied into module memory, freeing it after.
  // `inputs` are Uint8Arrays or numbers (a number allocates that many
  // zeroed output bytes). `f` gets the pointers; read outputs with `read`.
  _with(inputs, f) {
    const ptrs = [];
    try {
      for (const v of inputs) {
        const len = typeof v === "number" ? v : v.length;
        const p = len ? this.x.tw_alloc(len) : 0;
        if (len && !p) throw new Error("tw_alloc failed");
        if (typeof v !== "number" && len) this._mem().set(v, p);
        ptrs.push([p, len]);
      }
      return f(ptrs.map(([p]) => p));
    } finally {
      for (const [p, len] of ptrs) if (p) this.x.tw_free(p, len);
    }
  }

  // A fresh view each time: memory may have grown and detached old ones.
  _mem() {
    return new Uint8Array(this.x.memory.buffer);
  }

  _read(p, len) {
    return this._mem().slice(p, p + len);
  }

  _lastError(handle) {
    const len = this.x.tw_last_error(handle, 0, 0);
    if (!len) return "";
    return this._with([len], ([p]) => {
      this.x.tw_last_error(handle, p, len);
      return decoder.decode(this._read(p, len));
    });
  }

  openChain(genesis) {
    if (!bytes(genesis)) throw new Error("genesis must be a Uint8Array");
    const h = this._with([genesis], ([p]) => this.x.tw_chain_open(p, genesis.length));
    if (!h) throw new Error(`genesis refused: ${this._lastError(0)}`);
    return new Chain(this, h);
  }

  hkesVerify(pk, maxPeriods, slotsPerPeriod, period, offset, msg, sig) {
    const [p, s, per, off] = [u32(maxPeriods), u64(slotsPerPeriod), u32(period), u64(offset)];
    if (!hash(pk) || !bytes(msg) || !bytes(sig) || [p, s, per, off].includes(null)) return ERR_PARAM;
    return this._with([pk, msg, sig], ([pkp, mp, sp]) =>
      this.x.tw_hkes_verify(pkp, p, s, per, off, mp, msg.length, sp, sig.length),
    );
  }

  // Returns { code, period }.
  hkesVerifyAnchor(pk, maxPeriods, anchor) {
    const p = u32(maxPeriods);
    if (!hash(pk) || !bytes(anchor) || p === null) return { code: ERR_PARAM, period: null };
    return this._with([pk, anchor, 4], ([pkp, ap, out]) => {
      const code = this.x.tw_hkes_verify_anchor(pkp, p, ap, anchor.length, out);
      const period = new DataView(this._read(out, 4).buffer).getUint32(0, true);
      return { code, period: code === OK ? period : null };
    });
  }

  hkesVerifySlot(anchor, maxPeriods, slotsPerPeriod, period, offset, msg, slotSig) {
    const [p, s, per, off] = [u32(maxPeriods), u64(slotsPerPeriod), u32(period), u64(offset)];
    if (!bytes(anchor) || !bytes(msg) || !bytes(slotSig) || [p, s, per, off].includes(null)) {
      return ERR_PARAM;
    }
    return this._with([anchor, msg, slotSig], ([ap, mp, sp]) =>
      this.x.tw_hkes_verify_slot(
        ap, anchor.length, p, s, per, off, mp, msg.length, sp, slotSig.length,
      ),
    );
  }

  // Returns { code, leader, nonce } (hex outputs on OK).
  ivrfVerify(commitment, slots, index, nonce, proof) {
    const [n, i] = [u64(slots), u64(index)];
    if (!hash(commitment) || !hash(nonce) || !bytes(proof) || n === null || i === null) {
      return { code: ERR_PARAM, leader: null, nonce: null };
    }
    return this._with([commitment, nonce, proof, 32, 32], ([cp, np, pp, lo, no]) => {
      const code = this.x.tw_ivrf_verify(cp, n, i, np, pp, proof.length, lo, no);
      return code === OK
        ? { code, leader: hex(this._read(lo, 32)), nonce: hex(this._read(no, 32)) }
        : { code, leader: null, nonce: null };
    });
  }

  opcertVerify(coldVk, opcert) {
    if (!hash(coldVk) || !bytes(opcert)) return ERR_PARAM;
    return this._with([coldVk, opcert], ([vp, op]) =>
      this.x.tw_opcert_verify(vp, op, opcert.length),
    );
  }
}

export class Chain {
  constructor(lc, handle) {
    this.lc = lc;
    this.h = handle;
  }

  _live() {
    if (!this.h) throw new Error("chain is closed");
    return this.h;
  }

  // Validate a block and apply it if valid. On refusal the chain is
  // unchanged. Returns { ok, code, error }.
  apply(block) {
    const h = this._live();
    if (!bytes(block)) return { ok: false, code: ERR_PARAM, error: "block must be a Uint8Array" };
    const code = this.lc._with([block], ([p]) => this.lc.x.tw_chain_apply(h, p, block.length));
    return {
      ok: code === OK,
      code,
      error: code === OK ? "" : this.lc._lastError(h),
    };
  }

  tip() {
    const h = this._live();
    return this.lc._with([48], ([p]) => {
      if (this.lc.x.tw_chain_tip(h, p) !== OK) return null;
      const b = this.lc._read(p, 48);
      const v = new DataView(b.buffer);
      return {
        hash: hex(b.subarray(0, 32)),
        blockNo: v.getBigUint64(32, true),
        slot: v.getBigUint64(40, true),
      };
    });
  }

  nonce(epoch) {
    const h = this._live();
    const e = u64(epoch);
    if (e === null) throw new Error(`nonce(${epoch}): ${codeName(ERR_PARAM)}`);
    return this.lc._with([32], ([p]) => {
      const code = this.lc.x.tw_chain_nonce(h, e, p);
      if (code !== OK) throw new Error(`nonce(${epoch}): ${codeName(code)}: ${this.lc._lastError(h)}`);
      return hex(this.lc._read(p, 32));
    });
  }

  close() {
    if (this.h) this.lc.x.tw_chain_close(this.h);
    this.h = 0;
  }
}

// Split a blocks.bin stream (u32 LE length, then the block) into blocks.
export function splitBlocks(bytes) {
  if (!(bytes instanceof Uint8Array)) {
    throw new TypeError("splitBlocks: bytes must be a Uint8Array");
  }
  const out = [];
  const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let i = 0;
  while (i < bytes.length) {
    if (i + 4 > bytes.length) throw new Error("truncated block stream");
    const len = v.getUint32(i, true);
    i += 4;
    if (i + len > bytes.length) throw new Error("truncated block stream");
    out.push(bytes.subarray(i, i + len));
    i += len;
  }
  return out;
}
