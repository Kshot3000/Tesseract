// An original track for the Tesseract Odyssey video, synthesized sample by
// sample (no samples, no recordings) at 96 BPM in D Phrygian dominant, for
// a mythic, ancient-Mediterranean colour: a drone, a plucked lyre
// (Karplus-Strong), a wordless choir (saws through vowel formants), an
// aulos-like reed lead, frame drums and big ensemble drums, bells and a
// gong, all in a hall reverb. Accents land on the moments timeline.mjs
// names, which the picture uses too.
//
//     node video/odyssey/music.mjs out.wav
import { writeFileSync } from 'node:fs';
import { BAR, BEAT, DURATION, FEATS, FORGED, GIFTS, SECTIONS as S } from './timeline.mjs';

const SR = 44100;
const N = Math.ceil(DURATION * SR);
const L = new Float32Array(N), R = new Float32Array(N); // dry
const WL = new Float32Array(N), WR = new Float32Array(N); // reverb send
const CL = new Float32Array(N), CR = new Float32Array(N); // choir, before its formants

let seed = 0x0dd5e7a1;
const rnd = () => {
  seed ^= seed << 13; seed ^= seed >>> 17; seed ^= seed << 5;
  return ((seed >>> 0) / 4294967296) * 2 - 1;
};
const hz = (midi) => 440 * 2 ** ((midi - 69) / 12);
const saw = (ph) => 2 * (ph - Math.floor(ph + 0.5));
const clamp = (x, a = 0, b = 1) => Math.max(a, Math.min(b, x));
const put = (i, l, r, wet) => {
  if (i < 0 || i >= N) return;
  L[i] += l; R[i] += r; WL[i] += l * wet; WR[i] += r * wet;
};
const bars = (b) => b * BAR;
const sectionOf = (t) => {
  let name = 'prophecy';
  for (const [k, v] of Object.entries(S)) if (t >= v) name = k;
  return name;
};
const loud = (t) => t >= S.title && t < S.honest || t >= S.outro && t < S.outro + bars(3);

// D Phrygian dominant: D Eb F# G A Bb C. Two four-bar cycles.
const CYCLE_A = [[50, 54, 57, 62], [51, 55, 58, 63], [48, 51, 55, 60], [50, 54, 57, 62]]; // D Eb Cm D
const CYCLE_B = [[50, 55, 58, 62], [51, 55, 58, 63], [48, 51, 55, 60], [50, 54, 57, 62]]; // Gm Eb Cm D
const ROOT_A = [38, 39, 36, 38], ROOT_B = [43, 39, 36, 38];
const barNo = (t) => Math.floor(t / BAR + 1e-9);
const chordAt = (t) => (t >= S.gifts && t < S.honest ? CYCLE_B : CYCLE_A)[barNo(t) % 4];
const rootAt = (t) => (t >= S.gifts && t < S.honest ? ROOT_B : ROOT_A)[barNo(t) % 4];

// ---- drone: D and A, slow breathing, all the way through
{
  let lp = 0;
  for (let i = 0; i < N; i++) {
    const t = i / SR;
    const breathe = 0.75 + 0.25 * Math.sin(2 * Math.PI * t / (2 * BAR));
    let s = 0;
    for (const [m, g] of [[26, 0.18], [38, 0.4], [45, 0.28]]) s += g * (0.7 * Math.sin(2 * Math.PI * hz(m) * t) + 0.3 * saw((t * hz(m + 0.03)) % 1));
    lp += 0.02 * (s - lp);
    const env = clamp(t / 3) * clamp((DURATION - t) / 3) * (sectionOf(t) === 'honest' ? 1.2 : 1);
    const v = lp * 0.16 * breathe * env;
    put(i, v, v, 0.25);
  }
}

// ---- choir: detuned saws per chord note, vibrato, through vowel formants
const choirLevel = (t) => {
  const sec = sectionOf(t);
  if (sec === 'prophecy') return 0.25 + 0.25 * clamp(t / S.forge);
  if (sec === 'forge') return 0.45 + 0.55 * ((t - S.forge) / (S.title - S.forge)) ** 2;
  if (sec === 'honest') return 0.45;
  return 1;
};
for (let b = 0; b < DURATION / BAR; b++) {
  const t0 = b * BAR, ch = chordAt(t0 + 0.01);
  const len = BAR + 0.9;
  for (const [n, k] of ch.map((n, k) => [n, k])) {
    for (const d of [-0.11, 0, 0.11]) {
      const f = hz(n + d), i0 = Math.floor(t0 * SR);
      const pan = (k - 1.5) * 0.25 + d;
      let ph = (k * 0.37 + d * 3) % 1;
      for (let j = 0; j < len * SR; j++) {
        const t = j / SR, abs = t0 + t;
        if (abs >= DURATION) break;
        const vib = 1 + 0.004 * Math.sin(2 * Math.PI * (5.1 + k * 0.3) * abs + k);
        ph += (f * vib) / SR;
        const env = clamp(t / 0.35) * clamp((len - t) / 0.9);
        const v = saw(ph % 1) * env * choirLevel(abs) * 0.05;
        const ii = i0 + j;
        CL[ii] += v * (1 - pan); CR[ii] += v * (1 + pan);
      }
    }
  }
}
{
  // Biquad band-passes at the formants of a sung "ah", mixed.
  const bp = (f, q) => {
    const w = 2 * Math.PI * f / SR, al = Math.sin(w) / (2 * q), a0 = 1 + al;
    return { b0: al / a0, b2: -al / a0, a1: -2 * Math.cos(w) / a0, a2: (1 - al) / a0 };
  };
  const forms = [[720, 3.5, 1], [1100, 4.5, 0.28], [2700, 5, 0.1], [320, 1.4, 0.7]].map(([f, q, g]) => ({ ...bp(f, q), g }));
  for (const [src, side] of [[CL, 0], [CR, 1]]) {
    const st = forms.map(() => [0, 0, 0, 0]);
    for (let i = 0; i < N; i++) {
      const x = src[i];
      let y = 0;
      forms.forEach((c, k) => {
        const s = st[k];
        const o = c.b0 * x + c.b2 * s[1] - c.a1 * s[2] - c.a2 * s[3];
        s[1] = s[0]; s[0] = x; s[3] = s[2]; s[2] = o;
        y += o * c.g;
      });
      const v = y * 1.7;
      if (side === 0) { L[i] += v; WL[i] += v * 0.6; } else { R[i] += v; WR[i] += v * 0.6; }
    }
  }
}

// ---- lyre: Karplus-Strong plucks
const pluck = (t0, midi, gain, pan = 0, dur = 2.2) => {
  const f = hz(midi), p = Math.max(2, Math.round(SR / f));
  const buf = new Float32Array(p);
  let lp = 0;
  for (let k = 0; k < p; k++) { lp += 0.6 * (rnd() - lp); buf[k] = lp; }
  const i0 = Math.floor(t0 * SR);
  const decay = 0.996 - 0.0000006 * f;
  let idx = 0;
  for (let j = 0; j < dur * SR; j++) {
    const nx = (idx + 1) % p;
    const y = buf[idx];
    buf[idx] = 0.5 * (buf[idx] + buf[nx]) * decay;
    idx = nx;
    const env = clamp((dur * SR - j) / (0.3 * SR));
    const v = y * gain * env;
    put(i0 + j, v * (1 - pan), v * (1 + pan), 0.45);
  }
};
{
  const ARP = [0, 1, 2, 3, 2, 1, 2, 3];
  for (let t = 0; t < DURATION - BAR; ) {
    const sec = sectionOf(t);
    if (sec === 'title' || sec === 'outro' && t < S.outro + bars(2)) { t += BEAT / 2; continue; }
    const step = sec === 'prophecy' || sec === 'honest' ? BEAT / 2 : sec === 'forge' ? (t < S.forge + bars(2) ? BEAT / 2 : BEAT / 4) : BEAT / 4;
    const k = Math.round(t / step);
    const ch = chordAt(t);
    const note = ch[ARP[k % 8]] + 12;
    const accent = k % 4 === 0 ? 1 : 0.7;
    const g = (sec === 'prophecy' ? 0.22 * clamp(t / BAR) : sec === 'honest' ? 0.18 : 0.2) * accent;
    pluck(t, note, g, ((k % 8) - 3.5) * 0.08);
    t += step;
  }
}

// ---- aulos: a reed lead with delayed vibrato, legato
const reedNote = (t0, len, midi, gain) => {
  const f = hz(midi), i0 = Math.floor(t0 * SR);
  let ph = 0, y1 = 0, y2 = 0;
  for (let j = 0; j < (len + 0.12) * SR; j++) {
    const t = j / SR;
    const vib = 1 + 0.009 * clamp((t - 0.25) / 0.3) * Math.sin(2 * Math.PI * 5.6 * t);
    ph += f * vib / SR;
    const x = saw(ph % 1) * 0.7 + Math.sign(Math.sin(2 * Math.PI * ph)) * 0.3;
    y1 += 0.22 * (x - y1); y2 += 0.3 * (y1 - y2);
    const env = clamp(t / 0.05) * clamp((len + 0.12 - t) / 0.12) * (0.85 + 0.15 * clamp(t / 0.4));
    const v = (y1 - 0.6 * y2) * env * gain;
    put(i0 + j, v * 0.95, v * 1.05, 0.5);
  }
};
// Four bars of melody (midi, beats), in D Phrygian dominant.
const PHRASE = [
  [69, 1], [70, 0.5], [69, 0.5], [67, 1], [66, 1],
  [63, 1.5], [66, 0.5], [67, 1], [69, 1],
  [70, 1], [72, 0.5], [70, 0.5], [69, 1], [67, 1],
  [66, 1], [63, 1], [62, 2],
];
const PHRASE_END = [[66, 1], [67, 0.5], [66, 0.5], [62, 2]]; // last bar, resolving down
const playPhrase = (t0, oct, gain, ending = false) => {
  let t = t0;
  const notes = ending ? [...PHRASE.slice(0, -3), ...PHRASE_END] : PHRASE;
  for (const [m, b] of notes) { reedNote(t, b * BEAT * 0.96, m + oct, gain); t += b * BEAT; }
};
playPhrase(S.gifts + bars(2), 0, 0.09);
playPhrase(S.gifts + bars(6), 12, 0.07);
playPhrase(S.outro, 0, 0.1, true);

// ---- percussion
const boom = (t0, gain = 1, f0 = 46) => { // taiko-like: pitched body plus skin noise
  const i0 = Math.floor(t0 * SR);
  let ph = 0, n = 0;
  for (let j = 0; j < 0.9 * SR; j++) {
    const t = j / SR;
    ph += (f0 + 90 * Math.exp(-t * 28)) / SR;
    n += 0.25 * (rnd() - n);
    const v = (Math.sin(2 * Math.PI * ph) * Math.exp(-t * 4.5) + n * Math.exp(-t * 30) * 0.6) * 0.55 * gain;
    put(i0 + j, v, v, 0.18);
  }
};
const doum = (t0, gain = 1) => { // frame drum, low
  const i0 = Math.floor(t0 * SR);
  let ph = 0;
  for (let j = 0; j < 0.45 * SR; j++) {
    const t = j / SR;
    ph += (88 + 40 * Math.exp(-t * 35)) / SR;
    const v = Math.sin(2 * Math.PI * ph) * Math.exp(-t * 9) * 0.38 * gain;
    put(i0 + j, v, v, 0.15);
  }
};
const tek = (t0, gain = 1, pan = 0.25) => { // frame drum rim: bright and short
  const i0 = Math.floor(t0 * SR);
  let prev = 0;
  for (let j = 0; j < 0.08 * SR; j++) {
    const t = j / SR, x = rnd();
    const v = ((x - prev) * 0.6 + Math.sin(2 * Math.PI * 620 * t) * 0.5) * Math.exp(-t * 55) * 0.16 * gain;
    prev = x;
    put(i0 + j, v * (1 - pan), v * (1 + pan), 0.2);
  }
};
const gong = (t0, gain = 1, dur = 6) => { // inharmonic partials plus a wash
  const i0 = Math.floor(t0 * SR);
  const parts = [[1, 1], [1.48, 0.7], [1.97, 0.55], [2.53, 0.4], [3.13, 0.3], [4.07, 0.2]];
  let n = 0;
  for (let j = 0; j < dur * SR; j++) {
    const t = j / SR;
    let s = 0;
    for (const [r, a] of parts) s += a * Math.sin(2 * Math.PI * 82 * r * t * (1 + 0.002 * Math.exp(-t * 3)));
    n += 0.5 * (rnd() - n);
    const swell = clamp(t / 0.03);
    const v = (s * 0.12 * Math.exp(-t * 0.8) + n * 0.05 * Math.exp(-t * 1.6)) * swell * gain;
    put(i0 + j, v, v * 0.95, 0.7);
  }
};
const bell = (t0, midi, gain = 1, pan = 0) => { // FM bell
  const f = hz(midi), i0 = Math.floor(t0 * SR);
  for (let j = 0; j < 3 * SR; j++) {
    const t = j / SR;
    const idx = 2.2 * Math.exp(-t * 2.5);
    const v = Math.sin(2 * Math.PI * f * t + idx * Math.sin(2 * Math.PI * f * 1.4 * t)) * Math.exp(-t * 1.3) * 0.09 * gain;
    put(i0 + j, v * (1 - pan), v * (1 + pan), 0.65);
  }
};
const anvil = (t0, gain = 1) => { // a forge strike: metallic ring on a frame-drum hit
  for (const [m, g] of [[86, 1], [93.3, 0.6], [99.1, 0.4]]) bell(t0, m, 0.7 * g * gain, 0.15);
  boom(t0, 0.6 * gain, 60);
};
const riser = (t0, len, gain = 1) => {
  let y = 0;
  const i0 = Math.floor(t0 * SR);
  for (let j = 0; j < len * SR; j++) {
    const p = j / (len * SR);
    y += (0.01 + 0.4 * p * p) * (rnd() - y);
    const v = y * p * p * 0.35 * gain;
    put(i0 + j, v, v, 0.8);
  }
};

// The prophecy: a boom on each bar, a soft frame drum on beat 3.
for (let b = 0; b < 4; b++) {
  boom(bars(b), b === 0 ? 1.1 : 0.7);
  doum(bars(b) + 2 * BEAT, 0.5);
}
gong(0, 0.7, 7);
// The forge: frame drums building from half notes to the maqsum.
for (let t = S.forge; t < S.title - BAR; t += BEAT) {
  const b = Math.round((t - S.forge) / BEAT), p = (t - S.forge) / (S.title - S.forge);
  if (b % 2 === 0 || p > 0.5) doum(t, 0.5 + 0.5 * p);
  tek(t + BEAT / 2, 0.4 + 0.6 * p);
}
for (const t of FORGED) anvil(t, 1);
{
  // The last bar before the title: a taiko roll, rising, and a riser.
  const r0 = S.title - BAR;
  for (let t = r0; t < S.title - 0.02; ) {
    const p = (t - r0) / BAR;
    boom(t, 0.3 + 0.7 * p, 52 + 20 * p);
    t += p < 0.5 ? BEAT / 2 : p < 0.75 ? BEAT / 4 : BEAT / 6;
  }
  riser(r0, BAR, 1);
}
// The drops and the feats and gifts: ensemble drums, maqsum on the frame drums.
const MAQSUM = [['D', 0], ['T', 0.5], ['T', 1.5], ['D', 2], ['T', 3]]; // in beats
for (let t = S.title; t < DURATION; t += BAR) {
  const sec = sectionOf(t);
  if (sec === 'honest') continue;
  if (sec === 'outro' && t >= S.outro + bars(2)) break;
  const big = sec === 'title' || sec === 'outro';
  // ensemble taiko: 1, 2-and, 3, 4 (and a triplet into the next bar on every second bar)
  boom(t, big ? 1.1 : 0.85);
  boom(t + 1.5 * BEAT, 0.6, 58);
  boom(t + 2 * BEAT, big ? 0.9 : 0.7);
  if (barNo(t) % 2 === 1) for (let k = 0; k < 3; k++) boom(t + 3 * BEAT + k * BEAT / 3, 0.45 + 0.15 * k, 64);
  else boom(t + 3 * BEAT, 0.6, 58);
  for (const [kind, at] of MAQSUM) {
    if (kind === 'D') doum(t + at * BEAT, 0.8); else tek(t + at * BEAT, 0.9, at % 1 ? -0.3 : 0.3);
  }
  for (let k = 0; k < 8; k++) tek(t + k * BEAT / 2 + BEAT / 4, 0.25, -0.4); // ghost notes
}
// The honest part: one soft doum per bar; a short roll back in.
for (let t = S.honest; t < S.outro - BAR / 2; t += BAR) doum(t, 0.4);
for (let t = S.outro - BAR / 2; t < S.outro - 0.02; t += BEAT / 4) boom(t, 0.25 + 0.6 * (t - (S.outro - BAR / 2)) / (BAR / 2), 60);
riser(S.outro - BAR, BAR, 0.6);

// Accents: impacts on the drops, bells on each feat and gift.
for (const t of [S.title, S.outro]) { boom(t, 1.5, 40); gong(t, 1, 8); }
FEATS.forEach((t, k) => { bell(t, [74, 78, 81][k], 1, -0.2); if (k) boom(t, 0.8, 44); });
GIFTS.forEach((t, k) => { bell(t, [81, 79, 78, 75, 74][k], 1, 0.2); bell(t + BEAT / 2, [86, 84, 82, 82, 81][k], 0.55, -0.3); if (k) boom(t, 0.8, 44); });
// Bass under the drops: the root on each beat, soft.
for (let t = S.title; t < DURATION; t += BEAT) {
  if (!loud(t)) continue;
  const f = hz(rootAt(t)), i0 = Math.floor(t * SR);
  for (let j = 0; j < BEAT * 0.95 * SR; j++) {
    const tt = j / SR;
    const v = Math.sin(2 * Math.PI * f * tt) * Math.min(1, tt / 0.01) * Math.exp(-tt * 2.5) * 0.22;
    put(i0 + j, v, v, 0.05);
  }
}
// Final chord: choir and lyre ring out under a gong.
gong(S.outro + bars(2), 0.8, 9);
for (const [k, n] of [50, 54, 57, 62, 66, 69].entries()) pluck(S.outro + bars(2) + k * BEAT / 3, n + 12, 0.2, (k - 2.5) * 0.1, 4.5);

// ---- hall reverb on the send (Freeverb-style: combs, then all-passes)
{
  const combs = [1557, 1617, 1491, 1422, 1277, 1356];
  const aps = [556, 441, 341];
  for (const [src, dst, spread] of [[WL, L, 0], [WR, R, 23]]) {
    const out = new Float32Array(N);
    for (const len0 of combs) {
      const len = Math.round((len0 + spread) * 1.25);
      const buf = new Float32Array(len);
      let idx = 0, filt = 0;
      for (let i = 0; i < N; i++) {
        const y = buf[idx];
        filt = y * 0.72 + filt * 0.28;
        buf[idx] = src[i] * 0.015 + filt * 0.86;
        out[i] += y;
        idx = (idx + 1) % len;
      }
    }
    for (const len0 of aps) {
      const len = len0 + spread;
      const buf = new Float32Array(len);
      let idx = 0;
      for (let i = 0; i < N; i++) {
        const b = buf[idx];
        const y = -out[i] + b;
        buf[idx] = out[i] + b * 0.5;
        out[i] = y;
        idx = (idx + 1) % len;
      }
    }
    for (let i = 0; i < N; i++) dst[i] += out[i] * 1.6;
  }
}

// ---- master: fades, soft clip, normalize, 16-bit stereo WAV
// Drive set from the raw peak, so the clipper only rounds off the loudest
// drum hits.
let raw = 0;
for (let i = 0; i < N; i++) raw = Math.max(raw, Math.abs(L[i]), Math.abs(R[i]));
const drive = 1.5 / raw;
let peak = 0;
for (let i = 0; i < N; i++) {
  const t = i / SR;
  const fade = clamp(t / 0.4) * clamp((DURATION - t) / 1.5);
  L[i] = Math.tanh(L[i] * drive) * fade; R[i] = Math.tanh(R[i] * drive) * fade;
  peak = Math.max(peak, Math.abs(L[i]), Math.abs(R[i]));
}
const gn = 0.8 / peak;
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
console.log(`wrote ${process.argv[2] ?? 'music.wav'}: ${DURATION.toFixed(2)} s, raw peak ${raw.toFixed(2)}`);
