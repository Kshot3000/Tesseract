# Tesseract website

Static site for https://kshot3000.github.io/Tesseract/ — landing page plus the
white paper (draft 0.1) as a readable page and a PDF download.

`whitepaper.html` is generated from `docs/whitepaper.md`; regenerate it after
editing the paper rather than hand-editing the HTML.
Deployed by `.github/workflows/pages.yml` on pushes to `main` that touch `site/`.
