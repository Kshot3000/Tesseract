/* Quantum Leios: the cover figure. A ring of committee seats around one node at the tip.
   Honest rounds: seats send a hash-signed vote to the node and a BLS signature to the
   certificate; the node's meter passes 75% and it accepts. Every third round a forged
   certificate arrives with no hash-signed votes and is rejected.
   Runs only on screen; with reduced motion or ?still it shows one frame. For drawing only:
   the seat sizes and firing order are pseudo-random, not data. */
(() => {
  'use strict';
  const cv = document.getElementById('qhero');
  if (!cv) return;
  const g = cv.getContext('2d');
  const reduce = matchMedia('(prefers-reduced-motion: reduce)').matches || /[?&]still\b/.test(location.search);
  const TAU = Math.PI * 2, T = 10, N = 40, STILL = 7.9;
  const clamp = (x, a = 0, b = 1) => Math.min(b, Math.max(a, x));
  const seg = (t, a, b) => clamp((t - a) / (b - a));
  const ease = (x) => 1 - Math.pow(1 - x, 3);
  const lerp = (a, b, t) => a + (b - a) * t;
  const rnd = (...k) => {
    let h = 2166136261 >>> 0;
    for (const v of k) { h ^= (v * 2654435761) >>> 0; h = Math.imul(h ^ (h >>> 15), 2246822507); h = Math.imul(h ^ (h >>> 13), 3266489909); h ^= h >>> 16; }
    return (h >>> 0) / 4294967296;
  };

  const C = {};
  const probe = document.createElement('i');
  probe.style.display = 'none';
  document.body.appendChild(probe);
  function readColors() {
    for (const n of ['bg', 'tint', 'ink', 'ink-2', 'muted', 'rule', 'blue', 'warm', 'green']) {
      probe.style.color = `var(--${n})`;
      C[n] = (getComputedStyle(probe).color.match(/[\d.]+/g) || [0, 0, 0]).slice(0, 3).map(Number);
    }
  }
  const col = (n, a = 1) => `rgba(${C[n][0]},${C[n][1]},${C[n][2]},${a})`;

  // Seats: weight stands for stake. A few small seats stay offline in every round.
  const seats = Array.from({ length: N }, (_, i) => {
    const r = rnd(i, 7);
    return { w: 1 + 9 * r * r * r, off: rnd(i, 11) < .14 && r < .6 };
  });
  const total = seats.reduce((s, x) => s + x.w, 0);

  let w = 0, h = 0, t = reduce ? STILL : 0, last = 0, visible = true, raf = 0;
  function size() {
    const r = cv.getBoundingClientRect(), d = Math.min(devicePixelRatio || 1, 2);
    w = r.width; h = r.height;
    cv.width = Math.round(w * d); cv.height = Math.round(h * d);
    g.setTransform(d, 0, 0, d, 0, 0);
  }

  function mark(x, y, s, ok, p) {
    g.lineWidth = Math.max(2.5, s * .16); g.lineCap = 'round'; g.lineJoin = 'round';
    g.strokeStyle = col(ok ? 'green' : 'warm'); g.globalAlpha = p;
    g.beginPath();
    if (ok) { g.moveTo(x - s * .45, y + s * .02); g.lineTo(x - s * .12, y + s * .34); g.lineTo(x + s * .48, y - s * .34); }
    else { g.moveTo(x - s * .36, y - s * .36); g.lineTo(x + s * .36, y + s * .36); g.moveTo(x + s * .36, y - s * .36); g.lineTo(x - s * .36, y + s * .36); }
    g.stroke(); g.globalAlpha = 1;
  }

  function paint() {
    g.clearRect(0, 0, w, h);
    const cx = w / 2, cy = h * .46, R = Math.min(w, h) * .37;
    const round = Math.floor(t / T), u = (t % T) / T, forged = round % 3 === 2;
    const cert = { x: cx, y: cy - R * .56 };
    const fs = Math.max(11, Math.min(14, w / 34));

    // Ring guides.
    g.strokeStyle = col('rule'); g.lineWidth = 1;
    for (const r of [1, 1.16]) { g.beginPath(); g.arc(cx, cy, R * r, 0, TAU); g.stroke(); }

    // Votes.
    let got = 0, bls = 0;
    const fade = 1 - seg(u, .9, 1);
    seats.forEach((s, i) => {
      const a = i / N * TAU - Math.PI / 2, sx = cx + Math.cos(a) * R, sy = cy + Math.sin(a) * R;
      const rad = 2.6 + Math.sqrt(s.w) * 1.5;
      const fire = .1 + .44 * rnd(i, round, 3), p = forged || s.off ? 0 : seg(u, fire, fire + .13);
      const lit = p > 0;
      g.beginPath(); g.arc(sx, sy, rad, 0, TAU);
      g.fillStyle = lit ? col('ink', .35 + .65 * fade) : col('muted', s.off ? .25 : .45); g.fill();
      if (p > 0 && p < 1) {
        const e = ease(p);
        // Hash-signed vote: a square, to the node.
        const hx = lerp(sx, cx, e), hy = lerp(sy, cy, e);
        g.fillStyle = col('ink'); g.fillRect(hx - 3.2, hy - 3.2, 6.4, 6.4);
        // BLS signature: a small dot, to the certificate.
        g.beginPath(); g.arc(lerp(sx, cert.x, e), lerp(sy, cert.y, e), 2.1, 0, TAU); g.fillStyle = col('blue'); g.fill();
      }
      if (p >= 1) { got += s.w; bls += s.w; }
    });
    const share = got / total, blsShare = forged ? seg(u, .22, .3) : bls / total;

    // The node and its meter.
    const nr = R * .3;
    g.beginPath(); g.arc(cx, cy, nr, 0, TAU); g.fillStyle = col('bg'); g.fill();
    g.strokeStyle = col('rule'); g.lineWidth = Math.max(5, nr * .2); g.stroke();
    if (share > 0) {
      g.beginPath(); g.arc(cx, cy, nr, -Math.PI / 2, -Math.PI / 2 + TAU * share * fade);
      g.strokeStyle = col(share >= .75 ? 'green' : 'ink'); g.lineCap = 'butt'; g.stroke();
    }
    // 75% tick.
    const ta = -Math.PI / 2 + TAU * .75;
    g.strokeStyle = col('ink'); g.lineWidth = 2;
    g.beginPath(); g.moveTo(cx + Math.cos(ta) * (nr - nr * .22), cy + Math.sin(ta) * (nr - nr * .22));
    g.lineTo(cx + Math.cos(ta) * (nr + nr * .22), cy + Math.sin(ta) * (nr + nr * .22)); g.stroke();
    g.fillStyle = col('muted'); g.font = `500 ${fs - 1}px Inter, system-ui, sans-serif`; g.textAlign = 'right'; g.textBaseline = 'middle';
    g.fillText('75%', cx - nr * 1.32, cy);

    // The certificate chip: fills as BLS signatures arrive, then drops into the node.
    const drop = ease(seg(u, forged ? .42 : .62, forged ? .52 : .7));
    const chipY = lerp(cert.y, cy - nr * .05, drop), cw = Math.max(54, R * .34), ch = cw * .36;
    const appear = forged ? seg(u, .18, .26) : 1;
    if (appear > 0 && fade > 0) {
      g.globalAlpha = appear * fade * (1 - .75 * drop);
      g.beginPath(); g.roundRect ? g.roundRect(cx - cw / 2, chipY - ch / 2, cw, ch, 4) : g.rect(cx - cw / 2, chipY - ch / 2, cw, ch);
      g.fillStyle = col('bg'); g.fill();
      g.save(); g.clip(); g.fillStyle = col(forged ? 'warm' : 'blue', .9); g.fillRect(cx - cw / 2, chipY - ch / 2, cw * clamp(blsShare / .75), ch); g.restore();
      g.strokeStyle = col(forged ? 'warm' : 'blue'); g.lineWidth = 1.5; g.stroke();
      g.globalAlpha = appear * fade * (1 - drop);
      g.fillStyle = col(forged ? 'warm' : 'blue'); g.font = `600 ${fs - 1}px Inter, system-ui, sans-serif`; g.textAlign = 'center'; g.textBaseline = 'bottom';
      g.fillText(forged ? 'forged certificate' : 'BLS certificate, 161 B', cx, cert.y - ch / 2 - 6);
      g.globalAlpha = 1;
    }

    // Verdict.
    const vt = forged ? .56 : .73, v = seg(u, vt, vt + .05) * fade;
    if (v > 0) mark(cx, cy, nr * .8, !forged, v);
    else if (fade > 0) {
      g.fillStyle = col('ink', fade); g.font = `600 ${Math.round(nr * .42)}px Inter, system-ui, sans-serif`; g.textAlign = 'center'; g.textBaseline = 'middle';
      g.fillText(`${Math.round(share * 100)}%`, cx, cy + 1);
    }

    // Caption line under the ring.
    let msg = forged
      ? (u < .18 ? 'An attacker has broken BLS' : u < vt ? 'A forged certificate arrives with no hash-signed votes' : 'Rejected at the tip')
      : (u < .1 ? 'A large block is announced' : u < .62 ? 'Each seat signs twice: BLS and hash-based' : u < vt ? 'The certificate arrives in a block' : 'Hash-signed votes pass 75%: accepted');
    g.fillStyle = col(u >= vt ? (forged ? 'warm' : 'green') : 'ink-2', fade || 1);
    g.font = `500 ${fs + 1}px Inter, system-ui, sans-serif`; g.textAlign = 'center'; g.textBaseline = 'middle';
    g.fillText(msg, cx, Math.min(h - fs, cy + R * 1.16 + fs * 2.1));
  }

  function frame(now) {
    raf = 0;
    if (!visible) return;
    const dt = Math.min(.05, (now - last) / 1000 || 0); last = now;
    t += dt; paint();
    raf = requestAnimationFrame(frame);
  }
  function start() { if (!reduce && !raf && visible) { last = performance.now(); raf = requestAnimationFrame(frame); } }

  readColors(); size(); paint();
  new ResizeObserver(() => { size(); paint(); }).observe(cv);
  new IntersectionObserver(([e]) => { visible = e.isIntersecting; start(); }).observe(cv);
  document.addEventListener('visibilitychange', () => { if (!document.hidden) start(); });
  const recolor = () => setTimeout(() => { readColors(); paint(); }, 0);
  document.querySelector('.theme')?.addEventListener('click', recolor);
  matchMedia('(prefers-color-scheme: dark)').addEventListener?.('change', recolor);
  document.fonts?.ready.then(paint);
  addEventListener('beforeprint', () => { t = STILL; paint(); });
  if (/[?&]t=([\d.]+)/.test(location.search)) { t = parseFloat(RegExp.$1); paint(); }
})();
