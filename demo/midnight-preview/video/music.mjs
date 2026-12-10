// An original synth track for the demo video, synthesized sample by sample
// (no samples, no recordings): dark minor pads, an echoing arpeggio, a drop
// into four-on-the-floor drums, and a blip each time a transaction lands.
// The section boundaries are the bars in timeline.mjs, shared with the
// visuals.
//
//     node video/music.mjs out.wav
import { writeFileSync } from 'node:fs';
import { BAR, BEAT, DURATION, SECTIONS, TX_LINE_TIMES } from './timeline.mjs';

const SR = 44100;
const N = Math.ceil(DURATION * SR);
const L = new Float32Array(N);
const R = new Float32Array(N);

// Deterministic noise.
let seed = 0x7e55e2ac;
const rnd = () => {
  seed ^= seed << 13; seed ^= seed >>> 17; seed ^= seed << 5;
  return ((seed >>> 0) / 4294967296) * 2 - 1;
};
const hz = (midi) => 440 * 2 ** ((midi - 69) / 12);
const saw = (ph) => 2 * (ph - Math.floor(ph + 0.5));
const add = (i, l, r = l) => { if (i >= 0 && i < N) { L[i] += l; R[i] += r; } };
const bar = (b) => b * BAR;

// Chords, one per bar: Dm, Bb, Gm, A (harmonic minor, for the dark turn).
const CHORDS = [[50, 53, 57], [46, 50, 53], [43, 46, 50], [45, 49, 52]];
const chordAt = (t) => CHORDS[Math.floor(t / BAR) % 4];

// Pad: three detuned saws per chord note, low-passed, swelling in.
{
  const lp = [0, 0];
  for (let i = 0; i < N; i++) {
    const t = i / SR;
    const ch = chordAt(t);
    let s = 0;
    for (const n of ch) for (const d of [-0.07, 0, 0.07]) s += saw((t * hz(n + 12 + d)) % 1);
    s /= 9;
    const open = Math.min(1, t / bar(6));
    const fc = 300 + 1500 * open + 400 * Math.sin(t * 0.7);
    const a = 1 - Math.exp((-2 * Math.PI * fc) / SR);
    lp[0] += a * (s - lp[0]); lp[1] += a * (lp[0] - lp[1]);
    const fadeIn = Math.min(1, t / 3);
    const fadeOut = Math.min(1, Math.max(0, (DURATION - t) / 3));
    const v = lp[1] * 0.3 * fadeIn * fadeOut;
    add(i, v * 0.9, v * 1.1);
  }
}

// Arpeggio: 16th-note plucks over the chord, two octaves, with a
// dotted-eighth stereo echo. From the end of the intro.
{
  const step = BEAT / 4;
  const pattern = [0, 1, 2, 4, 2, 1, 3, 5];
  for (let k = 0; ; k++) {
    const t0 = SECTIONS.chains + k * step;
    if (t0 > DURATION - 2) break;
    const ch = chordAt(t0);
    const tones = [...ch, ...ch.map((n) => n + 12)];
    const f = hz(tones[pattern[k % 8] % 6] + 24);
    const len = Math.floor(0.22 * SR);
    const i0 = Math.floor(t0 * SR);
    let y = 0;
    const accent = k % 4 === 0 ? 1 : 0.7;
    for (let j = 0; j < len; j++) {
      const t = j / SR;
      const x = saw((t * f) % 1) * 0.6 + Math.sign(Math.sin(2 * Math.PI * f * 0.5 * t)) * 0.4;
      const fc = 900 + 5000 * Math.exp(-t * 30);
      y += (1 - Math.exp((-2 * Math.PI * fc) / SR)) * (x - y);
      const v = y * Math.exp(-t * 14) * 0.09 * accent * Math.min(1, (DURATION - t0) / 4);
      add(i0 + j, v, v);
      // echo: dotted eighth, three repeats, alternating sides
      for (let e = 1; e <= 3; e++) {
        const off = Math.floor(e * 0.75 * BEAT * SR);
        const g = 0.38 ** e;
        add(i0 + j + off, e % 2 ? v * g * 0.3 : v * g, e % 2 ? v * g : v * g * 0.3);
      }
    }
  }
}

// Drums and bass between the drop and the breakdown.
const kick = (t0, gain = 1) => {
  const i0 = Math.floor(t0 * SR);
  let ph = 0;
  for (let j = 0; j < 0.45 * SR; j++) {
    const t = j / SR;
    ph += (45 + 120 * Math.exp(-t * 35)) / SR;
    const v = Math.sin(2 * Math.PI * ph) * Math.exp(-t * 7) * 0.55 * gain;
    add(i0 + j, v);
  }
};
const noiseHit = (t0, dur, decay, gain, hp) => {
  const i0 = Math.floor(t0 * SR);
  let prev = 0;
  for (let j = 0; j < dur * SR; j++) {
    const x = rnd();
    const y = hp ? x - prev : x;
    prev = x;
    const v = y * Math.exp((-j / SR) * decay) * gain;
    add(i0 + j, v * (0.8 + 0.2 * rnd()), v * (0.8 + 0.2 * rnd()));
  }
};
for (let t = SECTIONS.split; t < SECTIONS.scope - 0.01; t += BEAT) {
  kick(t);
  const b = Math.round((t - SECTIONS.split) / BEAT);
  if (t >= SECTIONS.terminal && b % 2 === 1) noiseHit(t, 0.25, 18, 0.22, false); // clap
  for (let h = 0; h < 4; h++) {
    if (t < SECTIONS.terminal && h % 2 === 1) continue;
    noiseHit(t + (h * BEAT) / 4, 0.05, 90, h === 2 ? 0.09 : 0.05, true); // hats
  }
}
// Bass: eighth-note pulse on the chord root, sub plus a growl.
for (let t = SECTIONS.split; t < SECTIONS.scope - 0.01; t += BEAT / 2) {
  const f = hz(chordAt(t)[0] - 12);
  const i0 = Math.floor(t * SR);
  let y = 0;
  for (let j = 0; j < (BEAT / 2) * SR * 0.95; j++) {
    const tt = j / SR;
    const x = Math.sin(2 * Math.PI * f * tt) * 0.7 + saw((tt * f) % 1) * 0.3;
    y += 0.08 * (x - y);
    const env = Math.min(1, tt / 0.005) * Math.exp(-tt * 3);
    add(i0 + j, y * env * 0.32);
  }
}
// Riser into the drop, impacts on the drop, the stats and the outro.
{
  const r0 = SECTIONS.split - BAR;
  let y = 0;
  for (let j = 0; j < BAR * SR; j++) {
    const p = j / (BAR * SR);
    y += (0.01 + 0.4 * p * p) * (rnd() - y);
    add(Math.floor(r0 * SR) + j, y * p * p * 0.25);
  }
}
for (const t of [SECTIONS.split, SECTIONS.stats, SECTIONS.outro]) {
  kick(t, 1.4);
  noiseHit(t, 1.5, 3, 0.12, false);
}
// A blip as each transaction lands.
for (const t of TX_LINE_TIMES) {
  const i0 = Math.floor(t * SR);
  for (let j = 0; j < 0.09 * SR; j++) {
    const tt = j / SR;
    const v = Math.sign(Math.sin(2 * Math.PI * (1760 + 600 * Math.exp(-tt * 60)) * tt)) * Math.exp(-tt * 45) * 0.05;
    add(i0 + j, v * 0.6, v);
  }
}

// Master: soft clip and normalize, then 16-bit stereo WAV.
let peak = 0;
for (let i = 0; i < N; i++) {
  L[i] = Math.tanh(L[i] * 1.3);
  R[i] = Math.tanh(R[i] * 1.3);
  peak = Math.max(peak, Math.abs(L[i]), Math.abs(R[i]));
}
const g = 0.89 / peak;
const out = Buffer.alloc(44 + N * 4);
out.write('RIFF', 0); out.writeUInt32LE(36 + N * 4, 4); out.write('WAVE', 8);
out.write('fmt ', 12); out.writeUInt32LE(16, 16); out.writeUInt16LE(1, 20); out.writeUInt16LE(2, 22);
out.writeUInt32LE(SR, 24); out.writeUInt32LE(SR * 4, 28); out.writeUInt16LE(4, 32); out.writeUInt16LE(16, 34);
out.write('data', 36); out.writeUInt32LE(N * 4, 40);
for (let i = 0; i < N; i++) {
  out.writeInt16LE(Math.round(L[i] * g * 32767), 44 + i * 4);
  out.writeInt16LE(Math.round(R[i] * g * 32767), 46 + i * 4);
}
writeFileSync(process.argv[2] ?? 'music.wav', out);
console.log(`wrote ${process.argv[2] ?? 'music.wav'}: ${DURATION.toFixed(2)} s`);
