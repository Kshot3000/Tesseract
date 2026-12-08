/* ==========================================================================
   TESSERACT — Interactive 4D Hypercube, Hash Lab, Telemetry & Claim Register
   ========================================================================== */

(function () {
  'use strict';

  /* ------------------------------------------------------------------------
     1. Toast Helper & Safe Clipboard
     ------------------------------------------------------------------------ */
  const toastEl = document.getElementById('toast');
  let toastTimer = null;

  function showToast(msg) {
    if (!toastEl) return;
    toastEl.textContent = msg;
    toastEl.classList.add('show');
    if (toastTimer) clearTimeout(toastTimer);
    toastTimer = setTimeout(() => toastEl.classList.remove('show'), 2200);
  }

  function copyText(text) {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(
        () => showToast('SHA-256 digest copied'),
        () => fallbackCopy(text)
      );
    } else {
      fallbackCopy(text);
    }
  }

  function fallbackCopy(text) {
    const ta = document.createElement('textarea');
    ta.value = text;
    ta.style.position = 'fixed';
    ta.style.opacity = '0';
    document.body.appendChild(ta);
    ta.select();
    try {
      document.execCommand('copy');
      showToast('SHA-256 digest copied');
    } catch (_) {
      showToast('Select digest to copy');
    }
    document.body.removeChild(ta);
  }

  /* ------------------------------------------------------------------------
     2. Pure-JS SHA-256 (works everywhere, even without secure context)
     ------------------------------------------------------------------------ */
  function sha256Sync(ascii) {
    function rightRotate(value, amount) {
      return (value >>> amount) | (value << (32 - amount));
    }
    const maxWord = Math.pow(2, 32);
    const words = [];
    const bytes = new TextEncoder().encode(ascii);
    const bitLength = bytes.length * 8;

    const hash = [
      0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
      0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19
    ];
    const k = [
      0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
      0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
      0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
      0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
      0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
      0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
      0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
      0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2
    ];

    for (let i = 0; i < bytes.length; i++) {
      words[i >> 2] |= bytes[i] << ((3 - (i % 4)) * 8);
    }
    words[bytes.length >> 2] |= 0x80 << ((3 - (bytes.length % 4)) * 8);
    words[(((bytes.length + 8) >> 6) << 4) + 15] = bitLength;

    for (let j = 0; j < words.length; j += 16) {
      const w = words.slice(j, j + 16);
      for (let i = 16; i < 64; i++) {
        const w15 = w[i - 15] | 0;
        const w2 = w[i - 2] | 0;
        const s0 = rightRotate(w15, 7) ^ rightRotate(w15, 18) ^ (w15 >>> 3);
        const s1 = rightRotate(w2, 17) ^ rightRotate(w2, 19) ^ (w2 >>> 10);
        w[i] = ((w[i - 16] | 0) + s0 + (w[i - 7] | 0) + s1) | 0;
      }

      let [a, b, c, d, e, f, g, h] = hash;
      for (let i = 0; i < 64; i++) {
        const s1 = rightRotate(e, 6) ^ rightRotate(e, 11) ^ rightRotate(e, 25);
        const ch = (e & f) ^ (~e & g);
        const temp1 = (h + s1 + ch + k[i] + (w[i] | 0)) | 0;
        const s0 = rightRotate(a, 2) ^ rightRotate(a, 13) ^ rightRotate(a, 22);
        const maj = (a & b) ^ (a & c) ^ (b & c);
        const temp2 = (s0 + maj) | 0;

        h = g;
        g = f;
        f = e;
        e = (d + temp1) | 0;
        d = c;
        c = b;
        b = a;
        a = (temp1 + temp2) | 0;
      }

      hash[0] = (hash[0] + a) | 0;
      hash[1] = (hash[1] + b) | 0;
      hash[2] = (hash[2] + c) | 0;
      hash[3] = (hash[3] + d) | 0;
      hash[4] = (hash[4] + e) | 0;
      hash[5] = (hash[5] + f) | 0;
      hash[6] = (hash[6] + g) | 0;
      hash[7] = (hash[7] + h) | 0;
    }

    let result = '';
    for (let i = 0; i < 8; i++) {
      const hex = ((hash[i] >>> 0) % maxWord).toString(16).padStart(8, '0');
      result += hex;
    }
    return result;
  }

  /* ------------------------------------------------------------------------
     3. Mobile Menu Toggle
     ------------------------------------------------------------------------ */
  const mobileBtn = document.getElementById('mobile-menu-btn');
  const mobileDrawer = document.getElementById('mobile-drawer');
  if (mobileBtn && mobileDrawer) {
    mobileBtn.addEventListener('click', () => {
      const open = mobileDrawer.classList.toggle('open');
      mobileBtn.setAttribute('aria-expanded', String(open));
    });
    mobileDrawer.querySelectorAll('a').forEach((a) => {
      a.addEventListener('click', () => {
        mobileDrawer.classList.remove('open');
        mobileBtn.setAttribute('aria-expanded', 'false');
      });
    });
  }

  /* ------------------------------------------------------------------------
     4. Ambient Background Hash Lattice
     ------------------------------------------------------------------------ */
  const bgCanvas = document.getElementById('bg-lattice');
  if (bgCanvas) {
    const bgCtx = bgCanvas.getContext('2d');
    const nodes = [];
    const nodeCount = 26;

    function resizeBg() {
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      bgCanvas.width = Math.floor(window.innerWidth * dpr);
      bgCanvas.height = Math.floor(window.innerHeight * dpr);
      bgCtx.setTransform(dpr, 0, 0, dpr, 0, 0);
    }

    for (let i = 0; i < nodeCount; i++) {
      nodes.push({
        x: Math.random() * window.innerWidth,
        y: Math.random() * window.innerHeight,
        vx: (Math.random() - 0.5) * 0.25,
        vy: (Math.random() - 0.5) * 0.25,
        r: 1.5 + Math.random() * 1.6
      });
    }

    resizeBg();
    window.addEventListener('resize', resizeBg);

    function drawBg() {
      const w = window.innerWidth;
      const h = window.innerHeight;
      bgCtx.clearRect(0, 0, w, h);

      for (let i = 0; i < nodes.length; i++) {
        const n = nodes[i];
        n.x += n.vx;
        n.y += n.vy;
        if (n.x < 0 || n.x > w) n.vx *= -1;
        if (n.y < 0 || n.y > h) n.vy *= -1;

        for (let j = i + 1; j < nodes.length; j++) {
          const m = nodes[j];
          const dx = n.x - m.x;
          const dy = n.y - m.y;
          const dist = Math.hypot(dx, dy);
          if (dist < 190) {
            const alpha = (1 - dist / 190) * 0.16;
            bgCtx.strokeStyle = `rgba(56, 189, 248, ${alpha.toFixed(3)})`;
            bgCtx.lineWidth = 1;
            bgCtx.beginPath();
            bgCtx.moveTo(n.x, n.y);
            bgCtx.lineTo(m.x, m.y);
            bgCtx.stroke();
          }
        }

        bgCtx.fillStyle = 'rgba(167, 139, 250, 0.45)';
        bgCtx.beginPath();
        bgCtx.arc(n.x, n.y, n.r, 0, Math.PI * 2);
        bgCtx.fill();
      }
      requestAnimationFrame(drawBg);
    }
    requestAnimationFrame(drawBg);
  }

  /* ------------------------------------------------------------------------
     5. Interactive 4D Tesseract (Hypercube) Renderer
     ------------------------------------------------------------------------ */
  const tCanvas = document.getElementById('tesseract-canvas');
  if (tCanvas) {
    const ctx = tCanvas.getContext('2d');
    const liveHashEl = document.getElementById('live-tesseract-hash');
    const speedInput = document.getElementById('speed-slider');
    const speedValEl = document.getElementById('speed-val');
    const pauseBtn = document.getElementById('pause-btn');
    const modeBtns = document.querySelectorAll('.mode-btn');

    // 16 vertices of a 4D hypercube in [-1, 1]^4
    const vertices4D = [];
    for (let i = 0; i < 16; i++) {
      vertices4D.push([
        i & 1 ? 1 : -1,
        i & 2 ? 1 : -1,
        i & 4 ? 1 : -1,
        i & 8 ? 1 : -1
      ]);
    }

    // 32 edges connecting vertices differing by exactly 1 bit
    const edges = [];
    for (let i = 0; i < 16; i++) {
      for (let j = i + 1; j < 16; j++) {
        const diff = i ^ j;
        if (diff && (diff & (diff - 1)) === 0) {
          edges.push([i, j, (i & 8) !== (j & 8)]); // true if W-axis bridge
        }
      }
    }

    let angleXW = 0.45;
    let angleYW = 0.25;
    let angleXZ = 0.6;
    let angleXY = 0.15;
    let speed = 1.0;
    let paused = false;
    let mode = 'defense'; // 'defense' | 'shor'
    let dragging = false;
    let lastX = 0;
    let lastY = 0;
    let frameCount = 0;

    function resizeTesseract() {
      const rect = tCanvas.parentElement.getBoundingClientRect();
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      tCanvas.width = Math.max(1, Math.floor(rect.width * dpr));
      tCanvas.height = Math.max(1, Math.floor(rect.height * dpr));
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    }

    resizeTesseract();
    window.addEventListener('resize', resizeTesseract);

    tCanvas.addEventListener('pointerdown', (e) => {
      dragging = true;
      lastX = e.clientX;
      lastY = e.clientY;
      tCanvas.setPointerCapture(e.pointerId);
    });

    tCanvas.addEventListener('pointermove', (e) => {
      if (!dragging) return;
      const dx = e.clientX - lastX;
      const dy = e.clientY - lastY;
      angleXZ += dx * 0.008;
      angleXW += dy * 0.008;
      lastX = e.clientX;
      lastY = e.clientY;
    });

    tCanvas.addEventListener('pointerup', () => { dragging = false; });
    tCanvas.addEventListener('pointercancel', () => { dragging = false; });

    if (speedInput && speedValEl) {
      speedInput.addEventListener('input', () => {
        speed = parseFloat(speedInput.value);
        speedValEl.textContent = `${speed.toFixed(1)}x`;
      });
    }

    if (pauseBtn) {
      pauseBtn.addEventListener('click', () => {
        paused = !paused;
        pauseBtn.textContent = paused ? 'Resume 4D' : 'Pause 4D';
      });
    }

    modeBtns.forEach((btn) => {
      btn.addEventListener('click', () => {
        mode = btn.dataset.mode || 'defense';
        modeBtns.forEach((b) => b.classList.toggle('active', b === btn));
      });
    });

    function project4D(v) {
      let [x, y, z, w] = v;

      // Rotate XW
      let c = Math.cos(angleXW), s = Math.sin(angleXW);
      [x, w] = [x * c - w * s, x * s + w * c];

      // Rotate YW
      c = Math.cos(angleYW); s = Math.sin(angleYW);
      [y, w] = [y * c - w * s, y * s + w * c];

      // Rotate XZ
      c = Math.cos(angleXZ); s = Math.sin(angleXZ);
      [x, z] = [x * c - z * s, x * s + z * c];

      // Rotate XY
      c = Math.cos(angleXY); s = Math.sin(angleXY);
      [x, y] = [x * c - y * s, x * s + y * c];

      // 4D -> 3D perspective
      const wDist = 2.9;
      const wScale = 1 / (wDist - w);
      const x3 = x * wScale;
      const y3 = y * wScale;
      const z3 = z * wScale;

      // 3D -> 2D perspective
      const zDist = 2.8;
      const zScale = 1 / (zDist - z3);
      return {
        x: x3 * zScale,
        y: y3 * zScale,
        depth: (w + z3) * 0.5
      };
    }

    function renderTesseract() {
      const rect = tCanvas.parentElement.getBoundingClientRect();
      const w = rect.width;
      const h = rect.height;
      ctx.clearRect(0, 0, w, h);

      if (!paused && !dragging) {
        angleXW += 0.0075 * speed;
        angleYW += 0.0042 * speed;
        angleXZ += 0.0055 * speed;
        angleXY += 0.002 * speed;
      }

      const scale = Math.min(w, h) * 0.72;
      const cx = w / 2;
      const cy = h / 2;

      // Subtle concentric coordinate rings
      ctx.strokeStyle = mode === 'defense'
        ? 'rgba(56, 189, 248, 0.09)'
        : 'rgba(251, 113, 133, 0.11)';
      ctx.lineWidth = 1;
      for (let r = 68; r <= 148; r += 40) {
        ctx.beginPath();
        ctx.arc(cx, cy, r, 0, Math.PI * 2);
        ctx.stroke();
      }

      const pts = vertices4D.map((v) => {
        const p = project4D(v);
        return {
          x: cx + p.x * scale,
          y: cy + p.y * scale,
          depth: p.depth
        };
      });

      const t = performance.now() * 0.0014;

      // Draw edges
      for (let idx = 0; idx < edges.length; idx++) {
        const [a, b, isBridge] = edges[idx];
        const p1 = pts[a];
        const p2 = pts[b];
        const avgDepth = (p1.depth + p2.depth) * 0.5;
        const alpha = Math.max(0.22, Math.min(0.95, 0.55 + avgDepth * 0.35));

        if (mode === 'defense') {
          ctx.strokeStyle = isBridge
            ? `rgba(167, 139, 250, ${alpha.toFixed(2)})`
            : `rgba(56, 189, 248, ${alpha.toFixed(2)})`;
          ctx.setLineDash([]);
          ctx.lineWidth = isBridge ? 1.5 : 1.9;
        } else {
          // Shor attack mode: elliptic curve edges fracture into dashed crimson
          const fractured = idx % 3 !== 0;
          ctx.strokeStyle = fractured
            ? `rgba(251, 113, 133, ${(alpha * 0.9).toFixed(2)})`
            : `rgba(251, 191, 36, ${(alpha * 0.75).toFixed(2)})`;
          ctx.setLineDash(fractured ? [5, 5] : []);
          ctx.lineWidth = fractured ? 1.4 : 1.8;
        }

        ctx.beginPath();
        ctx.moveTo(p1.x, p1.y);
        ctx.lineTo(p2.x, p2.y);
        ctx.stroke();

        // Hash pulse packets traveling along select edges
        if (idx % 4 === 0) {
          const prog = (t + idx * 0.19) % 1;
          const px = p1.x + (p2.x - p1.x) * prog;
          const py = p1.y + (p2.y - p1.y) * prog;
          ctx.fillStyle = mode === 'defense' ? '#34d399' : '#fb7185';
          ctx.beginPath();
          ctx.arc(px, py, 2.3, 0, Math.PI * 2);
          ctx.fill();
        }
      }
      ctx.setLineDash([]);

      // Draw 16 vertices with hex indices
      for (let i = 0; i < pts.length; i++) {
        const p = pts[i];
        const radius = Math.max(2.6, 4.4 + p.depth * 1.8);
        const outer = i >= 8;
        ctx.fillStyle = mode === 'defense'
          ? (outer ? '#38bdf8' : '#c084fc')
          : (outer ? '#fb7185' : '#fbbf24');
        ctx.beginPath();
        ctx.arc(p.x, p.y, radius, 0, Math.PI * 2);
        ctx.fill();

        if (i % 4 === 0) {
          ctx.font = '600 9px "JetBrains Mono", monospace';
          ctx.fillStyle = 'rgba(226, 232, 240, 0.65)';
          ctx.fillText('0x' + i.toString(16).toUpperCase().padStart(2, '0'), p.x + 7, p.y - 5);
        }
      }

      // Periodically update live SHA-256 readout of 4D state
      frameCount++;
      if (liveHashEl && frameCount % 22 === 0) {
        const stateStr = `tesseract:${mode}:${angleXW.toFixed(2)}:${angleXZ.toFixed(2)}`;
        liveHashEl.textContent = sha256Sync(stateStr);
      }

      requestAnimationFrame(renderTesseract);
    }

    requestAnimationFrame(renderTesseract);
  }

  /* ------------------------------------------------------------------------
     6. Header Size Telemetry & Guardrail Meter
     ------------------------------------------------------------------------ */
  const telemetryData = [
    {
      id: 'pq-hash',
      config: 'PQ-only, hash KES',
      size: '~2.3 KB',
      kb: 2.3,
      status: 'Measured',
      badgeClass: 'badge-measured',
      barClass: 'measured',
      note: '2.3 KB fits comfortably below the 5,000-byte constitution guardrail ceiling; requires only a protocol parameter update above 1,100 bytes.'
    },
    {
      id: 'hybrid-hash',
      config: 'Hybrid era, hash KES + Ed25519',
      size: '~2.3 KB',
      kb: 2.3,
      status: 'Measured',
      badgeClass: 'badge-measured',
      barClass: 'measured',
      note: 'Combines Ed25519 with hash KES via the proven AND-combiner while keeping header overhead near ~2.3 KB.'
    },
    {
      id: 'pq-mldsa',
      config: 'PQ-only, ML-DSA-44 KES',
      size: '~4.7 KB',
      kb: 4.7,
      status: 'Measured',
      badgeClass: 'badge-measured',
      barClass: 'heavy',
      note: 'Lattice-based ML-DSA-44 KES approaches the 5,000-byte guardrail ceiling (~4.7 KB), showing why hash KES is more compact.'
    },
    {
      id: 'praos-today',
      config: 'Praos today (not post-quantum)',
      size: '~0.9 KB',
      kb: 0.9,
      status: 'Cited',
      badgeClass: 'badge-cited',
      barClass: 'cited',
      note: 'Current Cardano mainnet baseline (~0.9 KB) fits inside the 1,100-byte maxBlockHeaderSize, but relies on Ed25519.'
    }
  ];

  const telemetryBody = document.getElementById('telemetry-tbody');
  const guardrailBars = document.getElementById('guardrail-bars');
  const guardrailDetail = document.getElementById('guardrail-detail');
  let selectedTelemetry = 'pq-hash';

  function renderTelemetry() {
    if (!telemetryBody || !guardrailBars) return;

    telemetryBody.innerHTML = telemetryData.map((row) => `
      <tr data-id="${row.id}" class="${row.id === selectedTelemetry ? 'selected' : ''}">
        <td>${row.config}</td>
        <td class="mono-val">${row.size}</td>
        <td><span class="badge ${row.badgeClass}">${row.status}</span></td>
      </tr>
    `).join('');

    guardrailBars.innerHTML = `
      <div class="threshold-marker threshold-mainnet"><span>1,100 B mainnet</span></div>
      <div class="threshold-marker threshold-ceiling"><span>5,000 B guardrail</span></div>
      ${telemetryData.map((row) => {
        const pct = Math.min(100, (row.kb / 5.0) * 100);
        return `
          <div class="bar-row ${row.id === selectedTelemetry ? 'selected' : ''}" data-id="${row.id}">
            <div class="bar-meta">
              <span>${row.config}</span>
              <span class="mono-val">${row.size}</span>
            </div>
            <div class="bar-track">
              <div class="bar-fill ${row.barClass}" style="width: ${pct.toFixed(1)}%"></div>
            </div>
          </div>
        `;
      }).join('')}
    `;

    const active = telemetryData.find((d) => d.id === selectedTelemetry) || telemetryData[0];
    if (guardrailDetail) {
      guardrailDetail.textContent = active.note;
    }

    telemetryBody.querySelectorAll('tr').forEach((tr) => {
      tr.addEventListener('click', () => {
        selectedTelemetry = tr.dataset.id;
        renderTelemetry();
      });
    });

    guardrailBars.querySelectorAll('.bar-row').forEach((bar) => {
      bar.addEventListener('click', () => {
        selectedTelemetry = bar.dataset.id;
        renderTelemetry();
      });
    });
  }

  renderTelemetry();

  /* ------------------------------------------------------------------------
     7. Live Cryptographic Hash Primitive Lab
     ------------------------------------------------------------------------ */
  const hashInput = document.getElementById('hash-lab-input');
  const hashDigestEl = document.getElementById('hash-lab-digest');
  const hashCanvas = document.getElementById('hash-matrix-canvas');
  const flipBtn = document.getElementById('flip-bit-btn');
  const copyHashBtn = document.getElementById('copy-hash-btn');
  const avalancheEl = document.getElementById('avalanche-readout');
  const presetBtns = document.querySelectorAll('.preset-chip');

  let prevHashHex = null;

  function countBitDiff(hexA, hexB) {
    if (!hexA || !hexB || hexA.length !== hexB.length) return 0;
    let diff = 0;
    for (let i = 0; i < hexA.length; i++) {
      let xor = parseInt(hexA[i], 16) ^ parseInt(hexB[i], 16);
      while (xor) {
        diff += xor & 1;
        xor >>= 1;
      }
    }
    return diff;
  }

  function drawHashMatrix(hex) {
    if (!hashCanvas) return;
    const ctx = hashCanvas.getContext('2d');
    const size = 196;
    hashCanvas.width = size;
    hashCanvas.height = size;
    ctx.fillStyle = '#04060b';
    ctx.fillRect(0, 0, size, size);

    const grid = 16;
    const cell = size / grid;
    // 64 hex chars = 256 bits -> 16x16 matrix
    for (let i = 0; i < 64; i++) {
      const nibble = parseInt(hex[i], 16);
      for (let b = 0; b < 4; b++) {
        const bitIndex = i * 4 + b;
        const row = Math.floor(bitIndex / grid);
        const col = bitIndex % grid;
        const bit = (nibble >> (3 - b)) & 1;

        if (bit) {
          // Color mapped by quadrant / nibble entropy
          const hue = 190 + (nibble * 8);
          const lum = 52 + ((row + col) % 3) * 8;
          ctx.fillStyle = `hsl(${hue}, 86%, ${lum}%)`;
          ctx.fillRect(col * cell + 1.5, row * cell + 1.5, cell - 3, cell - 3);
        } else {
          ctx.fillStyle = 'rgba(148, 163, 184, 0.08)';
          ctx.fillRect(col * cell + 3, row * cell + 3, cell - 6, cell - 6);
        }
      }
    }
  }

  function updateHashLab() {
    if (!hashInput || !hashDigestEl) return;
    const text = hashInput.value;
    const digest = sha256Sync(text);
    hashDigestEl.textContent = digest;
    drawHashMatrix(digest);

    if (avalancheEl) {
      if (prevHashHex && prevHashHex !== digest) {
        const flipped = countBitDiff(prevHashHex, digest);
        const pct = ((flipped / 256) * 100).toFixed(1);
        avalancheEl.innerHTML = `Avalanche delta: <strong>${flipped} / 256 bits (${pct}%)</strong> flipped`;
      } else {
        avalancheEl.innerHTML = `Digest length: <strong>256 bits (64 hex chars)</strong> · Hash-only primitive`;
      }
    }
    prevHashHex = digest;
  }

  if (hashInput) {
    hashInput.addEventListener('input', updateHashLab);
    updateHashLab();
  }

  presetBtns.forEach((btn) => {
    btn.addEventListener('click', () => {
      if (!hashInput) return;
      presetBtns.forEach((b) => b.classList.remove('active'));
      btn.classList.add('active');
      hashInput.value = btn.dataset.payload || '';
      updateHashLab();
    });
  });

  if (flipBtn && hashInput) {
    flipBtn.addEventListener('click', () => {
      const val = hashInput.value || 'tesseract';
      const lastCode = val.charCodeAt(val.length - 1);
      const flippedChar = String.fromCharCode(lastCode ^ 1);
      hashInput.value = val.slice(0, -1) + flippedChar;
      updateHashLab();
    });
  }

  if (copyHashBtn && hashDigestEl) {
    copyHashBtn.addEventListener('click', () => {
      copyText(hashDigestEl.textContent.trim());
    });
  }

  /* ------------------------------------------------------------------------
     8. Filterable Claim Register (10 Exact Claims)
     ------------------------------------------------------------------------ */
  const claims = [
    {
      num: '01',
      text: 'Shor breaks every elliptic-curve component of Praos',
      label: 'Cited',
      note: '',
      featured: false
    },
    {
      num: '02',
      text: 'iVRF openings are unique, even for adversarial keys',
      label: 'Proven',
      note: '',
      featured: false
    },
    {
      num: '03',
      text: 'Adversarial leader events are fresh coins, given commitment + stake fixed before the nonce',
      label: 'Proven',
      note: '(classical ROM)',
      featured: false
    },
    {
      num: '04',
      text: 'Hash KES is forward secure',
      label: 'Conjectured',
      note: '',
      featured: false
    },
    {
      num: '05',
      text: 'Hybrid AND-combiner is unforgeable if either scheme is',
      label: 'Proven',
      note: '',
      featured: false
    },
    {
      num: '06',
      text: 'No cross-era signature reuse or downgrade',
      label: 'Proven',
      note: '',
      featured: false
    },
    {
      num: '07',
      text: "Tesseract inherits Praos's persistence and liveness",
      label: 'Conjectured',
      note: '(the open proof)',
      featured: true
    },
    {
      num: '08',
      text: 'Same, against quantum adversaries',
      label: 'Conjectured',
      note: '',
      featured: false
    },
    {
      num: '09',
      text: 'Header sizes and timings',
      label: 'Measured',
      note: '',
      featured: false
    },
    {
      num: '10',
      text: 'ALBA vote certificates of ~110–230 KB',
      label: 'Estimate',
      note: '',
      featured: false
    }
  ];

  const badgeMap = {
    Proven: 'badge-proven',
    Conjectured: 'badge-conjectured',
    Cited: 'badge-cited',
    Measured: 'badge-measured',
    Estimate: 'badge-estimate'
  };

  const claimsListEl = document.getElementById('claims-list');
  const filterPills = document.querySelectorAll('.filter-pill');
  const registerSearch = document.getElementById('register-search');

  let activeFilter = 'All';
  let searchTerm = '';

  function renderClaims() {
    if (!claimsListEl) return;
    const q = searchTerm.trim().toLowerCase();
    const filtered = claims.filter((c) => {
      const matchLabel = activeFilter === 'All' || c.label === activeFilter;
      const matchSearch = !q ||
        c.text.toLowerCase().includes(q) ||
        c.label.toLowerCase().includes(q) ||
        c.note.toLowerCase().includes(q);
      return matchLabel && matchSearch;
    });

    if (filtered.length === 0) {
      claimsListEl.innerHTML = `<div class="claim-row"><span class="claim-text" style="color:var(--text-muted)">No claims match "${q.replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/"/g,'&quot;')}".</span></div>`;
      return;
    }

    claimsListEl.innerHTML = filtered.map((c) => `
      <div class="claim-row ${c.featured ? 'featured' : ''}">
        <div class="claim-left">
          <span class="claim-num">${c.num}</span>
          <span class="claim-text">${c.text}</span>
        </div>
        <div class="claim-right">
          ${c.note ? `<span class="claim-note">${c.note}</span>` : ''}
          <span class="badge ${badgeMap[c.label]}">${c.label}</span>
        </div>
      </div>
    `).join('');
  }

  filterPills.forEach((pill) => {
    pill.addEventListener('click', () => {
      activeFilter = pill.dataset.filter || 'All';
      filterPills.forEach((p) => p.classList.toggle('active', p === pill));
      renderClaims();
    });
  });

  if (registerSearch) {
    registerSearch.addEventListener('input', () => {
      searchTerm = registerSearch.value;
      renderClaims();
    });
  }

  renderClaims();

  /* ------------------------------------------------------------------------
     9. Interactive Migration Path Gate Visualizer
     ------------------------------------------------------------------------ */
  const eraCards = document.querySelectorAll('.era-card');
  const gateNodesEl = document.getElementById('gate-nodes');
  const gateStatusEl = document.getElementById('gate-status');

  const eraGateConfig = {
    classical: {
      nodes: `
        <span class="gate-pill active-cyan">Scheme 0x01</span>
        <span class="gate-op">→</span>
        <span class="gate-pill active-cyan">Ed25519 Verify</span>
        <span class="gate-op">→</span>
        <span class="gate-pill">Block Accepted</span>
      `,
      status: 'Active today on Cardano mainnet — vulnerable to future Shor quantum attacks.'
    },
    hybrid: {
      nodes: `
        <span class="gate-pill active-cyan">Ed25519 Verify</span>
        <span class="gate-op">AND</span>
        <span class="gate-pill active-emerald">Hash-PQ Verify</span>
        <span class="gate-op">→</span>
        <span class="gate-pill active-emerald">Proven Combiner</span>
      `,
      status: 'Unforgeable if either classical or post-quantum scheme holds — zero downgrade path.'
    },
    pq: {
      nodes: `
        <span class="gate-pill forbidden">Ed25519 Forbidden</span>
        <span class="gate-op">·</span>
        <span class="gate-pill active-emerald">Hash-PQ Only</span>
        <span class="gate-op">+</span>
        <span class="gate-pill active-cyan">Checkpoint Pin</span>
      `,
      status: 'Pre-cutover history is pinned by checkpoint so quantum adversaries cannot rewrite past eras.'
    }
  };

  function setEra(eraKey) {
    eraCards.forEach((card) => {
      const active = card.dataset.era === eraKey;
      card.classList.toggle('active', active);
      card.setAttribute('aria-pressed', String(active));
    });
    const cfg = eraGateConfig[eraKey] || eraGateConfig.hybrid;
    if (gateNodesEl) gateNodesEl.innerHTML = cfg.nodes;
    if (gateStatusEl) gateStatusEl.textContent = cfg.status;
  }

  eraCards.forEach((card) => {
    card.addEventListener('click', () => setEra(card.dataset.era));
  });

  setEra('hybrid');
})();
