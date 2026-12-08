# Tesseract website

Static site for https://kshot3000.github.io/Tesseract/ — landing page plus the
white paper (draft 0.1) as a readable page and a PDF download.

Hosting: GitHub Pages serves the `gh-pages` branch (legacy branch deploy).
The Actions deploy workflow was removed on 2026-12-08 after deploy-pages
repeatedly failed to fetch its own uploaded artifact; branch deploy is the
route Kyle's other sites use. To publish changes: copy the updated `site/`
contents (except this README) to the root of the `gh-pages` branch and push.

`whitepaper.html` is generated from `docs/whitepaper.md`; regenerate it after
editing the paper rather than hand-editing the HTML.
