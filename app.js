/* Tesseract site: Fig. 1 hypercube, claim filter, Blake2b-256 hash lab. */
{
  'use strict';
  const reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches;

  /* ---------- Fig. 1: a tesseract projected 4D -> 3D -> 2D ---------- */
  const canvas = document.getElementById('cube');
  if (canvas) {
    const box = canvas.parentElement;
    const ctx = canvas.getContext('2d');
    const verts = [];
    for (let i = 0; i < 16; i++) verts.push([i & 1 ? 1 : -1, i & 2 ? 1 : -1, i & 4 ? 1 : -1, i & 8 ? 1 : -1]);
    const edges = [];
    for (let i = 0; i < 16; i++) for (let b = 0; b < 4; b++) { const j = i ^ (1 << b); if (j > i) edges.push([i, j, b]); }
    let W = 0, H = 0, dpr = 1;
    let xw = 0.55, zw = 0.25, yz = 0.35, xy = 0.15;
    let drag = null, last = 0, running = !reduce;
    const colors = () => {
      const cs = getComputedStyle(document.body);
      const probe = document.querySelector('.brand-inner');
      return { ink: cs.color, blue: probe ? getComputedStyle(probe).color : '#1d2bd8' };
    };
    let col = colors();
    const mq = window.matchMedia('(prefers-color-scheme: dark)');
    if (mq.addEventListener) mq.addEventListener('change', () => { col = colors(); draw(); });

    function resize() {
      dpr = Math.min(window.devicePixelRatio || 1, 2);
      W = box.clientWidth; H = box.clientHeight;
      canvas.width = Math.round(W * dpr); canvas.height = Math.round(H * dpr);
      draw();
    }
    function rot(p, a, i, j) {
      const c = Math.cos(a), s = Math.sin(a), u = p[i], v = p[j];
      p[i] = u * c - v * s; p[j] = u * s + v * c;
    }
    function project() {
      const R = Math.min(W, H) * 0.19;
      return verts.map(v0 => {
        const p = v0.slice();
        rot(p, xw, 0, 3); rot(p, zw, 2, 3); rot(p, yz, 1, 2); rot(p, xy, 0, 1);
        const k4 = 3 / (3 - p[3] * 0.6);
        const x = p[0] * k4, y = p[1] * k4, z = p[2] * k4;
        const k3 = 5 / (5 - z * 0.8);
        return { x: W / 2 + x * k3 * R, y: H / 2 + y * k3 * R, d: z + p[3], w: p[3] };
      });
    }
    function draw() {
      if (!W || !H) return;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, W, H);
      const P = project();
      const sorted = edges.map(e => ({ e, d: (P[e[0]].d + P[e[1]].d) / 2 })).sort((a, b) => a.d - b.d);
      ctx.lineCap = 'round';
      // Flat shadow on the floor of the plate.
      const R = Math.min(W, H) * 0.19, floor = H * 0.5 + R * 2.05;
      ctx.strokeStyle = col.ink; ctx.lineWidth = 1; ctx.globalAlpha = 0.13;
      ctx.beginPath();
      for (const [i, j] of edges) {
        ctx.moveTo(P[i].x, floor + P[i].d * R * 0.09);
        ctx.lineTo(P[j].x, floor + P[j].d * R * 0.09);
      }
      ctx.stroke();
      for (const { e, d } of sorted) {
        const a = P[e[0]], b = P[e[1]];
        const t = Math.max(0, Math.min(1, (d + 3.2) / 6.4));
        const isW = e[2] === 3;
        ctx.strokeStyle = isW ? col.blue : col.ink;
        ctx.globalAlpha = (isW ? 0.5 : 0.28) + t * 0.6;
        ctx.lineWidth = (isW ? 1 : 0.9) + t * 1.4;
        ctx.beginPath(); ctx.moveTo(a.x, a.y); ctx.lineTo(b.x, b.y); ctx.stroke();
      }
      for (const p of P) {
        const t = Math.max(0, Math.min(1, (p.d + 3.2) / 6.4));
        ctx.globalAlpha = 0.45 + t * 0.55;
        ctx.fillStyle = p.w > 0 ? col.blue : col.ink;
        ctx.beginPath(); ctx.arc(p.x, p.y, 1.8 + t * 2.4, 0, Math.PI * 2); ctx.fill();
      }
      ctx.globalAlpha = 1;
    }
    function tick(now) {
      const dt = last ? Math.min(50, now - last) / 1000 : 0; last = now;
      if (!drag) { xw += dt * 0.32; zw += dt * 0.19; yz += dt * 0.05; }
      draw();
      if (running || drag) requestAnimationFrame(tick); else last = 0;
    }
    box.addEventListener('pointerdown', e => {
      drag = { x: e.clientX, y: e.clientY };
      box.setPointerCapture(e.pointerId);
      if (!running) { last = 0; requestAnimationFrame(tick); }
    });
    box.addEventListener('pointermove', e => {
      if (!drag) return;
      xw += (e.clientX - drag.x) * 0.01; zw += (e.clientY - drag.y) * 0.01;
      drag = { x: e.clientX, y: e.clientY };
    });
    const end = () => { drag = null; };
    box.addEventListener('pointerup', end);
    box.addEventListener('pointercancel', end);
    const cubeRO = new ResizeObserver(resize);
    cubeRO.observe(box);
    const vis = new IntersectionObserver(entries => {
      const on = entries[0].isIntersecting && !reduce;
      if (on && !running) { running = true; last = 0; requestAnimationFrame(tick); }
      if (!on) running = false;
    });
    vis.observe(box);
    resize();
  }

  /* ---------- Bars grow in when the chart first comes into view ---------- */
  const bars = document.getElementById('bars');
  if (bars && !reduce && 'IntersectionObserver' in window) {
    bars.classList.add('anim');
    const barIO = new IntersectionObserver(es => {
      if (es[0].isIntersecting) { bars.classList.add('go'); barIO.disconnect(); }
    }, { threshold: 0.3 });
    barIO.observe(bars);
  }

  /* ---------- Claim register filter ---------- */
  const chips = document.querySelectorAll('.filters .chip');
  const claims = document.querySelectorAll('#claim-list li');
  chips.forEach(chip => chip.addEventListener('click', () => {
    const f = chip.dataset.f;
    chips.forEach(c => { const on = c === chip; c.classList.toggle('on', on); c.setAttribute('aria-pressed', on); });
    claims.forEach(li => { li.hidden = f !== 'all' && li.dataset.k !== f; });
  }));

  /* ---------- Blake2b-256 (RFC 7693), BigInt words ---------- */
  const M64 = (1n << 64n) - 1n;
  const IV = [0x6a09e667f3bcc908n, 0xbb67ae8584caa73bn, 0x3c6ef372fe94f82bn, 0xa54ff53a5f1d36f1n,
    0x510e527fade682d1n, 0x9b05688c2b3e6c1fn, 0x1f83d9abfb41bd6bn, 0x5be0cd19137e2179n];
  const SIGMA = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15], [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
    [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4], [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
    [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13], [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
    [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11], [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
    [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5], [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0]];
  const rotr = (x, n) => ((x >> n) | (x << (64n - n))) & M64;
  function G(v, a, b, c, d, x, y) {
    v[a] = (v[a] + v[b] + x) & M64; v[d] = rotr(v[d] ^ v[a], 32n);
    v[c] = (v[c] + v[d]) & M64; v[b] = rotr(v[b] ^ v[c], 24n);
    v[a] = (v[a] + v[b] + y) & M64; v[d] = rotr(v[d] ^ v[a], 16n);
    v[c] = (v[c] + v[d]) & M64; v[b] = rotr(v[b] ^ v[c], 63n);
  }
  function compress(h, block, t, last) {
    const v = h.concat(IV), m = [];
    for (let i = 0; i < 16; i++) {
      let w = 0n;
      for (let j = 7; j >= 0; j--) w = (w << 8n) | BigInt(block[i * 8 + j]);
      m.push(w);
    }
    v[12] ^= BigInt(t) & M64; v[13] ^= BigInt(t) >> 64n;
    if (last) v[14] ^= M64;
    for (let r = 0; r < 12; r++) {
      const s = SIGMA[r % 10];
      G(v, 0, 4, 8, 12, m[s[0]], m[s[1]]); G(v, 1, 5, 9, 13, m[s[2]], m[s[3]]);
      G(v, 2, 6, 10, 14, m[s[4]], m[s[5]]); G(v, 3, 7, 11, 15, m[s[6]], m[s[7]]);
      G(v, 0, 5, 10, 15, m[s[8]], m[s[9]]); G(v, 1, 6, 11, 12, m[s[10]], m[s[11]]);
      G(v, 2, 7, 8, 13, m[s[12]], m[s[13]]); G(v, 3, 4, 9, 14, m[s[14]], m[s[15]]);
    }
    for (let i = 0; i < 8; i++) h[i] ^= v[i] ^ v[i + 8];
  }
  function blake2b256(bytes) {
    const h = IV.slice();
    h[0] ^= 0x01010000n ^ 32n;
    let off = 0;
    while (bytes.length - off > 128) { compress(h, bytes.subarray(off, off + 128), off + 128, false); off += 128; }
    const block = new Uint8Array(128);
    block.set(bytes.subarray(off));
    compress(h, block, bytes.length, true);
    let hex = '';
    for (let i = 0; i < 4; i++) for (let j = 0; j < 8; j++) hex += Number((h[i] >> BigInt(8 * j)) & 0xffn).toString(16).padStart(2, '0');
    return hex;
  }
  window.tesseractBlake2b256 = s => blake2b256(new TextEncoder().encode(s));

  /* ---------- Hash lab ---------- */
  const input = document.getElementById('hash-input');
  const digestEl = document.getElementById('digest');
  const grid = document.getElementById('bitgrid');
  const readout = document.getElementById('readout');
  if (input && digestEl && grid) {
    grid.innerHTML = '<i></i>'.repeat(256);
    const cells = grid.children;
    let prev = null;
    let bytes = new TextEncoder().encode(input.value);
    let modified = false;
    const flip = document.getElementById('flip');
    const byteReadout = document.getElementById('hash-bytes');
    const bits = hex => { let s = ''; for (const c of hex) s += parseInt(c, 16).toString(2).padStart(4, '0'); return s; };
    function update(note) {
      const hex = blake2b256(bytes);
      const b = bits(hex), pb = prev ? bits(prev) : null;
      let changed = 0;
      for (let i = 0; i < 256; i++) {
        const bitChanged = pb !== null && pb[i] !== b[i];
        if (bitChanged) changed++;
        cells[i].className = (b[i] === '1' ? 'on' : '') + (bitChanged ? ' flip' : '');
      }
      digestEl.innerHTML = '';
      for (let i = 0; i < 64; i++) {
        const span = document.createElement('span');
        span.textContent = hex[i];
        if (prev && prev[i] !== hex[i]) span.className = 'x';
        digestEl.appendChild(span);
      }
      if (prev !== null) {
        readout.textContent = '';
        const strong = document.createElement('b');
        strong.textContent = changed + ' of 256 bits';
        readout.append(note || 'The input changed.', ' ', strong,
          ' of the digest changed. Across many independent input changes, a good hash averages about 128.');
      }
      flip.disabled = bytes.length === 0;
      byteReadout.textContent = (modified ? 'Modified bytes' : 'UTF-8 bytes') + ' (' + bytes.length + '): ' +
        Array.from(bytes, x => x.toString(16).padStart(2, '0')).join(' ');
      prev = hex;
    }
    function fromText(note) {
      bytes = new TextEncoder().encode(input.value);
      modified = false;
      update(note);
    }
    input.addEventListener('input', () => fromText('Text encoded as UTF-8.'));
    flip.addEventListener('click', () => {
      if (!bytes.length) return;
      // Flip a bit in the actual hash input, not a UTF-16 code unit. A
      // mutated byte sequence need not be representable by a text field.
      bytes[bytes.length - 1] ^= 1;
      modified = !modified; // a second toggle restores the UTF-8 bytes
      update('One bit of the final input byte toggled.');
    });
    document.querySelectorAll('.presets .chip').forEach(c => c.addEventListener('click', () => {
      input.value = c.dataset.v; fromText('New input.');
    }));
    document.getElementById('copy').addEventListener('click', e => {
      const btn = e.currentTarget, text = prev || '';
      const done = () => { btn.textContent = 'Copied'; setTimeout(() => { btn.textContent = 'Copy'; }, 1600); };
      if (navigator.clipboard) navigator.clipboard.writeText(text).then(done, () => {});
    });
    update();
  }
  /* ---------- Vote certificates: measured sizes (bench/results/vote-cert.md) ---------- */
  const vbars = document.getElementById('vbars');
  if (vbars) {
    // honest votes n_p, bound n_f, bytes: all n_p votes, lottery, Telescope (mean of 20),
    // Telescope over short votes (mean of 20), chain length u, mean distinct votes.
    const SETS = [
      { np: 450, nf: 350, all: 633600, lot: 481540, tel: 355484, sho: 183654, u: 367, d: 252 },
      { np: 450, nf: 300, all: 633600, lot: 375940, tel: 251577, sho: 129942, u: 228, d: 178 },
      { np: 450, nf: 250, all: 633600, lot: 280196, tel: 185470, sho: 95787, u: 157, d: 132 },
      { np: 375, nf: 125, all: 528000, lot: 133764, tel: 106828, sho: 55166, u: 84, d: 76 },
    ];
    const SCALE = 700000;
    const kb = b => Math.round(b / 1000).toLocaleString('en-US');
    const readout = document.getElementById('vreadout');
    const allName = document.getElementById('vb-all-name');
    const picks = vbars.parentElement.querySelectorAll('.vote-pick .chip');
    function show(i) {
      const d = SETS[i];
      for (const k of ['all', 'lot', 'tel', 'sho']) {
        vbars.querySelector(`[data-k="${k}"]`).style.width = (100 * d[k] / SCALE).toFixed(1) + '%';
        vbars.querySelector(`[data-v="${k}"]`).textContent = kb(d[k]);
      }
      allName.textContent = `All ${d.np} votes`;
      readout.innerHTML = `With <b>${d.np}</b> of 500 seats voting, proving that more than <b>${d.nf}</b> valid votes exist takes a chain of ${d.u} links over about ${d.d} distinct votes: <b>${kb(d.sho)} KB</b> with short votes (${kb(d.tel)} KB with full ones), ${(d.all / d.sho).toFixed(1)} times smaller than sending every vote.`;
      picks.forEach((c, j) => { c.classList.toggle('on', i === j); c.setAttribute('aria-checked', String(i === j)); });
    }
    picks.forEach((c, j) => {
      c.addEventListener('click', () => show(j));
      c.addEventListener('keydown', e => {
        const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
        if (!step) return;
        e.preventDefault();
        const n = (j + step + picks.length) % picks.length;
        picks[n].focus(); show(n);
      });
    });
    show(1);
  }

  /* ---------- Section links: mark the section in view ---------- */
  const navLinks = [...document.querySelectorAll('.nav-links a[href^="#"]')];
  const navBox = document.querySelector('.nav-links');
  const targets = navLinks.map(a => document.querySelector(a.getAttribute('href'))).filter(Boolean);
  if (targets.length && 'IntersectionObserver' in window) {
    const seen = new Map();
    const spy = new IntersectionObserver(es => {
      es.forEach(e => seen.set(e.target.id, e.isIntersecting));
      const cur = targets.find(t => seen.get(t.id));
      navLinks.forEach(a => {
        const on = cur && a.getAttribute('href') === '#' + cur.id;
        if (on) {
          if (!a.hasAttribute('aria-current')) {
            a.setAttribute('aria-current', 'true');
            // Keep the active link visible in the phone strip without moving the page.
            const l = a.offsetLeft - navBox.offsetLeft, r = l + a.offsetWidth;
            const w = navBox.clientWidth;
            if (navBox.scrollWidth > w && (l < navBox.scrollLeft + 0.1 * w || r > navBox.scrollLeft + 0.8 * w)) {
              navBox.scrollTo({ left: l - (w - a.offsetWidth) / 2, behavior: reduce ? 'auto' : 'smooth' });
            }
          }
        } else a.removeAttribute('aria-current');
      });
    }, { rootMargin: '-45% 0px -50% 0px' });
    targets.forEach(t => spy.observe(t));
  }
}
