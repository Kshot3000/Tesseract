// An original track for the Tesseract evidence video, synthesized sample by
// sample (no samples, no recordings), in the first video's sound
// (../music.mjs): 128 BPM, F minor, detuned-saw pad, supersaw stabs, offbeat
// bass, four on the floor, side-chain pumping. The arrangement is longer: a
// tense open and a build with a snare roll into drop 1, a half-time section
// for the local machine with a roll into drop 2, a quiet breakdown for the
// honest part, and a last drop for the outro. Accents land on the moments
// timeline.mjs names, which the visuals use too: a blip as each chart row or
// table row lands, a glitch on each hash bit flip, an impact on each total.
//
//     node video/evidence/music.mjs out.wav
import { writeFileSync } from 'node:fs';
import { BAR, BEAT, BENCH, CERTS, DURATION, FLIPS, HEADER_ROWS, HEADER_RULES, LABELS, RUNS, SEALS, SECTIONS as S, STAMP, TILES, TOTAL } from './timeline.mjs';

const SR = 44100;
const N = Math.ceil(DURATION * SR);
// Two buses: `duck` (chords, bass) is side-chained to the kick; `dry` is not.
const DL = new Float32Array(N), DR = new Float32Array(N);
const L = new Float32Array(N), R = new Float32Array(N);

let seed = 0x7e55e2ac;
const rnd = () => {
  seed ^= seed << 13; seed ^= seed >>> 17; seed ^= seed << 5;
  return ((seed >>> 0) / 4294967296) * 2 - 1;
};
const hz = (midi) => 440 * 2 ** ((midi - 69) / 12);
const saw = (ph) => 2 * (ph - Math.floor(ph + 0.5));
const addTo = (bl, br) => (i, l, r = l) => { if (i >= 0 && i < N) { bl[i] += l; br[i] += r; } };
const dry = addTo(L, R), duck = addTo(DL, DR);
const bars = (b) => b * BAR;
const inDrop = (t) => (t >= S.title && t < S.local) || (t >= S.claude && t < S.honest) || (t >= S.outro && t < S.outro + bars(2));
const inHalf = (t) => t >= S.local && t < S.claude; // half time: no stabs, kick on 1 and 3

// i - VI - III - VII in F minor: Fm, Db, Ab, Eb.
const CHORDS = [[53, 56, 60], [49, 53, 56], [51, 56, 60], [51, 55, 58]];
const ROOTS = [41, 37, 44, 39];
const barIdx = (t) => Math.floor(t / BAR + 1e-9) % 4;

// Pad under everything: detuned saws, low-passed, opening with the build.
{
  const lp = [0, 0];
  for (let i = 0; i < N; i++) {
    const t = i / SR, ch = CHORDS[barIdx(t)];
    let s = 0;
    for (const n of ch) for (const d of [-0.08, 0.08]) s += saw((t * hz(n + d)) % 1);
    s /= 6;
    const open = t < S.title ? 0.15 + 0.85 * (t / S.title) ** 2 : t >= S.honest && t < S.outro ? 0.35 : inHalf(t) ? 0.45 + 0.55 * ((t - S.local) / (S.claude - S.local)) ** 2 : 1;
    const fc = 250 + 2600 * open;
    const a = 1 - Math.exp((-2 * Math.PI * fc) / SR);
    lp[0] += a * (s - lp[0]); lp[1] += a * (lp[0] - lp[1]);
    const fade = Math.min(1, t / 1.5) * Math.min(1, Math.max(0, (DURATION - t) / 2.5));
    const v = lp[1] * 0.22 * fade;
    duck(i, v * 0.9, v * 1.1);
  }
}

// Supersaw chord stabs in the drops: seven saws per note, an octave up.
for (let i = 0; i < N; i++) {
  const t = i / SR;
  if (!inDrop(t)) continue;
  const ch = CHORDS[barIdx(t)];
  let l = 0, r = 0;
  for (const n of ch) {
    for (let k = -3; k <= 3; k++) {
      const v = saw((t * hz(n + 12 + k * 0.06) + k * 0.13) % 1);
      if (k < 0) l += v; else if (k > 0) r += v; else { l += v * 0.5; r += v * 0.5; }
    }
  }
  const sinceBar = (t % BAR) / BAR;
  const env = 0.75 + 0.25 * Math.cos(sinceBar * Math.PI * 2);
  duck(i, l * 0.016 * env, r * 0.016 * env);
}

// Sub drone in the open.
for (let i = 0; i < Math.floor(S.build * SR) + SR; i++) {
  const t = i / SR;
  const v = Math.sin(2 * Math.PI * hz(29) * t) * 0.25 * Math.min(1, t / 0.8) * Math.min(1, Math.max(0, (S.build + 1 - t)));
  duck(i, v);
}

// Bass: offbeat eighths in the drops, rising sixteenths in the build.
const bassNote = (t0, len, midi, gain) => {
  const f = hz(midi), i0 = Math.floor(t0 * SR);
  let y = 0;
  for (let j = 0; j < len * SR; j++) {
    const tt = j / SR;
    const x = Math.sin(2 * Math.PI * f * tt) * 0.65 + saw((tt * f) % 1) * 0.35;
    y += 0.1 * (x - y);
    const env = Math.min(1, tt / 0.004) * Math.exp(-tt * 4);
    duck(i0 + j, y * env * gain);
  }
};
for (let t = S.build; t < S.title - BEAT; t += BEAT / 4) {
  const p = (t - S.build) / (S.title - S.build);
  bassNote(t, BEAT / 4 * 0.9, ROOTS[barIdx(t)], 0.1 + 0.2 * p);
}
for (let t = S.title; t < DURATION; t += BEAT) {
  if (!inDrop(t)) continue;
  bassNote(t + BEAT / 2, BEAT / 2 * 0.95, ROOTS[barIdx(t)], 0.42);
  bassNote(t + BEAT / 4 * 3, BEAT / 4 * 0.9, ROOTS[barIdx(t)] + 12, 0.18);
}
// Half time: a long root on beats one and three.
for (let t = S.local; t < S.claude - BAR; t += 2 * BEAT) bassNote(t, BEAT * 1.6, ROOTS[barIdx(t)], 0.34);

// Drums.
const kick = (t0, gain = 1) => {
  const i0 = Math.floor(t0 * SR);
  let ph = 0;
  for (let j = 0; j < 0.4 * SR; j++) {
    const t = j / SR;
    ph += (48 + 150 * Math.exp(-t * 40)) / SR;
    const click = j < 60 ? rnd() * 0.3 * (1 - j / 60) : 0;
    dry(i0 + j, (Math.sin(2 * Math.PI * ph) * Math.exp(-t * 8) + click) * 0.6 * gain);
  }
};
const noise = (t0, dur, decay, gain, hp, pan = 0) => {
  const i0 = Math.floor(t0 * SR);
  let prev = 0, bp = 0;
  for (let j = 0; j < dur * SR; j++) {
    const x = rnd();
    let y = x;
    if (hp === 'hp') { y = x - prev; prev = x; }
    if (hp === 'bp') { bp += 0.35 * (x - bp); y = bp - prev * 0.5; prev = bp; }
    const v = y * Math.exp((-j / SR) * decay) * gain;
    dry(i0 + j, v * (1 - pan), v * (1 + pan));
  }
};
const snare = (t0, gain = 1) => {
  noise(t0, 0.22, 22, 0.3 * gain, 'bp');
  const i0 = Math.floor(t0 * SR);
  for (let j = 0; j < 0.12 * SR; j++) {
    const t = j / SR;
    dry(i0 + j, Math.sin(2 * Math.PI * 190 * t) * Math.exp(-t * 30) * 0.25 * gain);
  }
};
const tom = (t0, f0, gain = 1) => {
  const i0 = Math.floor(t0 * SR);
  let ph = 0;
  for (let j = 0; j < 0.5 * SR; j++) {
    const t = j / SR;
    ph += (f0 * (1 + 0.6 * Math.exp(-t * 20))) / SR;
    dry(i0 + j, Math.sin(2 * Math.PI * ph) * Math.exp(-t * 6) * 0.4 * gain);
  }
};
// The open: a ticking clock of soft hats, a boom each bar.
for (let t = 0; t < S.build; t += BEAT / 2) noise(t, 0.04, 120, 0.05, 'hp', (Math.round(t / BEAT * 2) % 2) * 0.4 - 0.2);
for (const t of [0, BAR]) { kick(t, 0.9); tom(t, 55, 0.8); }
// The build: half-time kick, then every beat, then the roll.
for (let t = S.build; t < S.build + bars(2); t += BEAT) {
  const b = Math.round((t - S.build) / BEAT);
  if (t < S.build + BAR ? b % 2 === 0 : true) kick(t, 0.85);
  noise(t + BEAT / 2, 0.05, 90, 0.07, 'hp');
}
for (const t of [S.build, S.build + BAR]) tom(t + BEAT * 3.5, 80, 0.5);
// A snare roll over the bar before a drop: eighths, sixteenths, then
// thirty-seconds, rising, over a noise riser.
for (const drop of [S.title, S.claude]) {
  const r0 = drop - BAR;
  for (let t = r0; t < drop - 0.02; ) {
    const p = (t - r0) / BAR;
    snare(t, 0.35 + 0.6 * p);
    t += p < 0.5 ? BEAT / 2 : p < 0.75 ? BEAT / 4 : BEAT / 8;
  }
  // and a noise riser
  let y = 0;
  for (let j = 0; j < BAR * SR; j++) {
    const p = j / (BAR * SR);
    y += (0.01 + 0.5 * p * p) * (rnd() - y);
    dry(Math.floor(r0 * SR) + j, y * p * p * 0.3);
  }
}
// The drops: four on the floor, claps on two and four, open hats off the beat.
for (let t = S.title; t < DURATION; t += BEAT) {
  if (!inDrop(t)) continue;
  const b = Math.round((t - S.title) / BEAT);
  kick(t);
  if (b % 2 === 1) { noise(t, 0.2, 20, 0.2, false, -0.1); snare(t, 0.5); }
  noise(t + BEAT / 2, 0.16, 26, 0.09, 'hp', 0.2);
  for (const h of [0.25, 0.75]) noise(t + BEAT * h, 0.03, 140, 0.04, 'hp', -0.3);
}
// Half time: kick on one and three, a snare on three, ticking hats; the last
// bar is the roll.
for (let t = S.local; t < S.claude - BAR; t += BEAT) {
  const b = Math.round((t - S.local) / BEAT) % 4;
  if (b === 0) kick(t, 0.9);
  if (b === 2) { snare(t, 0.55); noise(t, 0.25, 14, 0.12, false, 0.1); }
  for (const h of [0, 0.5]) noise(t + BEAT * h, 0.03, 150, 0.045, 'hp', h ? 0.3 : -0.3);
}
// The breakdown's last half bar: a short roll back into the outro.
for (let t = S.outro - BAR / 2; t < S.outro - 0.02; t += BEAT / 4) snare(t, 0.3 + 0.7 * (t - (S.outro - BAR / 2)) / (BAR / 2));

// Lead: a sixteenth-note arpeggio over the chords in the drops after the title.
{
  const step = BEAT / 4;
  const pattern = [0, 2, 1, 2, 0, 2, 1, 3];
  for (let k = 0; ; k++) {
    const t0 = S.header + k * step;
    if (t0 >= S.honest) break;
    if (t0 >= S.claude - BAR && t0 < S.claude) continue; // the roll
    const ch = CHORDS[barIdx(t0)];
    const tones = [...ch, ch[0] + 12];
    const f = hz(tones[pattern[k % 8]] + 12);
    const i0 = Math.floor(t0 * SR);
    let y = 0;
    for (let j = 0; j < 0.18 * SR; j++) {
      const t = j / SR;
      const x = saw((t * f) % 1) * 0.5 + Math.sign(Math.sin(2 * Math.PI * f * t)) * 0.5;
      y += (1 - Math.exp((-2 * Math.PI * (1200 + 6000 * Math.exp(-t * 25))) / SR)) * (x - y);
      const v = y * Math.exp(-t * 16) * (inHalf(t0) ? 0.04 : 0.06) * (k % 4 === 0 ? 1 : 0.7);
      dry(i0 + j, v * 0.8, v);
      const off = Math.floor(0.75 * BEAT * SR);
      dry(i0 + j + off, v * 0.12, v * 0.3);
    }
  }
}
// The breakdown: bell tones on the chord, slow.
for (let t = S.honest; t < S.outro - BAR / 2; t += BEAT) {
  const ch = CHORDS[barIdx(t)];
  const f = hz(ch[Math.round((t - S.honest) / BEAT) % 3] + 24);
  const i0 = Math.floor(t * SR);
  for (let j = 0; j < 1.2 * SR; j++) {
    const tt = j / SR;
    const v = (Math.sin(2 * Math.PI * f * tt) + 0.3 * Math.sin(2 * Math.PI * f * 2.76 * tt) * Math.exp(-tt * 6)) * Math.exp(-tt * 2.5) * 0.06;
    dry(i0 + j, v, v * 0.9);
  }
}

// Accents: impacts on the drops and each total; blips as chart and table
// rows land; a digital glitch on each hash bit flip.
const impact = (t, gain = 1) => { kick(t, 1.3 * gain); noise(t, 1.6, 2.6, 0.13 * gain, false); tom(t, 45, 0.6 * gain); };
for (const t of [S.title, S.claude, S.outro]) impact(t, 1.2);
for (const t of [S.ledger, S.consensus, S.cardano, TOTAL]) impact(t, 0.6);
for (const t of HEADER_RULES) { tom(t, 70, 0.5); snare(t, 0.4); }
snare(STAMP, 0.9); tom(STAMP, 70, 0.7);
const blip = (t, f0, gain = 1) => {
  const i0 = Math.floor(t * SR);
  for (let j = 0; j < 0.1 * SR; j++) {
    const tt = j / SR;
    const v = Math.sign(Math.sin(2 * Math.PI * (f0 + 700 * Math.exp(-tt * 60)) * tt)) * Math.exp(-tt * 40) * 0.045 * gain;
    dry(i0 + j, v * 0.6, v);
  }
};
// rows climb the F minor scale so a table sounds like it is filling up
const SCALE = [77, 79, 80, 82, 84, 85, 87, 89];
for (const rows of [HEADER_ROWS, RUNS, SEALS, CERTS, BENCH, TILES.slice(1), LABELS]) rows.forEach((t, k) => blip(t, hz(SCALE[k % 8] + 12)));
for (const t of FLIPS.slice(1)) {
  // a glitch: a bit-crushed square sweeping down, in stuttered slices
  const i0 = Math.floor(t * SR);
  for (let j = 0; j < 0.24 * SR; j++) {
    const tt = j / SR;
    if (Math.floor(tt / 0.03) % 2 === 1 && tt > 0.06) continue;
    const f = 2400 * Math.exp(-tt * 9) + 180;
    const crushed = Math.round(Math.sign(Math.sin(2 * Math.PI * f * tt)) * Math.exp(-tt * 7) * 4) / 4;
    const v = crushed * 0.06;
    dry(i0 + j, v, -v * 0.8);
  }
  noise(t, 0.05, 60, 0.12, 'hp');
}

// Final chord: let the last drop ring out.
{
  const t0 = S.outro + bars(2), ch = CHORDS[0];
  for (let j = 0; j < (DURATION - t0) * SR; j++) {
    const t = j / SR;
    let s = 0;
    for (const n of [...ch, ch[0] - 12]) for (const d of [-0.05, 0.05]) s += Math.sin(2 * Math.PI * hz(n + d) * (t0 + t));
    const v = s * 0.035 * Math.exp(-t * 0.9);
    dry(Math.floor(t0 * SR) + j, v, v);
  }
}

// Side-chain: duck the chord bus on every kick of the drops.
for (let i = 0; i < N; i++) {
  const t = i / SR;
  let gdk = 1;
  if (inDrop(t)) {
    const since = (t - S.title) % BEAT;
    gdk = 1 - 0.75 * Math.exp(-since / 0.09);
  }
  L[i] += DL[i] * gdk; R[i] += DR[i] * gdk;
}

// Master: soft clip and normalize, then 16-bit stereo WAV.
let peak = 0;
for (let i = 0; i < N; i++) {
  L[i] = Math.tanh(L[i] * 1.4); R[i] = Math.tanh(R[i] * 1.4);
  peak = Math.max(peak, Math.abs(L[i]), Math.abs(R[i]));
}
const gn = 0.8 / peak; // about -2 dBFS: headroom for the AAC encoder
const out = Buffer.alloc(44 + N * 4);
out.write('RIFF', 0); out.writeUInt32LE(36 + N * 4, 4); out.write('WAVE', 8);
out.write('fmt ', 12); out.writeUInt32LE(16, 16); out.writeUInt16LE(1, 20); out.writeUInt16LE(2, 22);
out.writeUInt32LE(SR, 24); out.writeUInt32LE(SR * 4, 28); out.writeUInt16LE(4, 32); out.writeUInt16LE(16, 34);
out.write('data', 36); out.writeUInt32LE(N * 4, 40);
for (let i = 0; i < N; i++) {
  out.writeInt16LE(Math.round(L[i] * gn * 32767), 44 + i * 4);
  out.writeInt16LE(Math.round(R[i] * gn * 32767), 46 + i * 4);
}
writeFileSync(process.argv[2] ?? 'music.wav', out);
console.log(`wrote ${process.argv[2] ?? 'music.wav'}: ${DURATION.toFixed(2)} s`);
