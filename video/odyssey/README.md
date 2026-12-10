# Tesseract: Odyssey

An 80-second video of Tesseract's best results and the features added
since the first overview video, set to an original soundtrack. Output:
`site/media/tesseract-odyssey.mp4`, with `tesseract-odyssey.jpg` as the
poster.

The look is a night-sky temple: deep ultramarine, gold, Greek-key borders,
Cinzel capitals. The chapters run Α to Ε: the prophecy (Shor's algorithm
breaks the elliptic curves Cardano and Midnight sign with), the three parts
reforged from hashes, the title, three measured feats, five new gifts, and
the oath (what is and is not proven).

- `timeline.mjs`: the beat grid (96 BPM, 32 bars) and every cue. The picture
  and the music both read from it, so they stay in sync.
- `scene.html`: draws one frame at time t on a 1280×720 canvas.
- `music.mjs`: synthesises the soundtrack sample by sample, with no samples
  or recordings, in D Phrygian dominant: a drone, a Karplus-Strong lyre, a
  wordless choir (saws through vowel formants), an aulos-like reed lead,
  frame drums in a maqsum rhythm, ensemble drums, bells, a gong, all in a
  hall reverb.
- `render.mjs`: draws each frame in headless Chromium, renders the music,
  and muxes both with ffmpeg.

```
node video/odyssey/render.mjs site/media/tesseract-odyssey.mp4   # the video, a few minutes
node video/odyssey/render.mjs --stills /tmp/stills 22,43,54.5     # PNG frames, to check layout
node video/odyssey/music.mjs /tmp/odyssey.wav                     # the soundtrack alone
```

Where the numbers come from (each keeps its evidence label on screen):

| On screen | Source |
|---|---|
| 1,598-byte header, 4 µs leader proof, 0.11 ms header signature | `docs/whitepaper.md` (draft 0.8) |
| 131,072 signatures under one registration; the ledger rows | `demo/midnight-preview/results/preview-run-tree17.json` (Preview testnet, test funds only); the renderer refuses to run unless every transaction succeeded |
| Browser light client: 348 blocks in 37 ms, 105 µs each, 387 KiB | `wasm/README.md` |
| C ABI of 36 functions, 168 C and 47 Haskell checks, second machine | `ffi/README.md`, `bench/results/ffi-alien.md` |
| Monotonic anchor: resumes at the high-water mark, one release from two racing signers | `docs/SPEC.md` §12, `tests/monotonic_anchor.rs` (reference adapter) |
| 69,000,000 fuzz cases over 23 fuzz targets; 47,520 mutated certificates, 0 accepted | `bench/results/fuzz-extended-209.md`, PR #220 |
| Apache 2.0 | `LICENSE` |
