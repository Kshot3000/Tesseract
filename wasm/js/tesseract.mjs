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

export function hex(bytes) {
  let s = "";
  for (const b of bytes) s += b.toString(16).padStart(2, "0");
  return s;
}

export function unhex(s) {
  if (s.length % 2) throw new Error("odd-length hex");
  const out = new Uint8Array(s.length / 2);
  for (let i = 0; i < out.length; i++) {
    const v = parseInt(s.substr(2 * i, 2), 16);
    if (Number.isNaN(v)) throw new Error("bad hex");
    out[i] = v;
  }
  return out;
}

const decoder = new TextDecoder();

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
    const h = this._with([genesis], ([p]) => this.x.tw_chain_open(p, genesis.length));
    if (!h) throw new Error(`genesis refused: ${this._lastError(0)}`);
    return new Chain(this, h);
  }

  hkesVerify(pk, maxPeriods, slotsPerPeriod, period, offset, msg, sig) {
    return this._with([pk, msg, sig], ([pkp, mp, sp]) =>
      this.x.tw_hkes_verify(
        pkp, maxPeriods, BigInt(slotsPerPeriod), period, BigInt(offset),
        mp, msg.length, sp, sig.length,
      ),
    );
  }

  // Returns { code, period }.
  hkesVerifyAnchor(pk, maxPeriods, anchor) {
    return this._with([pk, anchor, 4], ([pkp, ap, out]) => {
      const code = this.x.tw_hkes_verify_anchor(pkp, maxPeriods, ap, anchor.length, out);
      const period = new DataView(this._read(out, 4).buffer).getUint32(0, true);
      return { code, period: code === OK ? period : null };
    });
  }

  hkesVerifySlot(anchor, maxPeriods, slotsPerPeriod, period, offset, msg, slotSig) {
    return this._with([anchor, msg, slotSig], ([ap, mp, sp]) =>
      this.x.tw_hkes_verify_slot(
        ap, anchor.length, maxPeriods, BigInt(slotsPerPeriod), period, BigInt(offset),
        mp, msg.length, sp, slotSig.length,
      ),
    );
  }

  // Returns { code, leader, nonce } (hex outputs on OK).
  ivrfVerify(commitment, slots, index, nonce, proof) {
    return this._with([commitment, nonce, proof, 32, 32], ([cp, np, pp, lo, no]) => {
      const code = this.x.tw_ivrf_verify(
        cp, BigInt(slots), BigInt(index), np, pp, proof.length, lo, no,
      );
      return code === OK
        ? { code, leader: hex(this._read(lo, 32)), nonce: hex(this._read(no, 32)) }
        : { code, leader: null, nonce: null };
    });
  }

  opcertVerify(coldVk, opcert) {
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
    return this.lc._with([32], ([p]) => {
      const code = this.lc.x.tw_chain_nonce(h, BigInt(epoch), p);
      if (code !== OK) throw new Error(`nonce(${epoch}): ${codeName(code)}`);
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
