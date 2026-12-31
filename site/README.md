# Tesseract website

Static site for https://tesseract.kshot.tech/ — landing page plus the
white paper's own site at `paper/` (current draft), with a PDF download.

The landing page (`index.html` + `styles.css` + `app.js`) was redesigned on
2026-12-08 as a journal-style front page: Spectral and Inter, white ground with
ultramarine and a night variant via `prefers-color-scheme`. It replaces the
earlier Gemini design. Fig. 1 is a canvas tesseract (drag to rotate, static under
reduced motion); the hash demo runs real Blake2b-256 (RFC 7693) in the browser,
checked against Python's hashlib. Every number on the page comes from
`docs/whitepaper.md`: update both together. The exception is the
Votes section (added 2026-12-09), whose sizes come from
`bench/results/vote-cert.md` and `docs/vote-aggregation.md`; its data table
sits at the top of the vote block in `app.js`.
On phones the section links become a scrolling strip under the header, and the
link for the section in view is underlined on every width. Asset links carry `?v=`
cache-bust keys; bump them when styles.css or app.js changes.

Hosting: GitHub Pages serves the `gh-pages` branch (legacy branch deploy).
The Actions deploy workflow was removed on 2026-12-08 after deploy-pages
repeatedly failed to fetch its own uploaded artifact; branch deploy is the
route Kyle's other sites use. To publish changes: copy the updated `site/`
contents (except this README and `tests/`) to the root of the `gh-pages` branch and push.

## The white paper site (`paper/`)

Added 2026-12-09. `paper/index.html` is generated from `docs/whitepaper.md`; never
hand-edit it. After editing the paper:

    pip install markdown latex2mathml
    python3 scripts/build_paper.py          # paper/index.html (+ whitepaper.html redirect)
    node scripts/render_paper_assets.js     # paper/card.png and the PDF

The build renders TeX to MathML (no math library at runtime), turns claim labels
into coloured labels and counts the claim register, and replaces
`<!-- fig:NAME -->` markers in the Markdown with the animated figures that
`paper/paper.js` draws on canvas: iVRF leader election, hash-KES forward
security, the migration checkpoint, a Telescope certificate, measured
certificate sizes, an interactive finality split, a lookahead withholding attack, and three
for the layer 2 (a false batch and its fraud proof, batch capacity, the Midnight round trip).
The `## Since draft x` table in the Markdown becomes the before-and-now page after the cover. Figures run only on
screen, each has a pause button, and under reduced motion (or `?still`) they
show one still frame. Bump `ASSET_VERSION` in the build script when
`paper.css` or `paper.js` change.

`paper/card.png` (1200x630) is the paper's share card, drawn from
`scripts/paper-card.html`; `share-card.png` stays the landing page's.
`whitepaper.html` is now a redirect to `paper/`, so old links keep working.
The draft 0.2 PDF stays on the `gh-pages` branch for old links but is no
longer in this folder.

## The Quantum Leios paper (`quantum-leios/`)

Added 2026-12-23. `quantum-leios/index.html` is generated from `docs/quantum-leios.md`;
never hand-edit it. After editing the paper:

    python3 scripts/build_quantum_leios.py          # quantum-leios/index.html
    node scripts/render_quantum_leios_assets.js     # quantum-leios/card.png and the PDF

The page reuses `paper/paper.css` and `paper/paper.js` (so publish `paper/` with it) and adds
`leios.css` and `leios.js`. Figures 2 to 4 are plain HTML built from the numbers at the top of
the build script; keep them equal to the tables in the Markdown. Fig. 1 is a canvas on the
cover. The share card is drawn from `scripts/quantum-leios-card.html`.

## The Bitcoin paper (`bitcoin/`, on `gh-pages` only)

Added 2026-12-26. The front page links to `bitcoin/`, which is a copy of `paper/` from
[Tesseract-on-Bitcoin](https://github.com/Kshot3000/Tesseract-on-Bitcoin) and is built there.
It is not in this folder: keep it on `gh-pages` when you copy `site/` over.

## Rewrite the chain (`break/`)

Added 2026-12-31. Visitors change a block and sign it again with the keys that an
attacker would have, and the ledger's own code decides which blocks pass. `break.wasm`
and `chain.bin` are built from [`break-it/`](../break-it/README.md): never edit them by hand.
Bump `?v=` on `break.css`, `break.js` and, inside `break.js`, `worker.js` when they change.
`node --test site/tests/break.test.cjs` runs every attack on the published files.

## Hash lab regression tests

Run `node --test site/tests/hash-lab.test.cjs` (Node 22+ and Python 3).
The tests compare the browser implementation with Python's independent hashlib
BLAKE2b-256, including Unicode and block boundaries. The bit-flip control
mutates the encoded byte sequence, displays it in hexadecimal, and disables
itself for empty input. Editing the text resets the bytes. These are demo
tests, not a consensus security audit.
