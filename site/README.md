# Tesseract website

Static site for https://kshot3000.github.io/Tesseract/ — landing page plus the
white paper (draft 0.2) as a readable page and a PDF download.

The landing page (`index.html` + `styles.css` + `app.js`) was redesigned on
2026-12-08 as a journal-style front page: Spectral and Inter, white ground with
ultramarine and a night variant via `prefers-color-scheme`. It replaces the
earlier Gemini design. Fig. 1 is a canvas tesseract (drag to rotate, static under
reduced motion); the hash demo runs real Blake2b-256 (RFC 7693) in the browser,
checked against Python's hashlib. Every number on the page comes from
`docs/whitepaper.md` (draft 0.2): update both together. The exception is the
Votes section (added 2026-12-09), whose sizes come from
`bench/results/vote-cert.md` and `docs/vote-aggregation.md`; its data table
sits at the top of the vote block in `app.js`.
On phones the section links become a scrolling strip under the header, and the
link for the section in view is underlined on every width. Asset links carry `?v=`
cache-bust keys; bump them when styles.css or app.js changes. `style.css` styles
the white paper page in the same look and loads its own fonts, so regenerating
`whitepaper.html` keeps it.

Hosting: GitHub Pages serves the `gh-pages` branch (legacy branch deploy).
The Actions deploy workflow was removed on 2026-12-08 after deploy-pages
repeatedly failed to fetch its own uploaded artifact; branch deploy is the
route Kyle's other sites use. To publish changes: copy the updated `site/`
contents (except this README) to the root of the `gh-pages` branch and push.

`whitepaper.html` is generated from `docs/whitepaper.md`; regenerate it after
editing the paper rather than hand-editing the HTML.

`share-card.png` (1200x630) is the site's social share image, wired in as
`og:image` / `twitter:image` on both pages. The PDF is regenerated from
`docs/whitepaper.md` (markdown -> print HTML -> headless Chrome print-to-pdf)
whenever the paper's draft number changes.
