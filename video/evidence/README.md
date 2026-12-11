# Tesseract: the evidence

An 83-second video of what the repository has measured, proven and run,
in the first video's look and sound: the white paper's ground and type,
figures on graph-paper plates with "Fig. N." captions, and an original
128 BPM track in F minor. It plays on the site at
[`site/media/tesseract-evidence.mp4`](../../site/media/tesseract-evidence.mp4).

| Fig. | What it shows | Source |
|---|---|---|
| 1 | The turning tesseract | `site/app.js` |
| 2 | Header size, bytes: 1,598 B against the 5,000 B guardrail | `examples/bench.rs`, the site's chart |
| 3 | One input bit flipped, about half the 256 digest bits change | `blake2b.mjs`, the site's Blake2b-256 code |
| 4 | Every transaction of the four Midnight Preview runs, all `SucceedEntirely` | `demo/midnight-preview/results/preview-run-*.json` |
| 5 | Midnight's AURA seal (845 B) and GRANDPA justification (53.7 KB), measured off chain | whitepaper §11, `bench/results/aura-seals.md` |
| 6 | Finality certificates at 500 seats; header and KES period at Cardano's parameters; not deployed on Cardano | `examples/certs.rs`, `ffi/README.md` |
| 7 | The local machine (i9-11900KF): first mainnet signature, the C ABI suite, the every-byte certificate sweep; and the cloud runs | `bench/results/ffi-alien.md`, `docs/SPEC.md` §6a, `wasm/README.md`, `demo/midnight-preview/results/local-proving-*.json` |
| 8 | The tests Claude ran: Rust tests, 69,000,000 fuzz cases, 47,520 mutated certificates, 168 C, 47 Haskell and 75 WASM checks | `cargo test`, `ffi/`, `wasm/`, `bench/results/fuzz-extended-209.md` |
| 9 | Thirty-six claims with their labels, Conjecture 9 the open proof | `docs/whitepaper.md`, the site's claims table |

Every number keeps the label it has in the repository. The Midnight runs
are on the Preview testnet with test funds only; Tesseract consensus is
not deployed on Midnight or Cardano.

## Rendering

Needs Node, ffmpeg, and Playwright's Chromium (pre-installed in the cloud
sessions; `render.mjs` loads it with `require`).

    RUST_TESTS=<passed count from cargo test> node video/evidence/render.mjs site/media/tesseract-evidence.mp4
    node video/evidence/render.mjs --stills /tmp/stills 20,26,33   # PNGs at those times
    node video/evidence/music.mjs /tmp/evidence.wav                 # the soundtrack alone

| File | Role |
|---|---|
| `timeline.mjs` | Bars, sections and the beat-synced moments, shared by music and pictures |
| `music.mjs` | The soundtrack, synthesized sample by sample from `../music.mjs`'s instruments |
| `scene.html` | `draw(t)` for any time t, on a canvas: the figures |
| `render.mjs` | Reads the Midnight results, computes the digests, renders frames and muxes |
| `blake2b.mjs` | Blake2b-256, the site's code, checked against Python's `hashlib` |
