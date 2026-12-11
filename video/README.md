# Tesseract overview video

A 56-second overview of Tesseract, set to its own music. Output: `site/media/tesseract-hype.mp4`, with `tesseract-hype.jpg` as the poster.

- `timeline.mjs`: the beat grid (128 BPM, 30 bars) and the time of every cue. The picture and the music both read from it, so they stay in sync.
- `scene.html`: draws one frame at time t on a 1280×720 canvas, in the site's colours and fonts.
- `music.mjs`: synthesises the soundtrack in F minor and writes `music.wav`, which is ignored by git.
- `render.mjs`: draws each frame in headless Chromium, renders the music, and muxes both with ffmpeg.

```
node video/render.mjs site/media/tesseract-hype.mp4      # the video, about two minutes
node video/render.mjs --stills /tmp/stills 12.5,30,40     # PNG frames, to check layout
```

The figures on screen come from the white paper (draft 0.8). The Midnight ledger lines are read from `demo/midnight-preview/results/preview-run-tree17.json`, and the renderer refuses to run unless every one of those transactions succeeded. Each number keeps the evidence label it has in the paper. The network attacks were run in the project's simulator, and the video says so.

A second video, *Tesseract: the evidence* (83 seconds, in the same look and sound, figure by figure), lives in [`evidence/`](evidence/README.md).
