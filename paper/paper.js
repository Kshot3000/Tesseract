/* Tesseract white paper: reading aids and the animated figures.
   Every figure is a canvas drawn from a time t (seconds). Figures run only while on screen,
   each has a pause button, and with reduced motion they show one still frame until played. */
(() => {
  'use strict';
  const root = document.documentElement;
  root.classList.add('js');
  const reduceMQ = matchMedia('(prefers-reduced-motion: reduce)');
  const reduce = reduceMQ.matches || /[?&]still\b/.test(location.search);
  const TAU = Math.PI * 2;

  /* ---------- small helpers ---------- */
  const clamp = (x, a = 0, b = 1) => Math.min(b, Math.max(a, x));
  const lerp = (a, b, t) => a + (b - a) * t;
  const seg = (t, a, b) => clamp((t - a) / (b - a));
  const ease = (x) => (x < .5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2);
  const easeOut = (x) => 1 - Math.pow(1 - x, 3);
  const back = (x) => { const c = 1.7; return 1 + (c + 1) * Math.pow(x - 1, 3) + c * Math.pow(x - 1, 2); };
  // Deterministic pseudo-random in [0,1) from integers (a stand-in for a hash, for drawing only).
  const rnd = (...k) => {
    let h = 2166136261 >>> 0;
    for (const v of k) { h ^= (v * 2654435761) >>> 0; h = Math.imul(h ^ (h >>> 15), 2246822507); h = Math.imul(h ^ (h >>> 13), 3266489909); h ^= h >>> 16; }
    return (h >>> 0) / 4294967296;
  };

  /* ---------- colours (resolved from the CSS custom properties, so light-dark() works) ---------- */
  const C = {};
  const probe = document.createElement('i');
  probe.style.display = 'none';
  document.body.appendChild(probe);
  const NAMES = ['bg', 'paper', 'tint', 'tint-2', 'ink', 'ink-2', 'muted', 'rule', 'blue', 'blue-soft', 'warm', 'warm-soft', 'violet', 'green', 'amber'];
  function readColors() {
    for (const n of NAMES) {
      probe.style.color = `var(--${n})`;
      const m = getComputedStyle(probe).color.match(/[\d.]+/g) || [0, 0, 0];
      C[n] = m.slice(0, 3).map(Number);
    }
  }
  const col = (n, a = 1) => { const c = C[n]; return `rgba(${c[0]},${c[1]},${c[2]},${a})`; };
  const mix = (n1, n2, t, a = 1) => { const p = C[n1], q = C[n2]; return `rgba(${p.map((v, i) => Math.round(lerp(v, q[i], t))).join(',')},${a})`; };
  readColors();

  /* ---------- theme toggle ---------- */
  const themeBtn = document.querySelector('.theme');
  const darkMQ = matchMedia('(prefers-color-scheme: dark)');
  const isDark = () => (root.dataset.theme ? root.dataset.theme === 'dark' : darkMQ.matches);
  function themeChanged() { readColors(); figs.forEach((f) => f.paint()); }
  themeBtn?.addEventListener('click', () => {
    const next = isDark() ? 'light' : 'dark';
    root.dataset.theme = next;
    try { localStorage.setItem('tesseract-theme', next); } catch (e) { /* private mode */ }
    themeChanged();
  });
  darkMQ.addEventListener?.('change', () => { if (!root.dataset.theme) themeChanged(); });

  /* ---------- figure framework ---------- */
  const figs = [];
  class Fig {
    constructor(canvas, spec, button) {
      this.cv = canvas; this.ctx = canvas.getContext('2d'); this.spec = spec; this.btn = button;
      this.t = spec.start || 0; this.visible = false; this.playing = !reduce; this.w = 0; this.h = 0;
      if (reduce) this.t = spec.still ?? this.t;
      new ResizeObserver(() => this.resize()).observe(canvas);
      new IntersectionObserver((es) => { this.visible = es[0].isIntersecting; if (this.visible) tick.wake(); }, { rootMargin: '80px' }).observe(canvas);
      if (button) {
        if (spec.loop === false) button.hidden = true;
        button.addEventListener('click', () => this.setPlaying(!this.playing));
        this.syncButton();
      }
      spec.setup?.(this);
      figs.push(this);
    }
    setPlaying(p) {
      this.playing = p;
      if (p && reduce && this.t === this.spec.still) this.t = this.spec.start || 0;
      this.syncButton(); tick.wake();
    }
    syncButton() {
      if (!this.btn) return;
      this.btn.classList.toggle('paused', !this.playing);
      this.btn.setAttribute('aria-label', this.playing ? 'Pause animation' : 'Play animation');
      this.btn.title = this.playing ? 'Pause' : 'Play';
    }
    resize() {
      const r = this.cv.getBoundingClientRect();
      if (!r.width) return;
      const dpr = Math.min(2.5, window.devicePixelRatio || 1);
      this.w = r.width; this.h = r.height; this.dpr = dpr;
      this.cv.width = Math.round(r.width * dpr); this.cv.height = Math.round(r.height * dpr);
      this.paint();
    }
    paint() {
      if (!this.w) return;
      const g = this.ctx;
      g.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
      g.clearRect(0, 0, this.w, this.h);
      const s = this.spec;
      const t = s.loop === false ? Math.min(this.t, s.period) : this.t % s.period;
      s.draw(this, g, t, Math.floor(this.t / s.period));
    }
    // Text in the interface face, scaled with the figure.
    text(str, x, y, { size = 13, weight = 500, color = col('ink'), align = 'left', base = 'middle', family = 'Inter', italic = false } = {}) {
      const g = this.ctx;
      g.font = `${italic ? 'italic ' : ''}${weight} ${size * this.k}px ${family}, system-ui, sans-serif`;
      g.fillStyle = color; g.textAlign = align; g.textBaseline = base;
      g.fillText(str, x, y);
    }
    get k() { return clamp(this.w / 760, .68, 1.12); }
  }

  const tick = {
    last: 0, running: false,
    wake() { if (!this.running) { this.running = true; this.last = performance.now(); requestAnimationFrame(this.frame); } },
    frame: (now) => {
      const dt = Math.min(.05, (now - tick.last) / 1000);
      tick.last = now;
      let any = false;
      for (const f of figs) {
        if (!f.visible) continue;
        if (f.playing) {
          f.t += dt;
          if (f.spec.loop === false && f.t > f.spec.period) { f.t = f.spec.period; f.playing = false; }
          else any = true;
          f.paint();
        } else if (f.spec.always) { any = true; f.paint(); }
      }
      if (any) requestAnimationFrame(tick.frame); else tick.running = false;
    },
  };

  // Shared drawing pieces.
  function roundRect(g, x, y, w, h, r) { g.beginPath(); g.roundRect ? g.roundRect(x, y, w, h, r) : g.rect(x, y, w, h); }
  function arrow(g, x1, y1, x2, y2, size, color, width = 1.4, dash) {
    g.save(); g.strokeStyle = color; g.fillStyle = color; g.lineWidth = width; if (dash) g.setLineDash(dash);
    g.beginPath(); g.moveTo(x1, y1); g.lineTo(x2, y2); g.stroke(); g.setLineDash([]);
    const a = Math.atan2(y2 - y1, x2 - x1);
    g.beginPath(); g.moveTo(x2, y2); g.lineTo(x2 - size * Math.cos(a - .45), y2 - size * Math.sin(a - .45)); g.lineTo(x2 - size * Math.cos(a + .45), y2 - size * Math.sin(a + .45)); g.closePath(); g.fill();
    g.restore();
  }
  function check(g, x, y, s, color, p = 1) {
    g.save(); g.strokeStyle = color; g.lineWidth = Math.max(1.6, s * .16); g.lineCap = 'round'; g.lineJoin = 'round';
    const pts = [[x - s * .45, y], [x - s * .1, y + s * .35], [x + s * .5, y - s * .4]];
    const L1 = Math.hypot(pts[1][0] - pts[0][0], pts[1][1] - pts[0][1]), L2 = Math.hypot(pts[2][0] - pts[1][0], pts[2][1] - pts[1][1]);
    const d = p * (L1 + L2);
    g.beginPath(); g.moveTo(...pts[0]);
    if (d <= L1) g.lineTo(lerp(pts[0][0], pts[1][0], d / L1), lerp(pts[0][1], pts[1][1], d / L1));
    else { g.lineTo(...pts[1]); const q = (d - L1) / L2; g.lineTo(lerp(pts[1][0], pts[2][0], q), lerp(pts[1][1], pts[2][1], q)); }
    g.stroke(); g.restore();
  }
  function cross(g, x, y, s, color, p = 1) {
    g.save(); g.strokeStyle = color; g.lineWidth = Math.max(1.8, s * .18); g.lineCap = 'round';
    const a = clamp(p * 2), b = clamp(p * 2 - 1);
    g.beginPath(); g.moveTo(x - s / 2, y - s / 2); g.lineTo(x - s / 2 + s * a, y - s / 2 + s * a);
    if (b > 0) { g.moveTo(x + s / 2, y - s / 2); g.lineTo(x + s / 2 - s * b, y - s / 2 + s * b); }
    g.stroke(); g.restore();
  }
  function pill(f, str, x, y, { fg = col('ink'), bg = col('paper'), stroke = col('rule'), size = 12, align = 'center', weight = 500 } = {}) {
    const g = f.ctx; g.font = `${weight} ${size * f.k}px Inter, system-ui, sans-serif`;
    const w = g.measureText(str).width + 16 * f.k, h = (size + 10) * f.k;
    const x0 = align === 'center' ? x - w / 2 : align === 'right' ? x - w : x;
    roundRect(g, x0, y - h / 2, w, h, h / 2); g.fillStyle = bg; g.fill(); if (stroke) { g.strokeStyle = stroke; g.lineWidth = 1; g.stroke(); }
    f.text(str, x0 + w / 2, y + .5, { size, weight, color: fg, align: 'center' });
    return w;
  }

  /* =========================================================================
     Fig. 1: the tesseract (cover). 16 vertices of the 4-cube, rotated in 4D,
     projected 4D -> 3D -> 2D. Drag to turn it.
     ========================================================================= */
  const V = [];
  for (let i = 0; i < 16; i++) V.push([i & 1 ? 1 : -1, i & 2 ? 1 : -1, i & 4 ? 1 : -1, i & 8 ? 1 : -1]);
  const E = [];
  for (let i = 0; i < 16; i++) for (let b = 0; b < 4; b++) { const j = i ^ (1 << b); if (j > i) E.push([i, j, b]); }
  const FACES = [];
  for (let a = 0; a < 4; a++) for (let b = a + 1; b < 4; b++) for (let i = 0; i < 16; i++) { if (!(i & (1 << a)) && !(i & (1 << b))) FACES.push([i, i | 1 << a, i | 1 << a | 1 << b, i | 1 << b]); }
  const rot = (p, i, j, a) => { const c = Math.cos(a), s = Math.sin(a), x = p[i], y = p[j]; p[i] = x * c - y * s; p[j] = x * s + y * c; };
  const hero = {
    period: 1e9, start: 0, still: 1.2, always: false,
    drag: { x: 0, y: 0, vx: 0, vy: 0 },
    setup(f) {
      const cv = f.cv; let down = null;
      cv.addEventListener('pointerdown', (e) => { down = { x: e.clientX, y: e.clientY }; cv.setPointerCapture(e.pointerId); hero.held = true; tick.wake(); });
      cv.addEventListener('pointermove', (e) => {
        if (!down) return;
        const dx = (e.clientX - down.x) / 160, dy = (e.clientY - down.y) / 160;
        hero.drag.x += dx; hero.drag.y += dy; hero.drag.vx = dx; hero.drag.vy = dy; down = { x: e.clientX, y: e.clientY };
        if (!f.playing) f.paint();
      });
      const up = () => { down = null; hero.held = false; };
      cv.addEventListener('pointerup', up); cv.addEventListener('pointercancel', up);
    },
    draw(f, g, t) {
      // On the white paper's blue cover the figure is drawn in white light.
      const deep = !!f.cv.closest('.deep');
      const LIGHT = { blue: [255, 255, 255], ink: [178, 188, 255], muted: [201, 208, 255], rule: [118, 131, 246], bg: [26, 39, 204] };
      const hc = deep ? (n, a = 1) => `rgba(${LIGHT[n].join(',')},${a})` : col;
      // Printed canvases lose their transparency, so the cover's blue goes underneath.
      if (deep && matchMedia('print').matches) { g.fillStyle = hc('bg'); g.fillRect(0, 0, f.w, f.h); }
      const { w, h } = f, cx = w / 2, cy = h * (deep ? .49 : .48), R = Math.min(w, h) * .36;
      const d = hero.drag;
      if (!hero.held && f.playing) { d.x += d.vx; d.y += d.vy; d.vx *= .94; d.vy *= .94; }

      // Instrument rings behind the figure.
      g.save(); g.translate(cx, cy);
      g.strokeStyle = hc('rule', .9); g.lineWidth = 1;
      for (const r of [1.28, 1.02]) { g.beginPath(); g.arc(0, 0, R * r, 0, TAU); g.stroke(); }
      for (let i = 0; i < 72; i++) {
        const a = i / 72 * TAU + t * .02, r1 = R * 1.28, r2 = r1 + (i % 6 === 0 ? 9 : 4);
        g.strokeStyle = col(i % 18 === 0 ? 'blue' : 'muted', i % 6 === 0 ? .55 : .3);
        g.beginPath(); g.moveTo(Math.cos(a) * r1, Math.sin(a) * r1); g.lineTo(Math.cos(a) * r2, Math.sin(a) * r2); g.stroke();
      }
      g.restore();

      const a1 = t * .23 + d.x, a2 = t * .17 + d.y, a3 = t * .11;
      const P = V.map((v) => {
        const p = v.slice();
        rot(p, 0, 3, a1); rot(p, 1, 3, a2 * .8); rot(p, 2, 3, a3);
        rot(p, 0, 2, .45 + t * .07 + d.x * .6); rot(p, 1, 2, .35 + d.y * .6);
        const k4 = 2.4 / (4.2 - p[3]);
        const q = [p[0] * k4, p[1] * k4, p[2] * k4];
        const k3 = 2.6 / (5 - q[2]);
        return { x: cx + q[0] * k3 * R * 1.45, y: cy + q[1] * k3 * R * 1.45, z: q[2], w: p[3] };
      });
      const edges = E.map(([i, j, b]) => ({ i, j, b, z: (P[i].z + P[j].z) / 2 })).sort((p, q) => p.z - q.z);
      const zMin = -1.4, zMax = 1.4;
      if (deep) for (const q of FACES) {
        g.beginPath(); q.forEach((i, n) => (n ? g.lineTo(P[i].x, P[i].y) : g.moveTo(P[i].x, P[i].y))); g.closePath();
        g.fillStyle = 'rgba(255,255,255,.035)'; g.fill();
      }
      // Soft glow pass.
      g.lineCap = 'round';
      for (const e of edges) {
        const p = P[e.i], q = P[e.j], depth = clamp((e.z - zMin) / (zMax - zMin));
        g.strokeStyle = hc('blue', .06 + depth * .1); g.lineWidth = 6 + depth * 6;
        g.beginPath(); g.moveTo(p.x, p.y); g.lineTo(q.x, q.y); g.stroke();
      }
      for (const e of edges) {
        const p = P[e.i], q = P[e.j], depth = clamp((e.z - zMin) / (zMax - zMin));
        const inner = P[e.i].w + P[e.j].w > 0;
        g.strokeStyle = e.b === 3 ? hc('blue', .35 + depth * .55) : inner ? hc('blue', .5 + depth * .5) : hc('ink', .28 + depth * .62);
        g.lineWidth = .9 + depth * 1.5;
        g.beginPath(); g.moveTo(p.x, p.y); g.lineTo(q.x, q.y); g.stroke();
      }
      for (const p of P.slice().sort((a, b) => a.z - b.z)) {
        const depth = clamp((p.z - zMin) / (zMax - zMin)), r = 2 + depth * 2.6;
        g.beginPath(); g.arc(p.x, p.y, r + 1.5, 0, TAU); g.fillStyle = hc('bg'); g.fill();
        g.beginPath(); g.arc(p.x, p.y, r, 0, TAU); g.fillStyle = p.w > 0 ? hc('blue', .6 + depth * .4) : hc('ink', .5 + depth * .5); g.fill();
      }
    },
  };

  /* =========================================================================
     Fig. 2: iVRF leader election.
     ========================================================================= */
  const ivrf = {
    period: 13, still: 9.2,
    draw(f, g, t, loop) {
      const { w, h } = f, k = f.k, N = 16;
      const fade = 1 - seg(t, 12.2, 13);
      g.globalAlpha = fade;
      const mx = w * .08, span = w - mx * 2, xs = (i) => mx + span * (i + .5) / N;
      const yLeaf = h * .56, yRoot = h * .12, levels = 4, ly = (l) => lerp(yLeaf, yRoot, l / levels);
      const box = Math.min(26 * k, span / N * .62);
      const thr = .2;
      const vals = Array.from({ length: N }, (_, i) => .06 + .9 * rnd(loop, i, 7));
      if (!vals.some((v) => v < thr)) vals[(loop * 5 + 3) % N] = .12;
      const win = vals.map((v) => v < thr);
      const pick = win.indexOf(true, (loop * 3) % N) >= 0 ? win.indexOf(true, (loop * 3) % N) : win.indexOf(true);

      // Phase A: leaves, tree, root.
      const pLeaf = (i) => easeOut(seg(t, .1 + i * .06, .5 + i * .06));
      const pLevel = (l) => seg(t, 1.3 + (l - 1) * .38, 1.7 + (l - 1) * .38);
      const pPath = seg(t, 7.8, 9.4);
      const onPath = (l, j) => (pick >> l) === j;
      const sibling = (l, j) => ((pick >> l) ^ 1) === j;
      for (let l = 1; l <= levels; l++) {
        const n = N >> l;
        for (let j = 0; j < n; j++) {
          const x = (xs(j * (1 << l)) + xs((j + 1) * (1 << l) - 1)) / 2, y = ly(l);
          const p = pLevel(l);
          if (p <= 0) continue;
          for (const c of [2 * j, 2 * j + 1]) {
            const cl = l - 1, cx = cl === 0 ? xs(c) : (xs(c * (1 << cl)) + xs((c + 1) * (1 << cl) - 1)) / 2, cy = ly(cl);
            const hot = pPath > 0 && onPath(cl, c) && onPath(l, j);
            g.strokeStyle = hot ? col('blue', .4 + .6 * pPath) : col('muted', .45 * p);
            g.lineWidth = hot ? 2.2 : 1;
            g.beginPath(); g.moveTo(cx, cy - (cl === 0 ? box / 2 : 4)); g.lineTo(lerp(cx, x, p), lerp(cy, y, p)); g.stroke();
          }
          if (l < levels) {
            const sib = pPath > 0 && sibling(l, j), path = pPath > 0 && onPath(l, j);
            g.beginPath(); g.arc(x, y, 4.2 * k * (.6 + .4 * p), 0, TAU);
            g.fillStyle = path ? col('blue') : col('paper'); g.fill();
            g.strokeStyle = sib ? col('blue') : col('muted', .8); g.lineWidth = sib ? 2 : 1.2; g.stroke();
            if (sib && pPath > .5) { g.beginPath(); g.arc(x, y, 9 * k, 0, TAU); g.strokeStyle = col('blue', .35); g.setLineDash([3, 3]); g.stroke(); g.setLineDash([]); }
          }
        }
      }
      // Root.
      const pr = back(seg(t, 2.8, 3.4));
      if (pr > 0) {
        const x = w / 2, y = yRoot, r = 15 * k * pr;
        const ring = seg(t, 3.2, 4.4);
        if (ring > 0 && ring < 1) { g.beginPath(); g.arc(x, y, r + ring * 26 * k, 0, TAU); g.strokeStyle = col('blue', .5 * (1 - ring)); g.lineWidth = 2; g.stroke(); }
        g.beginPath(); g.arc(x, y, r, 0, TAU); g.fillStyle = col('blue'); g.fill();
        f.text('C', x, y + 1, { size: 15, weight: 600, color: col('bg'), align: 'center', family: 'Spectral' });
        g.globalAlpha = fade * seg(t, 3.2, 3.8);
        f.text('commitment, registered on chain', x + 24 * k, y - 1, { size: 12.5, color: col('ink-2') });
        f.text('intended schedule; see empty-window gap', x + 24 * k, y + 15 * k, { size: 11.5, color: col('muted'), weight: 400 });
        g.globalAlpha = fade;
      }
      // Leaves.
      for (let i = 0; i < N; i++) {
        const p = pLeaf(i);
        if (!p) continue;
        const x = xs(i), y = yLeaf + (1 - p) * 10;
        g.globalAlpha = fade * p;
        const isPick = pPath > 0 && i === pick;
        roundRect(g, x - box / 2, y - box / 2, box, box, 3 * k);
        g.fillStyle = isPick ? col('blue') : win[i] && t > 7.2 ? col('blue-soft') : col('paper'); g.fill();
        g.strokeStyle = win[i] && t > 7.2 ? col('blue') : col('ink', .5); g.lineWidth = win[i] && t > 7.2 ? 1.6 : 1; g.stroke();
        if (box > 15) f.text(`v${i}`, x, y + .5, { size: 9.5, color: isPick ? col('bg') : col('muted'), align: 'center', family: 'JetBrains Mono', weight: 400 });
      }
      g.globalAlpha = fade * seg(t, .4, 1);
      f.text('one secret per slot', mx - 4, yLeaf - box / 2 - 12 * k, { size: 11.5, color: col('muted'), weight: 400 });
      g.globalAlpha = fade;

      // Phase B: the nonce arrives and leader values are computed in a sweep.
      const pn = easeOut(seg(t, 3.9, 4.6));
      if (pn > 0) {
        const nx = mx, ny = yRoot;
        g.globalAlpha = fade * pn;
        pill(f, `epoch nonce η  ·  draw ${loop + 1}`, nx, ny + (1 - pn) * -14, { fg: col('bg'), bg: col('ink'), stroke: null, align: 'left', size: 12, weight: 600 });
        g.globalAlpha = fade;
      }
      const yBase = h * .86, bh = h * .22;
      const sweep = seg(t, 4.6, 6.8);
      if (sweep > 0) {
        g.strokeStyle = col('rule'); g.lineWidth = 1; g.beginPath(); g.moveTo(mx, yBase); g.lineTo(w - mx, yBase); g.stroke();
        for (let i = 0; i < N; i++) {
          const local = easeOut(clamp(sweep * N * 1.15 - i * 1.0, 0, 1));
          if (!local) continue;
          const x = xs(i), bw = Math.max(4, box * .5), hh = vals[i] * bh * local;
          const lit = t > 7.2 && win[i];
          roundRect(g, x - bw / 2, yBase - hh, bw, hh, [2, 2, 0, 0]);
          g.fillStyle = lit ? col('blue') : col('muted', .35); g.fill();
          // spark where the hash lands
          if (local < 1) { g.beginPath(); g.arc(x, yBase - hh, 3, 0, TAU); g.fillStyle = col('warm'); g.fill(); }
        }
        const sx = lerp(mx, w - mx, sweep);
        if (sweep < 1) { g.strokeStyle = col('warm', .6); g.setLineDash([2, 3]); g.beginPath(); g.moveTo(sx, yLeaf + box); g.lineTo(sx, yBase); g.stroke(); g.setLineDash([]); }
        g.globalAlpha = fade * seg(t, 4.6, 5.2);
        f.text('leader value  y = H(C, vᵢ, η, i)', mx, yBase + 14 * k, { size: 11.5, color: col('muted'), weight: 400 });
        g.globalAlpha = fade;
      }
      const pt = seg(t, 6.8, 7.3);
      if (pt > 0) {
        const ty = yBase - thr * bh;
        g.strokeStyle = col('blue', pt); g.lineWidth = 1.4; g.setLineDash([5, 4]);
        g.beginPath(); g.moveTo(mx - 6, ty); g.lineTo(lerp(mx, w - mx + 6, pt), ty); g.stroke(); g.setLineDash([]);
        g.globalAlpha = fade * pt;
        f.text('threshold φ(σ)', w - mx, ty - 10 * k, { size: 11.5, color: col('blue'), align: 'right', weight: 600 });
        f.text(`${win.filter(Boolean).length} of ${N} slots lead`, w - mx, yBase + 14 * k, { size: 11.5, color: col('ink-2'), align: 'right', weight: 600 });
        g.globalAlpha = fade;
      }
      // Phase D: the proof for one winning slot.
      if (pPath > 0) {
        const x = xs(pick), y = yLeaf + box / 2 + 15 * k;
        g.globalAlpha = fade * pPath;
        pill(f, 'π = (vᵢ, path)', clamp(x, mx + 50 * k, w - mx - 50 * k), y + 6 * k, { fg: col('blue'), bg: col('paper'), stroke: col('blue'), size: 11.5, weight: 600 });
        g.globalAlpha = fade;
      }
      g.globalAlpha = 1;
    },
  };

  /* =========================================================================
     Fig. 3: hash KES forward security.
     ========================================================================= */
  const kes = {
    period: 15, still: 11.6,
    draw(f, g, t) {
      const { w, h } = f, k = f.k;
      const fade = 1 - seg(t, 14.2, 15);
      g.globalAlpha = fade;
      const P = 6, mx = w * .08, px = (i) => lerp(mx + 20 * k, w - mx - 20 * k, i / (P - 1)), py = h * .2;
      const per = 2.6, nPer = 3;
      const cur = Math.min(nPer, Math.floor(t / per)); // current period index
      const tin = t - cur * per; // time inside the period
      const S = 12, slotT = .17;
      // seed chain
      for (let i = 0; i < P; i++) {
        const x = px(i);
        const erased = i < cur;
        const eraseP = i < cur ? seg(t, (i + 1) * per - .25, (i + 1) * per + .35) : 0;
        if (i < P - 1) {
          const ok = i < cur || (i === cur && tin > S * slotT + .1 && cur < nPer);
          arrow(g, x + 16 * k, py, px(i + 1) - 18 * k, py, 6 * k, ok ? col('ink', .7) : col('muted', .4), 1.2);
          f.text('H', (x + px(i + 1)) / 2, py - 11 * k, { size: 11, color: col('muted'), align: 'center', family: 'JetBrains Mono', weight: 400 });
        }
        const active = i === cur;
        g.beginPath(); g.arc(x, py, 14 * k, 0, TAU);
        if (erased) {
          g.setLineDash([3, 3]); g.strokeStyle = col('muted', lerp(1, .55, eraseP)); g.lineWidth = 1.2; g.stroke(); g.setLineDash([]);
          g.fillStyle = col('tint'); g.fill();
          g.globalAlpha = fade * (1 - eraseP * .5);
          f.text(`s${i}`, x, py + 1, { size: 12, color: col('muted', .7), align: 'center', family: 'Spectral', italic: true });
          g.globalAlpha = fade;
          if (eraseP > 0) cross(g, x, py, 12 * k, col('muted', .8), eraseP);
        } else {
          g.fillStyle = active ? col('blue') : col('paper'); g.fill();
          g.strokeStyle = active ? col('blue') : col('ink', .5); g.lineWidth = 1.3; g.stroke();
          f.text(`s${i}`, x, py + 1, { size: 12.5, weight: 600, color: active ? col('bg') : col('ink-2'), align: 'center', family: 'Spectral', italic: true });
        }
        f.text(i < cur ? 'erased' : i === cur ? 'current' : 'future', x, py + 28 * k, { size: 10.5, color: i === cur ? col('blue') : col('muted'), align: 'center', weight: i === cur ? 600 : 400 });
      }
      f.text('period seeds  sₜ₊₁ = H(sₜ)', mx, py - 32 * k, { size: 11.5, color: col('muted'), weight: 400 });

      // bottom tree of the current period (moves with the period)
      const fx = lerp(px(Math.max(0, cur - 1)), px(cur), ease(seg(tin, 0, .45))) || px(cur);
      const yL = h * .74, lx = (i) => lerp(w * .16, w * .84, (i + .5) / S), bx = Math.min(22 * k, (w * .68) / S * .7);
      g.fillStyle = col('blue', .05); g.strokeStyle = col('blue', .25); g.lineWidth = 1;
      g.beginPath(); g.moveTo(fx, py + 40 * k); g.lineTo(lx(0) - bx / 2 - 6, yL - bx / 2 - 8); g.lineTo(lx(S - 1) + bx / 2 + 6, yL - bx / 2 - 8); g.closePath(); g.fill(); g.stroke();
      f.text(`period ${Math.min(cur, nPer)}: one WOTS+ key per slot`, w / 2, yL - bx / 2 - 22 * k, { size: 11.5, color: col('blue'), align: 'center', weight: 600 });
      const attack = t > nPer * per;
      const signedUpTo = attack ? S : Math.floor(tin / slotT);
      for (let i = 0; i < S; i++) {
        const x = lx(i), signed = i < signedUpTo, justNow = !attack && i === signedUpTo - 1;
        roundRect(g, x - bx / 2, yL - bx / 2, bx, bx, 3);
        g.fillStyle = justNow ? col('blue') : signed ? col('tint-2') : col('paper'); g.fill();
        g.strokeStyle = signed ? col('ink', .35) : col('ink', .6); g.lineWidth = 1; g.stroke();
        if (signed && !justNow) check(g, x, yL, bx * .45, col('muted'), 1);
        if (justNow) {
          const up = seg(tin % slotT, 0, slotT);
          g.globalAlpha = fade * (1 - up);
          roundRect(g, x - bx * .7, yL - bx - 22 * k * up - 10, bx * 1.4, bx * .7, 2); g.fillStyle = col('blue', .25); g.fill();
          g.globalAlpha = fade;
        }
      }
      f.text('used keys never sign again', w * .16, yL + bx / 2 + 18 * k, { size: 11, color: col('muted'), weight: 400 });

      // the attack
      if (attack) {
        const ta = t - nPer * per;
        const ax = px(cur) + 10 * k, ay = py + 62 * k;
        const pa = back(seg(ta, 0, .5));
        g.beginPath(); g.arc(ax, ay, 12 * k * pa, 0, TAU); g.fillStyle = col('warm'); g.fill();
        if (pa > .5) f.text('A', ax, ay + 1, { size: 12, weight: 700, color: col('bg'), align: 'center' });
        g.globalAlpha = fade * seg(ta, .3, .8);
        f.text('key stolen now', ax + 18 * k, ay, { size: 11.5, color: col('warm'), weight: 600 });
        g.globalAlpha = fade;
        const pArc = ease(seg(ta, 1, 2.6));
        if (pArc > 0) {
          const tx = px(1), ty = py + 16 * k;
          g.strokeStyle = col('warm'); g.lineWidth = 1.6; g.setLineDash([5, 4]);
          g.beginPath();
          const cxp = (ax + tx) / 2, cyp = ay + 40 * k;
          for (let s = 0; s <= pArc + 1e-6; s += .02) {
            const q = Math.min(s, pArc), x = (1 - q) * (1 - q) * ax + 2 * (1 - q) * q * cxp + q * q * tx, y = (1 - q) * (1 - q) * ay + 2 * (1 - q) * q * cyp + q * q * ty;
            s === 0 ? g.moveTo(x, y) : g.lineTo(x, y);
          }
          g.stroke(); g.setLineDash([]);
          const pX = seg(ta, 2.6, 3.1);
          if (pX > 0) {
            cross(g, tx, py, 22 * k, col('warm'), pX);
            g.globalAlpha = fade * seg(ta, 3, 3.6);
            pill(f, 'past seed erased: no forgery for past slots', clamp(tx + 10 * k, mx + 140 * k, w - mx - 140 * k), py + 84 * k, { fg: col('warm'), bg: col('paper'), stroke: col('warm'), size: 12, weight: 600 });
            g.globalAlpha = fade;
          }
        }
      }
      g.globalAlpha = 1;
    },
  };

  /* =========================================================================
     Fig. 4: migration and the checkpoint.
     ========================================================================= */
  const migration = {
    period: 15, still: 11.4,
    draw(f, g, t) {
      const { w, h } = f, k = f.k;
      const fade = 1 - seg(t, 14.2, 15);
      g.globalAlpha = fade;
      const mx = w * .04, eras = [[0, .36, 'Classical', 'Ed25519', 'muted'], [.36, .68, 'Hybrid', 'Ed25519 and PQ, both required', 'violet'], [.68, 1, 'Post-quantum only', 'hash KES or ML-DSA', 'blue']];
      const X = (u) => lerp(mx, w - mx, u);
      const yTop = h * .1, yBand = h * .9;
      eras.forEach(([a, b, name, sub, c], i) => {
        g.fillStyle = col(c, i === 0 ? .06 : .07); g.fillRect(X(a), yTop, X(b) - X(a) - 2, yBand - yTop);
        g.fillStyle = col(c, .8); g.fillRect(X(a), yTop, X(b) - X(a) - 2, 2.5);
        f.text(name, X(a) + 10 * k, yTop + 18 * k, { size: 13, weight: 600, color: col('ink') });
        if (w > 520) f.text(sub, X(a) + 10 * k, yTop + 35 * k, { size: 11, color: col('muted'), weight: 400 });
      });
      const n = 18, y = h * .44, bs = Math.min(26 * k, (w - mx * 2) / n * .55);
      const bx = (i) => X((i + .5) / n);
      const eraOf = (i) => ((i + .5) / n < .36 ? 0 : (i + .5) / n < .68 ? 1 : 2);
      const cp = 7; // checkpoint block: first hybrid-era block
      // main chain
      for (let i = 0; i < n; i++) {
        const p = easeOut(seg(t, .2 + i * .22, .6 + i * .22));
        if (!p) continue;
        const x = bx(i), e = eraOf(i);
        if (i > 0) { g.strokeStyle = col('ink', .35 * p); g.lineWidth = 1.2; g.beginPath(); g.moveTo(bx(i - 1) + bs / 2, y); g.lineTo(x - bs / 2, y); g.stroke(); }
        g.globalAlpha = fade * p;
        roundRect(g, x - bs / 2, y - bs / 2 + (1 - p) * 8, bs, bs, 3);
        if (e === 0) { g.fillStyle = col('paper'); g.fill(); g.strokeStyle = col('muted'); g.lineWidth = 1.2; g.stroke(); }
        else if (e === 1) {
          g.save(); g.clip(); g.fillStyle = col('paper'); g.fillRect(x - bs / 2, y - bs / 2, bs, bs); g.fillStyle = col('violet', .85); g.fillRect(x, y - bs / 2, bs / 2, bs); g.restore();
          roundRect(g, x - bs / 2, y - bs / 2, bs, bs, 3); g.strokeStyle = col('violet'); g.lineWidth = 1.2; g.stroke();
        } else { g.fillStyle = col('blue'); g.fill(); }
        g.globalAlpha = fade;
      }
      // checkpoint flag
      const pf = back(seg(t, 4.4, 5));
      if (pf > 0) {
        const x = bx(cp), top = y - bs / 2 - 46 * k * pf;
        g.strokeStyle = col('ink'); g.lineWidth = 1.6; g.beginPath(); g.moveTo(x, y - bs / 2 - 2); g.lineTo(x, top); g.stroke();
        g.fillStyle = col('warm'); g.beginPath(); g.moveTo(x, top); g.lineTo(x + 18 * k, top + 6 * k); g.lineTo(x, top + 12 * k); g.closePath(); g.fill();
        g.globalAlpha = fade * seg(t, 4.8, 5.3);
        f.text('checkpoint', x + 22 * k, top + 6 * k, { size: 12, weight: 600, color: col('warm') });
        g.globalAlpha = fade;
      }
      // forged branch
      const yF = h * .72;
      const from = 2;
      const fn = cp - from; // forged blocks reaching the checkpoint height
      const pq = back(seg(t, 5.4, 6));
      if (pq > 0) {
        const qx = bx(from) - bs * .2, qy = yF + 34 * k;
        g.beginPath(); g.arc(qx, qy, 11 * k * pq, 0, TAU); g.fillStyle = col('warm'); g.fill();
        if (pq > .6) f.text('Q', qx, qy + 1, { size: 12, weight: 700, color: col('bg'), align: 'center' });
        g.globalAlpha = fade * seg(t, 5.8, 6.3);
        f.text('quantum adversary forges classical signatures', qx + 18 * k, qy, { size: 11.5, color: col('warm'), weight: 500 });
        g.globalAlpha = fade;
      }
      for (let j = 1; j <= fn; j++) {
        const p = easeOut(seg(t, 6.2 + j * .45, 6.6 + j * .45));
        if (!p) continue;
        const x = bx(from + j), px0 = j === 1 ? bx(from) : bx(from + j - 1);
        g.strokeStyle = col('warm', .7); g.lineWidth = 1.2; g.setLineDash([3, 3]);
        g.beginPath(); g.moveTo(px0 + (j === 1 ? 0 : bs / 2), j === 1 ? y + bs / 2 : yF); g.lineTo(x - bs / 2, yF); g.stroke(); g.setLineDash([]);
        const last = j === fn;
        g.globalAlpha = fade * p;
        roundRect(g, x - bs / 2, yF - bs / 2, bs, bs, 3); g.fillStyle = col('warm-soft'); g.fill();
        g.strokeStyle = col('warm'); g.setLineDash([3, 2]); g.lineWidth = 1.3; g.stroke(); g.setLineDash([]);
        g.globalAlpha = fade;
        if (last) {
          const px = seg(t, 9.6, 10.2);
          if (px > 0) {
            g.strokeStyle = col('warm', .8); g.lineWidth = 2; g.beginPath(); g.moveTo(x + bs / 2 + 6, yF - bs); g.lineTo(x + bs / 2 + 6, yF + bs); g.stroke();
            cross(g, x, yF, bs * .55, col('warm'), px);
            g.globalAlpha = fade * seg(t, 10.1, 10.7);
            pill(f, 'rejected: does not match the checkpoint', Math.min(w - mx - 130 * k, x + bs + 130 * k), yF, { fg: col('warm'), bg: col('paper'), stroke: col('warm'), size: 12, weight: 600 });
            g.globalAlpha = fade;
          }
        }
      }
      g.globalAlpha = 1;
    },
  };

  /* =========================================================================
     Fig. 5: ALBA Telescope. Even loops: an honest prover with many votes finds a chain.
     Odd loops: a prover holding at most n_f seats dead-ends at an empty bin.
     ========================================================================= */
  const NB = 20, SEATS = 64;
  const seatBin = Array.from({ length: SEATS }, (_, s) => (s < NB ? s : Math.floor(rnd(s, 3) * NB)));
  const seatOff = Array.from({ length: SEATS }, (_, s) => rnd(s, 5));
  const telescope = {
    period: 11, still: 8.4,
    draw(f, g, t, loop) {
      const { w, h } = f, k = f.k;
      const adv = loop % 2 === 1;
      const fade = 1 - seg(t, 10.3, 11);
      g.globalAlpha = fade;
      const wide = w > 560;
      const cx = wide ? w * .34 : w * .5, cy = wide ? h * .52 : h * .44, R = wide ? Math.min(h * .37, w * .26) : Math.min(h * .33, w * .38);
      const valid = (s) => !adv || rnd(s, loop, 11) < .36;
      const binHas = Array.from({ length: NB }, (_, b) => seatBin.some((s, i) => s === b && valid(i)));
      // chain targets
      const U = 7;
      const targets = [];
      let deadAt = -1;
      for (let i = 0; i < U; i++) {
        let b = Math.floor(rnd(loop, i, 19) * NB);
        if (adv && i === 3) { const empties = binHas.map((x, j) => (x ? -1 : j)).filter((j) => j >= 0); if (empties.length) b = empties[Math.floor(rnd(loop, 23) * empties.length)]; }
        if (!adv && !binHas[b]) b = binHas.indexOf(true);
        if (adv && !binHas[b] && deadAt < 0) deadAt = i;
        targets.push(b);
        if (deadAt >= 0) break;
      }
      const angle = (b) => (b + .5) / NB * TAU - Math.PI / 2;
      const seatPos = (s) => {
        const b = seatBin[s], idx = seatBin.slice(0, s).filter((x) => x === b).length;
        const a = angle(b) + (seatOff[s] - .5) * (TAU / NB) * .55, r = R * (.84 - idx * .1);
        return [cx + Math.cos(a) * r, cy + Math.sin(a) * r];
      };
      // ring and bins
      const hop = (t - 1) / .85;
      const curHop = Math.floor(hop);
      for (let b = 0; b < NB; b++) {
        const a0 = b / NB * TAU - Math.PI / 2 + .02, a1 = (b + 1) / NB * TAU - Math.PI / 2 - .02;
        const target = curHop >= 0 && targets[Math.min(curHop, targets.length - 1)] === b && t < 1 + targets.length * .85 + .6;
        g.beginPath(); g.arc(cx, cy, R, a0, a1); g.arc(cx, cy, R * .55, a1, a0, true); g.closePath();
        g.fillStyle = target ? (adv && !binHas[b] ? col('warm', .16) : col('blue', .12)) : col('paper', .7); g.fill();
        g.strokeStyle = col('rule'); g.lineWidth = 1; g.stroke();
        if (R > 90) { const a = angle(b); f.text(String(b), cx + Math.cos(a) * R * 1.08, cy + Math.sin(a) * R * 1.08, { size: 9.5, color: col('muted', .8), align: 'center', family: 'JetBrains Mono', weight: 400 }); }
      }
      for (let s = 0; s < SEATS; s++) {
        const [x, y] = seatPos(s), ok = valid(s);
        g.beginPath(); g.arc(x, y, 3.2 * k, 0, TAU);
        if (ok) { g.fillStyle = col('ink', .75); g.fill(); } else { g.strokeStyle = col('muted', .45); g.lineWidth = 1; g.stroke(); }
      }
      // chain
      const pts = [[cx, cy]];
      const used = [];
      targets.forEach((b, i) => {
        if (deadAt === i) { pts.push([cx + Math.cos(angle(b)) * R * .72, cy + Math.sin(angle(b)) * R * .72]); return; }
        const cands = seatBin.map((x, s) => (x === b && valid(s) ? s : -1)).filter((s) => s >= 0);
        const s = cands[Math.floor(rnd(loop, i, 29) * cands.length)];
        used.push(s); pts.push(seatPos(s));
      });
      const shown = clamp(hop, 0, targets.length);
      g.lineCap = 'round'; g.lineJoin = 'round';
      for (let i = 0; i < Math.ceil(shown); i++) {
        const p = Math.min(1, shown - i), [x0, y0] = pts[i], [x1, y1] = pts[i + 1];
        const dead = deadAt === i;
        const xe = lerp(x0, x1, ease(p)), ye = lerp(y0, y1, ease(p));
        g.strokeStyle = dead ? col('warm', .35) : col('blue', .18); g.lineWidth = 7;
        g.beginPath(); g.moveTo(x0, y0); g.lineTo(xe, ye); g.stroke();
        g.strokeStyle = dead ? col('warm') : col('blue'); g.lineWidth = 2; if (dead) g.setLineDash([4, 4]);
        g.beginPath(); g.moveTo(x0, y0); g.lineTo(xe, ye); g.stroke(); g.setLineDash([]);
        if (p < 1) { g.beginPath(); g.arc(xe, ye, 4.5, 0, TAU); g.fillStyle = dead ? col('warm') : col('blue'); g.fill(); }
        else if (!dead) { g.beginPath(); g.arc(x1, y1, 5.5 * k, 0, TAU); g.strokeStyle = col('blue'); g.lineWidth = 2; g.stroke(); }
        else cross(g, x1, y1, 14 * k, col('warm'), seg(shown - i, 1, 1.4) || 1);
      }
      // centre
      g.beginPath(); g.arc(cx, cy, 15 * k, 0, TAU); g.fillStyle = col('ink'); g.fill();
      f.text('c₀', cx, cy + 1, { size: 12, weight: 600, color: col('bg'), align: 'center', family: 'Spectral', italic: true });
      const finished = t > 1 + targets.length * .85;
      const pEnd = seg(t, 1 + targets.length * .85, 1.6 + targets.length * .85);
      if (finished && !adv) {
        const ring = seg(t, 1 + U * .85, 2.4 + U * .85);
        g.beginPath(); g.arc(cx, cy, R * (1 + ring * .12), 0, TAU); g.strokeStyle = col('green', .7 * (1 - ring)); g.lineWidth = 3; g.stroke();
      }

      // side panel
      const tx = wide ? cx + R + 48 * k : w * .08, ty0 = wide ? h * .2 : cy + R + 30 * k;
      const lh = 19 * k;
      f.text(adv ? 'Prover with at most n_f seats' : 'Honest prover, many votes', tx, ty0, { size: 13.5, weight: 600, color: adv ? col('warm') : col('ink') });
      f.text(adv ? `${binHas.filter(Boolean).length} of ${NB} bins hold a valid seat` : 'every bin holds a valid seat', tx, ty0 + lh, { size: 11.5, color: col('muted'), weight: 400 });
      if (wide) {
        f.text('c₀ = H(start, round, block)', tx, ty0 + lh * 2.6, { size: 11.5, color: col('ink-2'), family: 'JetBrains Mono', weight: 400 });
        f.text('next bin = cᵢ mod nₚ', tx, ty0 + lh * 3.6, { size: 11.5, color: col('ink-2'), family: 'JetBrains Mono', weight: 400 });
        f.text('cᵢ₊₁ = H(cᵢ, seat)', tx, ty0 + lh * 4.6, { size: 11.5, color: col('ink-2'), family: 'JetBrains Mono', weight: 400 });
        // hop list
        for (let i = 0; i < targets.length; i++) {
          if (hop < i + .5) break;
          const dead = deadAt === i, y = ty0 + lh * (6.2 + i);
          f.text(`hop ${i + 1}`, tx, y, { size: 11.5, color: col('muted'), weight: 400 });
          f.text(dead ? `bin ${targets[i]}: empty` : `bin ${targets[i]} → seat ${used[i]}`, tx + 52 * k, y, { size: 11.5, color: dead ? col('warm') : col('ink'), weight: dead ? 600 : 500, family: 'JetBrains Mono' });
        }
      }
      if (pEnd > 0) {
        g.globalAlpha = fade * pEnd;
        const y = wide ? ty0 + lh * (6.6 + Math.max(targets.length, 4)) : ty0 + lh * 2.3;
        if (adv) pill(f, 'chain dead-ends: no certificate', tx, y, { fg: col('warm'), bg: col('paper'), stroke: col('warm'), align: 'left', size: 12, weight: 600 });
        else pill(f, `final filter passes: ${U} hops, certificate found`, tx, y, { fg: col('green'), bg: col('paper'), stroke: col('green'), align: 'left', size: 12, weight: 600 });
        g.globalAlpha = fade;
      }
      g.globalAlpha = 1;
    },
  };

  /* =========================================================================
     Fig. 6: certificate sizes (one series, measured; one-shot animation).
     ========================================================================= */
  const SIZES = [
    ['Every vote of the quorum', '450 votes', 633600],
    ['ALBA lottery', '267 votes', 375940],
    ['ALBA Telescope', '184 votes', 259532],
    ['Telescope, short votes', '184 short votes + anchors', 134044],
  ];
  const sizes = {
    period: 3.4, still: 3.4, loop: false,
    draw(f, g, t) {
      const { w, h } = f, k = f.k;
      const narrow = w < 560;
      const labW = narrow ? 0 : 196 * k, mx = 18 * k;
      const x0 = mx + labW, x1 = w - (narrow ? 70 : 90) * k, max = 700000;
      const X = (v) => lerp(x0, x1, v / max);
      const top = 30 * k, rowH = (h - top - 34 * k) / SIZES.length;
      // grid
      for (let v = 0; v <= max; v += 100000) {
        const x = X(v);
        g.strokeStyle = col('rule', v === 0 ? 1 : .6); g.lineWidth = 1; g.beginPath(); g.moveTo(x, top - 6); g.lineTo(x, h - 28 * k); g.stroke();
        f.text(v === 0 ? '0' : `${v / 1000} KB`, x, h - 14 * k, { size: 10.5, color: col('muted'), align: 'center', weight: 400 });
      }
      // Lemur reference (cited)
      const lx = X(190300);
      g.strokeStyle = col('muted'); g.setLineDash([4, 4]); g.lineWidth = 1.2; g.beginPath(); g.moveTo(lx, top - 14 * k); g.lineTo(lx, h - 28 * k); g.stroke(); g.setLineDash([]);
      f.text('Lemur, lattice, 1,024 signers (cited): 190 KB', lx + 6 * k, top - 14 * k, { size: 10.5, color: col('muted'), weight: 400 });
      SIZES.forEach(([name, sub, v], i) => {
        const p = easeOut(seg(t, .15 + i * .35, 1.25 + i * .35));
        const yc = top + rowH * (i + .5), bh = Math.min(26 * k, rowH * (narrow ? .34 : .5));
        const last = i === SIZES.length - 1;
        const yb = narrow ? yc + 6 * k : yc;
        if (narrow) f.text(`${name} · ${sub}`, x0, yc - bh * .9, { size: 11.5, color: col('ink'), weight: 500 });
        else {
          f.text(name, x0 - 12 * k, yc - 7 * k, { size: 12.5, color: col('ink'), weight: last ? 600 : 500, align: 'right' });
          f.text(sub, x0 - 12 * k, yc + 9 * k, { size: 11, color: col('muted'), weight: 400, align: 'right' });
        }
        const xe = X(v * p);
        roundRect(g, x0 + 1, yb - bh / 2, Math.max(0, xe - x0 - 1), bh, [0, 4, 4, 0]);
        g.fillStyle = last ? col('blue') : mix('muted', 'paper', .45); g.fill();
        if (p > .02) f.text(`${Math.round(v * p / 1000)} KB`, xe + 8 * k, yb + 1, { size: 12.5, weight: 600, color: col('ink') });
        if (last && p >= 1) {
          const q = seg(t, 2.6, 3.2);
          g.globalAlpha = q;
          f.text('−79% vs every vote', xe + 62 * k, yb + 1, { size: 11.5, color: col('blue'), weight: 600 });
          g.globalAlpha = 1;
        }
      });
    },
  };

  /* =========================================================================
     Fig. 7: finality under a split (interactive).
     ========================================================================= */
  const fin = {
    period: 1e9, start: 0, still: 6, a: .3,
    draw(f, g, t) {
      const { w, h } = f, k = f.k, a = fin.a;
      const sA = 4 / 9 * (1 - a) + a, sB = 5 / 9 * (1 - a) + a, two = 2 / 3;
      const finA = sA > two, finB = sB > two, viol = finA && finB;
      const narrow = w < 560;
      const mx = 18 * k, yA = h * .2, yB = h * .5, yMid = (yA + yB) / 2;
      const chainR = narrow ? w * .64 : w * .62;
      const bs = Math.min(22 * k, w / 26);
      // common prefix and fork
      const pre = 3, nb = 5, x = (i) => mx + bs + i * (bs * 1.75);
      for (let i = 0; i < pre; i++) {
        roundRect(g, x(i) - bs / 2, yMid - bs / 2, bs, bs, 3); g.fillStyle = col('ink', .82); g.fill();
        if (i) { g.strokeStyle = col('ink', .4); g.beginPath(); g.moveTo(x(i - 1) + bs / 2, yMid); g.lineTo(x(i) - bs / 2, yMid); g.stroke(); }
      }
      f.text('finalized before the split', x(0) - bs / 2, yMid + bs + 4 * k, { size: 10.5, color: col('muted'), weight: 400, base: 'top' });
      const grow = (t * .55) % (nb + 2);
      const branches = [[yA, finA, 'A', '4 honest pools', sA], [yB, finB, 'B', '5 honest pools', sB]];
      const tips = [];
      branches.forEach(([y, done, name, sub, s], bi) => {
        let prev = [x(pre - 1) + bs / 2, yMid];
        const shownN = Math.min(nb, Math.floor(grow) + 1);
        for (let i = 0; i < nb; i++) {
          const bx = lerp(x(pre), chainR - bs, i / (nb - 1));
          if (i >= shownN) break;
          const appear = i === shownN - 1 ? easeOut(clamp(grow - Math.floor(grow))) : 1;
          g.strokeStyle = col('ink', .35 * appear); g.lineWidth = 1.2; g.beginPath(); g.moveTo(prev[0], prev[1]); g.lineTo(bx - bs / 2, y); g.stroke();
          prev = [bx + bs / 2, y];
          const finalized = done && i < Math.max(0, shownN - 2);
          g.globalAlpha = appear;
          roundRect(g, bx - bs / 2, y - bs / 2, bs, bs, 3);
          g.fillStyle = finalized ? (viol ? col('warm') : col('blue')) : col('paper'); g.fill();
          g.strokeStyle = finalized ? (viol ? col('warm') : col('blue')) : col('ink', .5); g.lineWidth = 1.2; g.stroke();
          g.globalAlpha = 1;
        }
        tips.push([lerp(x(pre), chainR - bs, Math.max(0, shownN - 3) / (nb - 1)), y]);
        f.text(`Branch ${name}`, chainR + 6 * k, y - 7 * k, { size: 12.5, weight: 600, color: col('ink') });
        f.text(done ? 'finalizing' : 'stalled', chainR + 6 * k, y + 9 * k, { size: 11, weight: 600, color: done ? (viol ? col('warm') : col('blue')) : col('muted') });
      });
      // voters
      const vx = narrow ? w - 26 * k : w - 40 * k;
      const groups = [[4, yA, 'blue'], [5, yB, 'blue']];
      const voters = [];
      groups.forEach(([n, y, c], gi) => { for (let i = 0; i < n; i++) voters.push({ x: vx - (i % 2) * 12 * k, y: y - (n - 1) * 5 * k + i * 10 * k, gi }); });
      const adv = { x: vx - 6 * k, y: yMid, r: (4 + a * 18) * k };
      for (const v of voters) { g.beginPath(); g.arc(v.x, v.y, 3.6 * k, 0, TAU); g.fillStyle = col('ink', .7); g.fill(); }
      if (a > 0) { g.beginPath(); g.arc(adv.x, adv.y, adv.r, 0, TAU); g.fillStyle = col('warm'); g.fill(); }
      // vote particles: from each honest group to its own branch, from the adversary to both
      const flights = [];
      voters.forEach((v, i) => flights.push([v.x, v.y, tips[v.gi], 'ink', i]));
      if (a > 0) for (let i = 0; i < 6; i++) flights.push([adv.x, adv.y, tips[i % 2], 'warm', 20 + i]);
      for (const [sx, sy, [tx, ty], c, id] of flights) {
        const p = ((t * .45 + rnd(id, 9)) % 1);
        const q = ease(p), cxp = (sx + tx) / 2, cyp = Math.min(sy, ty) - 30 * k;
        const px = (1 - q) * (1 - q) * sx + 2 * (1 - q) * q * cxp + q * q * tx, py = (1 - q) * (1 - q) * sy + 2 * (1 - q) * q * cyp + q * q * ty;
        g.beginPath(); g.arc(px, py, 2.4 * k, 0, TAU); g.fillStyle = c === 'warm' ? col('warm', .9) : col('blue', .75 * (1 - p * .4)); g.fill();
      }
      // meters
      const my0 = h * .7, mw = w - mx * 2 - (narrow ? 0 : 170 * k), mh = 10 * k;
      branches.forEach(([, done, name, , s], i) => {
        const y = my0 + i * 26 * k;
        f.text(`Support for ${name}`, mx, y, { size: 11.5, color: col('ink-2'), weight: 500 });
        const x0 = mx + 104 * k, ww = mw - 104 * k;
        roundRect(g, x0, y - mh / 2, ww, mh, mh / 2); g.fillStyle = col('rule', .7); g.fill();
        roundRect(g, x0, y - mh / 2, ww * s, mh, mh / 2); g.fillStyle = done ? (viol ? col('warm') : col('blue')) : col('muted', .7); g.fill();
        g.strokeStyle = col('ink'); g.lineWidth = 1.6; g.beginPath(); g.moveTo(x0 + ww * two, y - mh); g.lineTo(x0 + ww * two, y + mh); g.stroke();
        f.text(`${Math.round(s * 100)}%`, x0 + ww * s + 6 * k, y + 1, { size: 11, color: col('ink'), weight: 600 });
        if (i === 0) f.text('2/3', x0 + ww * two, y - mh - 8 * k, { size: 10.5, color: col('ink'), weight: 600, align: 'center' });
      });
      // verdict
      const vy = h * .93;
      let msg, c;
      if (viol) { msg = 'Both branches pass 2/3: conflicting finality. Safety violated (measured at 41% and 45%).'; c = 'warm'; }
      else if (finB) { msg = 'Only branch B passes 2/3. Safety holds; branch A stalls (measured at 30% to 39%).'; c = 'blue'; }
      else { msg = 'Neither branch passes 2/3. Finality waits; no safety risk.'; c = 'muted'; }
      if (narrow) msg = viol ? 'Conflicting finality: safety violated' : finB ? 'Safety holds; branch A stalls' : 'Neither branch finalizes';
      g.fillStyle = col(c); g.beginPath(); g.arc(mx + 5 * k, vy, 5 * k, 0, TAU); g.fill();
      f.text(msg, mx + 16 * k, vy + 1, { size: 12.5, color: col('ink'), weight: 600 });
    },
  };

  /* =========================================================================
     Lookahead-aware withholding (section 8.3). Top: one epoch's slots. Once the nonce is fixed the
     adversary knows its own slots, plans one segment, withholds inside it and releases at its end.
     Bottom: measured chain share over three seeds per stake (bench/results/lam-withholding.md),
     drawn in once.
     ========================================================================= */
  const LAM_RUNS = [ // stake %, LAM share per seed, private-chain share per seed
    [5, [6.5, 4.3, 4.7], [0, 0, 0]],
    [20, [22.0, 19.3, 25.2], [0, 0, 0]],
    [30, [31.0, 34.0, 31.5], [0, 0, 18.5]],
  ];
  // One epoch, 28 slots: h = honest leader, a = adversary leader, . = empty.
  const STRIP = 'h.a.h.h..a.hahaa.h.a.h..h.a.';
  const SEG = [9, 15];
  const lam = {
    period: 10, still: 8.4,
    draw(f, g, t) {
      const { w, h } = f, k = f.k;
      const narrow = w < 560;
      const mx = 18 * k, N = STRIP.length;
      const x0 = mx + (narrow ? 0 : 92 * k), x1 = w - mx - 44 * k; // clear of the pause button
      const cw = (x1 - x0) / N, bs = Math.min(cw * .74, 18 * k);
      const X = (i) => x0 + cw * (i + .5);
      const ySlots = 30 * k, yChain = ySlots + 34 * k, yHeld = yChain + 30 * k;
      const tS = 1.7, tE = 7.4, cur = clamp((t - tS) / (tE - tS)) * N;
      const tRel = tS + (SEG[1] + 1) / N * (tE - tS), rel = easeOut(seg(t, tRel, tRel + .7));
      const known = seg(t, .2, 1), plan = seg(t, .9, 1.5);
      // row labels
      if (!narrow) {
        f.text('slots', x0 - 12 * k, ySlots, { size: 11, color: col('muted'), weight: 500, align: 'right' });
        f.text('chain', x0 - 12 * k, yChain, { size: 11, color: col('muted'), weight: 500, align: 'right' });
        f.text('withheld', x0 - 12 * k, yHeld, { size: 11, color: col('muted'), weight: 500, align: 'right' });
      }
      // planned segment band
      if (plan > 0) {
        const sx = X(SEG[0]) - cw / 2, ex = X(SEG[1]) + cw / 2;
        g.globalAlpha = plan;
        roundRect(g, sx, ySlots - 14 * k, (ex - sx), yHeld - ySlots + 28 * k, 6); g.fillStyle = col('warm-soft', .55); g.fill();
        g.strokeStyle = col('warm', .5); g.setLineDash([4, 3]); g.lineWidth = 1; g.stroke(); g.setLineDash([]);
        g.globalAlpha = 1;
      }
      // slot cells
      for (let i = 0; i < N; i++) {
        const c = STRIP[i], x = X(i), past = i < cur;
        roundRect(g, x - cw * .42, ySlots - 7 * k, cw * .84, 14 * k, 3);
        g.fillStyle = past ? col('rule', .9) : col('paper'); g.fill();
        g.strokeStyle = col('rule'); g.lineWidth = 1; g.stroke();
        if (c === 'a' && known > 0) {
          g.globalAlpha = known; g.beginPath(); g.arc(x, ySlots, 4.2 * k, 0, TAU);
          g.fillStyle = col('warm'); g.fill(); g.globalAlpha = 1;
        } else if (c === 'h' && past) {
          g.beginPath(); g.arc(x, ySlots, 3.4 * k, 0, TAU); g.fillStyle = col('blue'); g.fill();
        }
      }
      // cursor
      if (t > tS && t < tE + .3) {
        const cx = x0 + clamp(cur / N) * (x1 - x0);
        g.strokeStyle = col('ink', .55); g.lineWidth = 1.2; g.beginPath(); g.moveTo(cx, ySlots - 14 * k); g.lineTo(cx, yHeld + 14 * k); g.stroke();
      }
      // blocks
      const inSeg = (i) => i >= SEG[0] && i <= SEG[1];
      const onChain = [];
      for (let i = 0; i < N; i++) {
        const c = STRIP[i];
        if (c === '.' || i >= cur) continue;
        const appear = easeOut(clamp(cur - i));
        let x = X(i), y = yChain, alpha = appear, held = false, gone = 0;
        if (c === 'a' && inSeg(i)) { held = rel < 1; y = lerp(yHeld, yChain, rel); }
        if (c === 'h' && inSeg(i)) gone = rel;
        g.globalAlpha = alpha * (1 - gone * .72);
        roundRect(g, x - bs / 2, y - bs / 2, bs, bs, 3);
        if (c === 'a') {
          g.fillStyle = held && rel === 0 ? col('paper') : col('warm'); g.fill();
          g.strokeStyle = col('warm'); g.lineWidth = 1.4; if (held && rel === 0) g.setLineDash([3, 2]); g.stroke(); g.setLineDash([]);
        } else { g.fillStyle = col('blue'); g.fill(); }
        g.globalAlpha = 1;
        if (gone > 0) cross(g, x, y, bs * .9, col('ink', .8), gone);
        if (!(c === 'h' && inSeg(i) && rel >= 1) && !(c === 'a' && inSeg(i) && rel < 1)) onChain.push([x, y]);
      }
      // chain links (after the release, the honest blocks of the segment are off the chain)
      g.strokeStyle = col('ink', .32); g.lineWidth = 1.2;
      for (let j = 1; j < onChain.length; j++) {
        g.beginPath(); g.moveTo(onChain[j - 1][0] + bs / 2, yChain); g.lineTo(onChain[j][0] - bs / 2, yChain); g.stroke();
      }
      // captions for the strip
      const capY = yHeld + 26 * k;
      let cap = 'Once the epoch nonce is fixed, the adversary knows its own leader slots (red), and nobody else’s.';
      if (t > 1.5) cap = 'It plans a segment where its own slots outnumber the honest blocks it expects.';
      if (cur > SEG[0]) cap = 'Inside the segment it withholds; honest pools keep publishing.';
      if (rel > 0) cap = 'At the segment’s end it releases: the longer branch displaces 2 honest blocks.';
      if (narrow) cap = rel > 0 ? 'Released: 2 honest blocks displaced' : cur > SEG[0] ? 'Withholding inside the planned segment' : 'Own leader slots known in advance';
      f.text(cap, narrow ? mx : x0, capY, { size: 12, color: col('ink-2'), weight: 500 });

      // ---------- measured chart (drawn in once, by absolute time) ----------
      const T = f.t;
      const cTop = capY + 30 * k, cBot = h - 26 * k;
      const cx0 = mx + 34 * k, cx1 = w - mx - (narrow ? 8 : 150) * k;
      const XS = (s) => lerp(cx0, cx1, s / 35), YS = (v) => lerp(cBot, cTop, v / 40);
      for (let v = 0; v <= 40; v += 10) {
        g.strokeStyle = col('rule', v ? .6 : 1); g.lineWidth = 1; g.beginPath(); g.moveTo(cx0, YS(v)); g.lineTo(cx1, YS(v)); g.stroke();
        f.text(`${v}%`, cx0 - 6 * k, YS(v), { size: 10, color: col('muted'), weight: 400, align: 'right' });
      }
      for (const [s] of LAM_RUNS) f.text(`${s}% stake`, XS(s), cBot + 13 * k, { size: 10.5, color: col('muted'), weight: 500, align: 'center' });
      // fair share line
      const fl = easeOut(seg(T, .3, 1.3));
      g.strokeStyle = col('ink', .55); g.lineWidth = 1.2; g.setLineDash([5, 4]);
      g.beginPath(); g.moveTo(XS(0), YS(0)); g.lineTo(XS(35 * fl), YS(35 * fl)); g.stroke(); g.setLineDash([]);
      if (fl > .9) f.text('share = stake', XS(35) - 4 * k, YS(35) - 10 * k, { size: 10.5, color: col('ink-2'), weight: 500, align: 'right' });
      LAM_RUNS.forEach(([s, lamV, pcV], gi) => {
        const p = easeOut(seg(T, 1 + gi * .45, 1.7 + gi * .45));
        if (p <= 0) return;
        const lo = Math.min(...lamV), hi = Math.max(...lamV), dx = 9 * k;
        g.globalAlpha = p;
        g.strokeStyle = col('warm', .45); g.lineWidth = 6 * k; g.lineCap = 'round';
        g.beginPath(); g.moveTo(XS(s) - dx, YS(lo)); g.lineTo(XS(s) - dx, YS(hi)); g.stroke(); g.lineCap = 'butt';
        lamV.forEach((v) => { g.beginPath(); g.arc(XS(s) - dx, YS(v * p), 4 * k, 0, TAU); g.fillStyle = col('warm'); g.fill(); });
        pcV.forEach((v, j) => { g.beginPath(); g.arc(XS(s) + dx + (v ? 0 : (j - 1) * 3 * k), YS(v * p), 3.4 * k, 0, TAU); g.fillStyle = col('paper'); g.fill(); g.strokeStyle = col('muted'); g.lineWidth = 1.4; g.stroke(); });
        g.globalAlpha = 1;
      });
      // legend and verdict
      const lq = seg(T, 2.4, 3);
      if (lq > 0) {
        g.globalAlpha = lq;
        const lx = narrow ? cx0 + 6 * k : cx1 + 18 * k, ly = narrow ? cTop + 4 * k : cTop + 8 * k;
        g.beginPath(); g.arc(lx + 4 * k, ly, 4 * k, 0, TAU); g.fillStyle = col('warm'); g.fill();
        f.text('lookahead-aware', lx + 14 * k, ly, { size: 11, color: col('ink'), weight: 600 });
        g.beginPath(); g.arc(lx + 4 * k, ly + 18 * k, 3.4 * k, 0, TAU); g.strokeStyle = col('muted'); g.lineWidth = 1.4; g.stroke();
        f.text('private chain', lx + 14 * k, ly + 18 * k, { size: 11, color: col('ink'), weight: 500 });
        if (!narrow) {
          f.text('+1 to +4 points', lx, ly + 50 * k, { size: 12, color: col('warm'), weight: 600 });
          f.text('above stake at 30%', lx, ly + 66 * k, { size: 11, color: col('ink-2'), weight: 400 });
          check(g, lx + 6 * k, ly + 98 * k, 12 * k, col('blue'));
          f.text('common prefix', lx + 18 * k, ly + 94 * k, { size: 11, color: col('ink'), weight: 600 });
          f.text('held in 18 of 18', lx + 18 * k, ly + 109 * k, { size: 11, color: col('ink-2'), weight: 400 });
        }
        g.globalAlpha = 1;
      }
    },
  };

  /* =========================================================================
     Layer 2: how a false batch falls (an illustration, not measured data).
     ========================================================================= */
  const rollup = {
    period: 19, still: 15.2,
    draw(f, g, t) {
      const { w, h } = f, k = f.k, narrow = w < 560;
      const say = (str, x, y, o) => f.text(str, x, y, { ...o, size: o.size * (narrow ? 1.34 : 1) });
      const fade = 1 - seg(t, 18.2, 19), mx = 18 * k;
      g.globalAlpha = fade;
      const yTop = h * .27, bandY = h * .47, bandH = h * .35, yB = bandY + bandH * .5;
      const wx = mx + 20 * k, sx = w * .4, ox = w - mx - 34 * k;
      const X = [w * .16, w * .4, w * .64], bw = Math.min(92 * k, w * .2), bh = 50 * k;
      const T = { b1: 3, b2: 5, see: 6.8, note: 8.2, wait: 9.4, proof: 11.6, run: 12.6, fall: 14, split: 14.4, fin: 16 };
      // Cardano band
      roundRect(g, mx, bandY, w - 2 * mx, bandH, 8 * k); g.fillStyle = col('blue', .07); g.fill(); g.strokeStyle = col('blue', .35); g.lineWidth = 1; g.stroke();
      say('Contract on Cardano', mx + 12 * k, bandY + 15 * k, { size: 12, weight: 600, color: col('blue') });
      const steps = [[0, 'Wallets send payments to the sequencer. No fee.', 'Wallets send payments'], [T.b1, 'It posts batches of up to 820 to Cardano, with a bond behind them.', 'It posts batches to Cardano'], [T.see, 'A watcher recomputes batch 42 and finds a balance that is not there.', 'A watcher finds a false balance'], [T.note, 'It posts a notice, which says that it has something but not what.', 'It posts a sealed notice'], [T.wait + .3, 'The notice has to be an hour old to earn the reward.', 'The notice ages for an hour'], [T.proof, 'The proof lands. The contract runs that one step again.', 'The contract checks one step'], [T.fall, 'Batch 42 is reverted, and the bond is split.', 'The batch falls, the bond splits'], [T.fin, 'Batch 41 was honest. Its window passes and it is final.', 'Batch 41 becomes final']];
      say(steps.filter((q) => t >= q[0]).pop()[narrow ? 2 : 1], mx, 27, { size: 14, weight: 600, color: col('ink') });
      // wallets
      const Wn = 6, wy = (i) => yTop + (i - (Wn - 1) / 2) * 15 * k;
      for (let i = 0; i < Wn; i++) { g.beginPath(); g.arc(wx + (i % 2) * 16 * k, wy(i), 4.5 * k, 0, TAU); g.fillStyle = col('ink', .75); g.fill(); }
      say('wallets', wx + 8 * k, yTop + 58 * k, { size: 11.5, color: col('muted'), align: 'center', weight: 400 });
      // sequencer
      roundRect(g, sx - 48 * k, yTop - 21 * k, 96 * k, 42 * k, 5 * k); g.fillStyle = col('paper'); g.fill(); g.strokeStyle = col('ink', .6); g.lineWidth = 1.3; g.stroke();
      say('sequencer', sx, yTop + 1, { size: 12.5, weight: 600, align: 'center' });
      // payments in flight
      if (t < 5.4) for (let i = 0; i < 12; i++) {
        const p = (t * .62 + rnd(i, 3)) % 1, a = i % Wn, x0 = wx + (a % 2) * 16 * k + 6 * k, x1 = sx - 50 * k;
        g.beginPath(); g.arc(lerp(x0, x1, p), lerp(wy(a), yTop, ease(p)), 2.6 * k, 0, TAU); g.fillStyle = col('blue', .85 * Math.sin(p * Math.PI)); g.fill();
      }
      // watcher: an eye
      const lit = t > T.see;
      g.beginPath(); g.ellipse(ox, yTop, 23 * k, 13 * k, 0, 0, TAU); g.fillStyle = col('paper'); g.fill(); g.strokeStyle = lit ? col('blue') : col('ink', .6); g.lineWidth = lit ? 2 : 1.3; g.stroke();
      g.beginPath(); g.arc(ox - (lit ? 5 * k : 0), yTop + (lit ? 3 * k : 0), 6 * k, 0, TAU); g.fillStyle = lit ? col('blue') : col('ink', .7); g.fill();
      say('watcher', ox, yTop + 28 * k, { size: 11.5, color: col('muted'), align: 'center', weight: 400 });
      // batches
      const batch = (i, label, t0, bad) => {
        const p = t0 < 0 ? 1 : ease(seg(t, t0, t0 + 1.1)); if (p <= 0) return;
        const x = lerp(sx, X[i], p), y = lerp(yTop + 24 * k, yB, p), s = lerp(.35, 1, p);
        const fell = bad ? seg(t, T.fall, T.fall + .7) : 0, final = i === 0 || (i === 1 && t > T.fin);
        const seen = bad && t > T.see + .7;
        g.save(); g.translate(x, y); g.scale(s, s); g.globalAlpha = fade * (1 - fell * .5);
        roundRect(g, -bw / 2, -bh / 2, bw, bh, 5 * k);
        g.fillStyle = final ? col('blue') : seen ? col('warm-soft') : col('paper'); g.fill();
        g.strokeStyle = seen ? col('warm') : col('blue'); g.lineWidth = 1.5; if (fell) g.setLineDash([4, 3]); g.stroke(); g.setLineDash([]);
        say(label, 0, -7 * k, { size: 12.5, weight: 600, align: 'center', color: final ? col('bg') : seen ? col('warm') : col('ink') });
        say(final ? 'final' : seen ? 'false' : 'waiting', 0, 10 * k, { size: 11.5, weight: 400, align: 'center', color: final ? col('bg') : seen ? col('warm') : col('muted') });
        g.restore();
        if (fell > 0) { cross(g, x + bw / 2, y - bh / 2, 15 * k, col('warm'), fell); if (t > T.fall + .9) say('reverted', x, y + bh / 2 + 14 * k, { size: 12, weight: 600, align: 'center', color: col('warm') }); }
        g.globalAlpha = fade;
      };
      g.strokeStyle = col('ink', .3); g.lineWidth = 1.2; g.beginPath(); g.moveTo(X[0], yB); g.lineTo(t > T.b2 + 1 && t < T.fall ? X[2] : t > T.b1 + 1 ? X[1] : X[0], yB); g.stroke();
      batch(0, narrow ? '40' : 'batch 40', -1); batch(1, narrow ? '41' : 'batch 41', T.b1); batch(2, narrow ? '42' : 'batch 42', T.b2, true);
      // watcher looks
      if (t > T.see && t < T.proof) {
        const p = easeOut(seg(t, T.see, T.see + .6));
        g.strokeStyle = col('blue', .55); g.lineWidth = 1.3; g.setLineDash([3, 4]); g.beginPath(); g.moveTo(ox - 12 * k, yTop + 14 * k); g.lineTo(lerp(ox - 12 * k, X[2] + bw * .3, p), lerp(yTop + 14 * k, yB - bh / 2, p)); g.stroke(); g.setLineDash([]);
      }
      // notice token and its hour
      const nx = ox - 2 * k, pn = ease(seg(t, T.note, T.note + .9));
      if (pn > 0) {
        const ny = lerp(yTop + 14 * k, yB, pn), r = 15 * k;
        g.beginPath(); g.arc(nx, ny, r, 0, TAU); g.fillStyle = col('paper'); g.fill(); g.strokeStyle = col('blue', .35); g.lineWidth = 3; g.stroke();
        const hr = seg(t, T.wait, T.proof - .2);
        g.beginPath(); g.arc(nx, ny, r, -TAU / 4, -TAU / 4 + TAU * hr); g.strokeStyle = col('blue'); g.lineWidth = 3; g.stroke();
        if (hr >= 1) check(g, nx, ny, 12 * k, col('blue')); else { g.strokeStyle = col('blue'); g.lineWidth = 1.6; g.beginPath(); g.moveTo(nx, ny); g.lineTo(nx + Math.sin(TAU * hr) * r * .6, ny - Math.cos(TAU * hr) * r * .6); g.stroke(); }
        if (pn >= 1) say('notice', nx, ny + 26 * k, { size: 11.5, align: 'center', color: col('blue'), weight: 600 });
      }
      // proof and the step run again
      const pp = ease(seg(t, T.proof, T.proof + .9));
      if (pp > 0 && t < T.fall + 1) arrow(g, ox - 14 * k, yTop + 15 * k, lerp(ox - 14 * k, X[2] + bw * .28, pp), lerp(yTop + 15 * k, yB - bh / 2 - 3 * k, pp), 8 * k, col('blue'), 2.2);
      if (t > T.run && t < T.fall + .9) for (let i = 0; i < 6; i++) {
        const q = seg(t, T.run + i * .18, T.run + i * .18 + .2); if (!q) continue;
        const x = X[2] + (i - 2.5) * 14 * k, y = yB + bh / 2 + 13 * k;
        i === 5 ? cross(g, x, y, 9 * k, col('warm'), q) : check(g, x, y, 10 * k, col('green'), q);
      }
      // the bond, in two halves
      const by = h * .91, sp = ease(seg(t, T.split, T.split + 1.2)), bwid = Math.min(150 * k, w * .3), cxB = w * .5;
      const halves = [[-1, 'kept in the contract', 'muted'], [1, 'to the watcher', 'green']];
      if (t > T.b1) {
        g.globalAlpha = fade * seg(t, T.b1, T.b1 + .5);
        if (!sp) { roundRect(g, cxB - bwid / 2, by - 11 * k, bwid, 22 * k, 4 * k); g.fillStyle = col('ink', .82); g.fill(); }
        else halves.forEach(([d, lab, c]) => {
          const x = cxB + d * (bwid / 4 + sp * w * .06), hw = bwid / 2;
          roundRect(g, x - hw / 2, by - 11 * k, hw, 22 * k, 4 * k);
          g.fillStyle = col(c); g.fill();
          if (sp > .4) { say('50 ada', x, by + 1, { size: 12, weight: 600, align: 'center', color: col('bg') }); say(lab, x + d * (hw / 2 + 8 * k), by + 1, { size: 11.5, align: d < 0 ? 'right' : 'left', color: col('ink-2') }); }
        });
        if (!sp) say('bond: 100 ada', cxB, by + 1, { size: 12, weight: 600, align: 'center', color: col('bg') });
        g.globalAlpha = fade;
      }
      g.globalAlpha = 1;
    },
  };

  /* =========================================================================
     Layer 2: transfers in one Cardano transaction. One dot per transfer.
     ========================================================================= */
  const CAP = [
    ['4', 'about 4', 'signatures posted', 4, 'muted'],
    ['280', '280', 'first version', 280, 'ink-2'],
    ['820', '820', 'this draft', 820, 'blue'],
  ];
  const capacity = {
    period: 3.6, still: 3.6, loop: false,
    draw(f, g, t) {
      const { w, h } = f, k = f.k, narrow = w < 560, C = 29, mx = 18 * k, gap = narrow ? 12 * k : 26 * k;
      const say = (str, x, y, o) => f.text(str, x, y, { ...o, size: o.size * (narrow ? 1.34 : 1) });
      const S = Math.min((w - 2 * mx - 2 * gap) / 3, h - 96 * k), x0 = (w - 3 * S - 2 * gap) / 2, y0 = 66 * k, c = (S - 6) / C;
      CAP.forEach(([, big, sub, n, colr], pi) => {
        const x = x0 + pi * (S + gap);
        say(big, x, 26 * k, { size: 30, weight: 400, family: 'Spectral', color: colr === 'blue' ? col('blue') : col('ink') });
        say(sub, x, 51 * k, { size: 12, weight: 400, color: col('muted') });
        g.fillStyle = col('paper'); g.strokeStyle = colr === 'blue' ? col('blue') : col('ink', .4); g.lineWidth = colr === 'blue' ? 1.6 : 1;
        roundRect(g, x, y0, S, S, 3); g.fill(); g.stroke();
        const shown = Math.round(n * easeOut(seg(t, .2 + pi * .5, 1.4 + pi * .9)));
        g.fillStyle = col(colr);
        for (let i = 0; i < shown; i++) { g.beginPath(); g.arc(x + 3 + c * (i % C + .5), y0 + S - 3 - c * (Math.floor(i / C) + .5), c * .34, 0, TAU); g.fill(); }
      });
      say('one square = one Cardano transaction', x0, y0 + S + 16 * k, { size: 11.5, weight: 400, color: col('muted') });
    },
  };

  /* =========================================================================
     Layer 2: the round trip to Midnight (amounts from the test network run).
     ========================================================================= */
  const bridge = {
    period: 16, still: 13,
    draw(f, g, t) {
      const { w, h } = f, k = f.k, narrow = w < 560, mx = 14 * k, gap = narrow ? 56 * k : 74 * k;
      const say = (str, x, y, o) => f.text(str, x, y, { ...o, size: o.size * (narrow ? 1.34 : 1) });
      const fade = 1 - seg(t, 15.2, 16), cw = (w - 2 * mx - 2 * gap) / 3, y0 = 54, ch = h - y0 - 16 * k;
      const cx = (i) => mx + i * (cw + gap) + cw / 2, yTok = y0 + ch * .5;
      const names = [['Cardano', 'Preprod'], ['Layer 2', ''], ['Midnight', 'Preview']];
      g.globalAlpha = fade;
      names.forEach(([n, sub], i) => {
        const x = cx(i) - cw / 2;
        roundRect(g, x, y0, cw, ch, 8 * k);
        g.fillStyle = i === 2 ? '#17142e' : i === 0 ? col('blue', .1) : col('paper'); g.fill();
        g.strokeStyle = i === 2 ? col('violet', .7) : col('blue', i ? .8 : .4); g.lineWidth = 1.2; g.stroke();
        say(n, cx(i), y0 + 19 * k, { size: 14, weight: 600, align: 'center', color: i === 2 ? '#fff' : col('ink') });
        if (sub) say(narrow ? sub : `${sub} testnet`, cx(i), y0 + 36 * k, { size: 11.5, weight: 400, align: 'center', color: i === 2 ? 'rgba(255,255,255,.75)' : col('muted') });
      });
      // the ada that never leaves until the end
      const out = ease(seg(t, 11, 12.4)), vy = y0 + ch * .8, vw = Math.min(cw * .84, 118 * k);
      roundRect(g, cx(0) - vw / 2, vy - 16 * k, vw, 32 * k, 4 * k); g.fillStyle = col('blue'); g.fill();
      say(out >= 1 ? '1 ada locked' : '5 ada locked', cx(0), vy + 1, { size: narrow ? 11.5 : 13, weight: 600, align: 'center', color: col('bg') });
      // attestors, between the layer 2 and Midnight
      const ax = (cx(1) + cx(2)) / 2, ys = [-1, 0, 1].map((d) => yTok + d * 30 * k);
      const sign1 = seg(t, 2, 3), sign2 = seg(t, 7, 8), on = (t > 2 && t < 5) || (t > 7 && t < 10);
      ys.forEach((y, i) => {
        const yes = on && i < 2 && (t < 5 ? sign1 : sign2) > i * .45;
        g.beginPath(); g.arc(ax, y, 9 * k, 0, TAU); g.fillStyle = yes ? col('green') : col('paper'); g.fill(); g.strokeStyle = yes ? col('green') : col('ink', .55); g.lineWidth = 1.4; g.stroke();
        if (yes) check(g, ax, y, 9 * k, col('bg'));
      });
      say(narrow ? '2 of 3' : 'attestors', ax, ys[2] + 23 * k, { size: 11.5, align: 'center', color: col('ink-2'), weight: 600 });
      if (!narrow) say('2 of 3 agree', ax, ys[2] + 38 * k, { size: 11, align: 'center', color: col('muted'), weight: 400 });
      // tokens
      const coin = (x, y, n, a = 1) => { if (a <= 0) return; g.globalAlpha = fade * a; g.beginPath(); g.arc(x, y, 17 * k, 0, TAU); g.fillStyle = col('warm'); g.fill(); g.strokeStyle = col('bg'); g.lineWidth = 2; g.stroke(); say(String(n), x, y + 1, { size: 15, weight: 600, align: 'center', color: col('bg') }); g.globalAlpha = fade; };
      const hop = (p, a, b, lift) => [lerp(a, b, p), yTok - Math.sin(p * Math.PI) * lift];
      if (t < 6) { const p = ease(seg(t, 3, 4.6)); coin(...hop(p, cx(1), cx(2), 74 * k), 5, seg(t, .3, .8)); }
      else {
        const p = ease(seg(t, 8, 9.6)), split = ease(seg(t, 6, 6.6));
        coin(cx(2), yTok + split * 42 * k, 1);
        if (t < 11) coin(...hop(p, cx(2), cx(1), 74 * k), 4);
        else coin(...hop(out, cx(1), cx(0), 34 * k), 4);
      }
      // what is happening
      const steps = [[0, 'An account sends 5 ada to Midnight. The ada stays locked on Cardano.', '5 ada set off for Midnight'], [2, 'Two of three attestors state the withdrawal to Midnight.', 'Two attestors confirm it'], [4.6, 'A wallet with no NIGHT and no DUST receives 5. The operator pays the fee.', 'An empty wallet receives 5'], [6, 'The wallet gives 4 back.', 'It gives 4 back'], [7, 'Two attestors sign the return, with hash-based keys.', 'Two attestors sign the return'], [9.6, 'The return opens a new layer 2 account.', 'It opens a new account'], [11, 'That account withdraws 4 ada to Cardano.', '4 ada are paid out on Cardano']];
      const st = steps.filter((s) => t >= s[0]).pop();
      say(narrow ? st[2] : st[1], mx, 27, { size: 14, color: col('ink'), weight: 600 });
      g.globalAlpha = 1;
    },
  };

  /* ---------- mount ---------- */
  const SPECS = { ivrf, kes, migration, telescope, sizes, finality: fin, lam, rollup, capacity, bridge };
  const heroCv = document.getElementById('hero');
  if (heroCv) new Fig(heroCv, hero, null);
  document.querySelectorAll('.fig').forEach((el) => {
    const spec = SPECS[el.dataset.fig];
    if (spec) new Fig(el.querySelector('canvas'), spec, el.querySelector('.fig-play'));
  });
  const advIn = document.getElementById('adv'), advOut = document.getElementById('adv-out');
  if (advIn) {
    const finFig = figs.find((f) => f.spec === fin);
    const upd = () => { fin.a = advIn.value / 100; advOut.textContent = `${advIn.value}%`; finFig?.paint(); };
    advIn.addEventListener('input', upd); upd();
  }
  if (/[?&]debug\b/.test(location.search)) window.__tess = { figs, fin };
  // Fonts change text metrics: repaint once they are in.
  document.fonts?.ready.then(() => figs.forEach((f) => f.paint()));
  // Printing: show every figure's still frame.
  addEventListener('beforeprint', () => figs.forEach((f) => { f.t = f.spec.still ?? f.t; f.paint(); }));

  /* ---------- reading aids ---------- */
  const bar = document.querySelector('.progress span');
  const paper = document.getElementById('paper');
  const secLabel = document.querySelector('.bar-sec');
  const tocLinks = [...document.querySelectorAll('.toc a')];
  const heads = [...document.querySelectorAll('.paper h2[id], .paper h3[id]')];
  let ticking = false;
  function onScroll() {
    if (ticking || !paper) return; ticking = true;
    requestAnimationFrame(() => {
      ticking = false;
      const r = paper.getBoundingClientRect(), vh = innerHeight;
      const p = clamp((-r.top + vh * .2) / (r.height - vh * .6));
      if (bar) bar.style.transform = `scaleX(${p})`;
      let cur = null;
      for (const hd of heads) { if (hd.getBoundingClientRect().top < 120) cur = hd; else break; }
      tocLinks.forEach((a) => a.classList.remove('on'));
      document.querySelectorAll('.toc li.open').forEach((li) => li.classList.remove('open'));
      if (cur) {
        const a = tocLinks.find((x) => x.getAttribute('href') === '#' + cur.id);
        if (a) {
          a.classList.add('on');
          let li = a.closest('li'); while (li) { li.classList.add('open'); li = li.parentElement.closest('li'); }
          const top = a.closest('.toc nav > ol > li')?.querySelector(':scope > a'); top?.classList.add('on');
        }
        if (secLabel) { const h2 = cur.tagName === 'H2' ? cur : heads.slice(0, heads.indexOf(cur) + 1).reverse().find((x) => x.tagName === 'H2'); secLabel.textContent = (h2 || cur).textContent.replace(/(Proven|Cited|Measured|Estimate|Conjectured|Gap|SPEC.*|PR #.*)$/, '').trim(); secLabel.classList.add('on'); }
      } else secLabel?.classList.remove('on');
    });
  }
  addEventListener('scroll', onScroll, { passive: true }); onScroll();

  // Contents drawer on small screens.
  const tocBtn = document.querySelector('.toc-btn'), toc = document.getElementById('toc');
  tocBtn?.addEventListener('click', () => { const o = !toc.classList.contains('open'); toc.classList.toggle('open', o); tocBtn.setAttribute('aria-expanded', o); });
  toc?.addEventListener('click', (e) => { if (e.target.closest('a') && toc.classList.contains('open')) { toc.classList.remove('open'); tocBtn.setAttribute('aria-expanded', 'false'); } });
  addEventListener('keydown', (e) => { if (e.key === 'Escape' && toc?.classList.contains('open')) { toc.classList.remove('open'); tocBtn.setAttribute('aria-expanded', 'false'); tocBtn.focus(); } });

  // Claim register filters.
  const chips = [...document.querySelectorAll('.filters .chip')];
  chips.forEach((chip) => chip.addEventListener('click', () => {
    const k = chip.dataset.f;
    chips.forEach((c) => { const on = c === chip; c.classList.toggle('on', on); c.setAttribute('aria-pressed', on); });
    document.querySelectorAll('#register tbody tr').forEach((tr) => { tr.hidden = k !== 'all' && tr.dataset.k !== k; });
  }));

  // Copy BibTeX.
  document.querySelectorAll('[data-copy]').forEach((b) => b.addEventListener('click', async () => {
    const txt = document.querySelector(b.dataset.copy)?.innerText || '';
    try { await navigator.clipboard.writeText(txt); b.textContent = 'Copied'; } catch (e) { b.textContent = 'Select and copy'; }
    setTimeout(() => { b.textContent = 'Copy BibTeX'; }, 1800);
  }));

  // Gentle reveal of figures and theorem blocks.
  if (!reduce && 'IntersectionObserver' in window) {
    const io = new IntersectionObserver((es) => es.forEach((e) => { if (e.isIntersecting) { e.target.classList.add('in'); io.unobserve(e.target); } }), { rootMargin: '0px 0px -8% 0px' });
    document.querySelectorAll('.fig, .thm, .table-wrap, .math-display').forEach((el) => { if (el.getBoundingClientRect().top > innerHeight) { el.classList.add('rv'); io.observe(el); } });
  }
})();
