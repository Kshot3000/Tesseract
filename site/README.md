# Tesseract website

Static site for https://kshot3000.github.io/Tesseract/ — landing page plus the
white paper (draft 0.2) as a readable page and a PDF download.

The landing page design is Gemini's redesign (2026-12-08, via Kyle):
`index.html` + `styles.css` + `app.js` (4D hypercube canvas, SHA-256 hash lab,
guardrail meter, filterable claim register, migration visualizer). The white
paper page keeps its own `style.css`. Two functional fixes were applied to
Gemini's files as shipped: the Download PDF button now points at the PDF
(it pointed at the repo), and the claim-filter text is escaped before it
reaches innerHTML. Gemini's asset links carry `?v=` cache-bust keys — bump
them when styles.css or app.js changes.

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
