// The light-client checks, shared by the Node runner (node.mjs) and the
// Chromium runner (browser.mjs). `files` holds the vectors that
// `cargo run --release --bin vectors -- <dir> --mainnet` writes, already
// read into memory: { anchored: {...}, wots: {...}, mainnet }.
//
// Returns { failures, report }: report lines go to the console in Node and
// back to the runner from the browser.

import { OK, INVALID, ERR_DECODE, ERR_PARAM, unhex, splitBlocks, codeName } from "../js/tesseract.mjs";

export async function run(lc, files, now) {
  const report = [];
  let failures = 0;
  let checks = 0;
  const log = (s) => report.push(s);
  const check = (cond, what) => {
    checks++;
    if (!cond) {
      failures++;
      log(`FAIL ${what}`);
    }
  };

  for (const kes of ["anchored", "wots"]) {
    const f = files[kes];
    const exp = f.expected;
    const blocks = splitBlocks(f.blocks);
    check(blocks.length === exp.blocks, `${kes}: ${blocks.length} blocks, want ${exp.blocks}`);

    // Rebuild genesis and validate every block, timing it.
    let t = now();
    const chain = lc.openChain(f.genesis);
    const openMs = now() - t;
    check(chain.tip() === null, `${kes}: tip before any block`);
    t = now();
    let applied = 0;
    for (const b of blocks) {
      const r = chain.apply(b);
      if (!r.ok) {
        check(false, `${kes}: block ${applied} refused: ${r.error}`);
        break;
      }
      applied++;
    }
    const applyMs = now() - t;
    const tip = chain.tip();
    check(tip && tip.hash === exp.tip.hash, `${kes}: tip hash ${tip && tip.hash}`);
    check(tip && tip.blockNo === BigInt(exp.tip.block_no), `${kes}: tip block_no`);
    check(tip && tip.slot === BigInt(exp.tip.slot), `${kes}: tip slot`);
    check(chain.nonce(exp.nonce.epoch) === exp.nonce.value, `${kes}: epoch ${exp.nonce.epoch} nonce`);
    let threw = false;
    try {
      chain.nonce(exp.nonce.epoch + 1);
    } catch {
      threw = true;
    }
    check(threw, `${kes}: nonce past the next epoch is refused`);

    // Replayed and out-of-order blocks are refused; the tip stays.
    const again = chain.apply(blocks[blocks.length - 1]);
    check(again.code === INVALID, `${kes}: replayed tip block: ${codeName(again.code)}`);
    const old = chain.apply(blocks[0]);
    check(old.code === INVALID, `${kes}: block 0 on the tip: ${codeName(old.code)}`);

    // Tampering: a flipped bit in the header's signature region, in the
    // body, and a truncated block. Each is refused and the tip stays.
    const last = blocks[blocks.length - 1];
    for (const [what, mutate] of [
      ["flipped signature byte", (b) => (b[b.length - 40] ^= 1)],
      ["flipped first byte", (b) => (b[0] ^= 1)],
      ["flipped middle byte", (b) => (b[b.length >> 1] ^= 0x80)],
    ]) {
      const fresh = lc.openChain(f.genesis);
      for (const b of blocks.slice(0, -1)) fresh.apply(b);
      const before = fresh.tip().hash;
      const bad = last.slice();
      mutate(bad);
      const r = fresh.apply(bad);
      check(!r.ok, `${kes}: ${what} accepted`);
      check(fresh.tip().hash === before, `${kes}: ${what} moved the tip`);
      check(fresh.apply(last).ok, `${kes}: honest block after ${what}`);
      fresh.close();
    }
    const trunc = chain.apply(last.subarray(0, last.length - 1));
    check(trunc.code === ERR_DECODE, `${kes}: truncated block: ${codeName(trunc.code)}`);
    check(chain.tip().hash === exp.tip.hash, `${kes}: tip after refusals`);

    // A valid header carrying a bad registration: the whole block is
    // refused, the header is not left applied, and the honest next block
    // still extends the same tip.
    const badReg = chain.apply(f.badRegistration);
    check(badReg.code === INVALID, `${kes}: bad registration: ${codeName(badReg.code)}`);
    check(badReg.error === exp.bad_registration_error, `${kes}: bad registration error "${badReg.error}"`);
    check(chain.tip().hash === exp.tip.hash, `${kes}: bad registration moved the tip`);
    const next = chain.apply(f.next);
    check(next.ok, `${kes}: honest next block: ${next.error}`);
    check(chain.tip().hash === exp.next.hash, `${kes}: tip after next`);
    chain.close();

    log(
      `${kes}: ${applied} blocks (${(f.blocks.length / 1024).toFixed(0)} KiB) in ` +
        `${applyMs.toFixed(1)} ms (${((applyMs * 1000) / applied).toFixed(0)} µs/block; ` +
        `native ${exp.native_ms} ms), genesis ${openMs.toFixed(1)} ms`,
    );
  }

  // A genesis that does not decode is refused with a reason.
  let msg = "";
  try {
    lc.openChain(new Uint8Array([1, 2, 3]));
  } catch (e) {
    msg = String(e.message);
  }
  check(msg.includes("does not decode"), `bad genesis: "${msg}"`);

  if (files.mainnet) {
    const m = files.mainnet;
    const msgB = unhex(m.msg);
    const k = m.hkes;
    const pk = unhex(k.pk);
    const sig = unhex(k.sig);
    const anchor = unhex(k.anchor);
    const slotSig = unhex(k.slot_sig);
    const time = (f, n) => {
      f();
      const t0 = now();
      for (let i = 0; i < n; i++) f();
      return ((now() - t0) * 1000) / n;
    };
    const P = m.max_periods;
    const S = m.slots_per_period;
    check(lc.hkesVerify(pk, P, S, 0, k.offset, msgB, sig) === OK, "mainnet hkes verify");
    check(lc.hkesVerify(pk, P, S, 0, k.offset + 1, msgB, sig) === INVALID, "mainnet hkes wrong slot");
    const bad = sig.slice();
    bad[100] ^= 1;
    check(lc.hkesVerify(pk, P, S, 0, k.offset, msgB, bad) === INVALID, "mainnet hkes tampered");
    check(lc.hkesVerify(pk, 0, S, 0, k.offset, msgB, sig) === ERR_PARAM, "mainnet hkes zero periods");
    const va = lc.hkesVerifyAnchor(pk, P, anchor);
    check(va.code === OK && va.period === 0, "mainnet anchor verify");
    check(lc.hkesVerifySlot(anchor, P, S, 0, k.offset, msgB, slotSig) === OK, "mainnet slot verify");
    check(lc.hkesVerifySlot(anchor, P, S, 0, k.offset + 1, msgB, slotSig) === INVALID, "mainnet slot wrong offset");

    const v = m.ivrf;
    const iv = lc.ivrfVerify(unhex(v.commitment), m.slots_per_epoch, v.index, unhex(v.nonce), unhex(v.proof));
    check(iv.code === OK && iv.leader === v.leader && iv.nonce === v.out_nonce, "mainnet ivrf verify");
    const iv2 = lc.ivrfVerify(unhex(v.commitment), m.slots_per_epoch, v.index + 1, unhex(v.nonce), unhex(v.proof));
    check(iv2.code === INVALID, "mainnet ivrf wrong index");

    const coldVk = unhex(m.opcert.cold_vk);
    const oc = unhex(m.opcert.opcert);
    check(lc.opcertVerify(coldVk, oc) === OK, "mainnet opcert verify");
    const badOc = oc.slice();
    badOc[badOc.length - 1] ^= 1;
    check(lc.opcertVerify(coldVk, badOc) === INVALID, "mainnet opcert tampered");

    const [ivC, ivN, ivP] = [unhex(v.commitment), unhex(v.nonce), unhex(v.proof)];
    log(
      `mainnet sizes: hkes sig ${sig.length} B, anchor ${anchor.length} B, slot half ${slotSig.length} B, ` +
        `iVRF proof ${unhex(v.proof).length} B, opcert ${oc.length} B`,
    );
    log(
      `mainnet verify, µs each (with the wrapper's copies in and out): hkes full ${time(() => lc.hkesVerify(pk, P, S, 0, k.offset, msgB, sig), 200).toFixed(0)}, ` +
        `anchor ${time(() => lc.hkesVerifyAnchor(pk, P, anchor), 200).toFixed(0)}, ` +
        `slot half ${time(() => lc.hkesVerifySlot(anchor, P, S, 0, k.offset, msgB, slotSig), 200).toFixed(0)}, ` +
        `iVRF ${time(() => lc.ivrfVerify(ivC, m.slots_per_epoch, v.index, ivN, ivP), 200).toFixed(0)}, ` +
        `opcert ${time(() => lc.opcertVerify(coldVk, oc), 20).toFixed(0)}`,
    );
  }

  log(`${checks} checks, ${failures} failures`);
  return { failures, report };
}
