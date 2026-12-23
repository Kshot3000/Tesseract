#!/usr/bin/env python3
"""Build the Quantum Leios paper's page, site/quantum-leios/index.html, from docs/quantum-leios.md.

    pip install markdown latex2mathml
    python3 scripts/build_quantum_leios.py
    node scripts/render_quantum_leios_assets.js     # card.png and the PDF

The Markdown file is the single source. This script reuses the Tesseract paper's pipeline
(scripts/build_paper.py) for claim labels, the claim register and the table of contents, and
the Tesseract paper's stylesheet and reading aids (site/paper/paper.css, paper.js). The page's
own figures are plain HTML drawn here from the numbers in FIG_WALL and FIG_AERIE, plus one
canvas on the cover drawn by site/quantum-leios/leios.js. Keep those numbers equal to the
tables in the Markdown.
"""

import html
import json
import re
import sys
from datetime import datetime
from pathlib import Path

import markdown

sys.path.insert(0, str(Path(__file__).resolve().parent))
from build_paper import (  # noqa: E402
    ASSET_VERSION as PAPER_ASSET_VERSION,
    LABELS,
    REPO,
    SITE,
    protect_math,
    restore_math,
    style_claim_register,
    style_labels,
    toc_html,
    wrap_tables,
)

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "docs" / "quantum-leios.md"
OUT = ROOT / "site" / "quantum-leios" / "index.html"
SLUG = "quantum-leios/"
PUBLISHED = "2026-12-23"

# Bump when leios.css or leios.js change, so browsers fetch the new files.
ASSET_VERSION = "1"

BUDGET = 85_791

# Fig. 2: (name, bytes, label, note). Scale ends at WALL_MAX.
WALL_MAX = 200_000
FIG_WALL = [
    ("Aerie lattice proof, 455 signers (20% of stake offline)", 81_356, "measured", ""),
    ("Aerie lattice proof, 900 signers", 99_296, "measured", ""),
    ("Hash-based, compact signatures, 900 seats", 123_222, "estimate", ""),
    ("Hash-based certificate, 900 seats", 196_662, "measured", ""),
]

# Fig. 4: Aerie proof bytes by signer count (measured). Scale ends at AERIE_MAX.
AERIE_MAX = 110_000
FIG_AERIE = [(302, 75_239), (512, 83_653), (562, 85_802), (900, 99_296), (1024, 104_253)]

STEPS = [
    (
        "1",
        "Scheme tag",
        "One byte on the voting key and the certificate, so the signature can be changed later.",
        "Before the hard fork",
        "proven",
        "Cost: 1 byte",
    ),
    (
        "2",
        "Tip-checked hash votes",
        "Pools also sign with a hash-based signature. Nodes at the tip require those votes. Nothing "
        "post-quantum is stored in a block.",
        "Needs Leios researchers",
        "conjectured",
        "454 to 726 B per vote",
    ),
    (
        "3",
        "Carried lattice proof",
        "A second, unrelated proof beside the BLS certificate, if Aerie survives audit.",
        "Later, as a hybrid",
        "gap",
        "81,356 B with 20% of stake offline",
    ),
]


def fmt(n):
    return f"{n:,}"


def fig_wall():
    line = BUDGET / WALL_MAX
    rows = []
    for name, size, label, _ in FIG_WALL:
        fits = size <= BUDGET
        rows.append(
            f'<div class="wall-row"><div class="wall-name">{html.escape(name)}'
            f'<span class="lbl {label}">{LABELS[label]}</span></div>'
            f'<div class="wall-track"><span class="wall-bar {"fits" if fits else "over"}" '
            f'style="width:{size / WALL_MAX * 100:.2f}%"></span>'
            f'<span class="wall-val" style="left:{size / WALL_MAX * 100:.2f}%">{fmt(size)} B</span></div></div>'
        )
    alt = "; ".join(f"{n}: {fmt(s)} bytes" for n, s, _, _ in FIG_WALL)
    return (
        '<figure class="fig hfig" id="fig-wall">'
        f'<div class="fig-stage wall" role="img" aria-label="Bar chart against a budget line at {fmt(BUDGET)} bytes. {alt}." '
        f'style="--line:{line:.4f}">'
        f'<div class="wall-budget"><span>Room in a block: {fmt(BUDGET)} B</span></div>'
        + "".join(rows)
        + '<p class="wall-foot">Today&rsquo;s BLS certificate is 161 B, too small to draw on this scale.</p>'
        "</div>"
        '<figcaption><b>Fig. 2.</b> <span class="fig-title">The size wall.</span> One certificate against the '
        "room left in a 90,112-byte block body. Only the lattice proof built from fewer signers fits."
        "</figcaption></figure>"
    )


def fig_steps():
    cards = "".join(
        f'<li class="step"><span class="step-n">{n}</span><h4>{html.escape(t)}</h4>'
        f"<p>{html.escape(d)}</p>"
        f'<p class="step-meta"><span class="lbl {lab}">{LABELS[lab]}</span><span>{html.escape(when)}</span></p>'
        f'<p class="step-cost">{html.escape(cost)}</p></li>'
        for n, t, d, when, lab, cost in STEPS
    )
    return (
        '<figure class="fig hfig" id="fig-steps"><ol class="steps">' + cards + "</ol>"
        '<figcaption><b>Fig. 3.</b> <span class="fig-title">Three steps.</span> Each stands without the '
        "next. The label is the strength of the step&rsquo;s main claim.</figcaption></figure>"
    )


def fig_aerie():
    line = BUDGET / AERIE_MAX
    cols = "".join(
        f'<div class="col"><span class="col-val">{fmt(size)}</span>'
        f'<span class="col-bar {"fits" if size <= BUDGET else "over"}" style="height:{size / AERIE_MAX * 100:.2f}%"></span>'
        f'<span class="col-x">{fmt(n)}</span></div>'
        for n, size in FIG_AERIE
    )
    alt = "; ".join(f"{fmt(n)} signers: {fmt(s)} bytes" for n, s in FIG_AERIE)
    return (
        '<figure class="fig hfig" id="fig-aerie">'
        f'<div class="fig-stage cols" role="img" aria-label="Column chart of Aerie proof size by signer count against a '
        f'budget line at {fmt(BUDGET)} bytes. {alt}." style="--line:{line:.4f}">'
        f'<div class="cols-plot"><div class="cols-budget"><span>{fmt(BUDGET)} B</span></div>{cols}</div>'
        '<p class="cols-axis">Signers</p></div>'
        '<figcaption><b>Fig. 4.</b> <span class="fig-title">Aerie proof size by signer count.</span> Bytes, '
        "measured on CPU at Aerie commit 49b6c21. The proof crosses the budget between 512 and 562 "
        "signers.</figcaption></figure>"
    )


FIGS = {"wall": fig_wall, "steps": fig_steps, "aerie": fig_aerie}


def figures(body):
    def fig(m):
        if m.group(1) not in FIGS:
            sys.exit(f"unknown figure {m.group(1)}")
        return FIGS[m.group(1)]()

    return re.sub(r"(?:<p>)?<!-- fig:(\w+) -->(?:</p>)?", fig, body)


def main():
    src = SRC.read_text(encoding="utf-8")
    title = re.search(r"^# (.+)$", src, re.M).group(1).strip()
    meta = re.search(r"^White paper, draft ([\d.]+), ([^.]+)\. (.+)$", src, re.M)
    version, date, status = meta.group(1), meta.group(2), meta.group(3)
    changes = re.search(r"^(Draft [\d.]+ .+?)\n\n", src, re.M | re.S).group(1)
    abstract = re.search(r"^## Abstract\n\n(.+?)\n## ", src, re.M | re.S).group(1)

    body_md, store = protect_math(src[src.index("## 1. "):])
    md = markdown.Markdown(
        extensions=["tables", "toc", "fenced_code", "sane_lists"],
        extension_configs={"toc": {"toc_depth": "2-3"}},
    )
    body = restore_math(md.convert(body_md), store)
    tokens = md.toc_tokens
    body, counts = style_claim_register(body, heading_id="10-claim-register", key_phrase="open question")
    body = style_labels(body)
    body = figures(body)
    body = wrap_tables(body)

    def inline(text):
        t, st = protect_math(text)
        return restore_math(markdown.markdown(t), st)

    lead, *items = re.split(r"\n- ", changes)
    changes_html = inline(lead)
    if items:
        changes_html += '<ul class="solved">' + "".join(
            f"<li>{inline(' '.join(i.split()))[3:-4]}</li>" for i in items
        ) + "</ul>"

    words = len(re.sub(r"<[^>]+>", " ", body).split()) + len(abstract.split())
    minutes = round(words / 230)
    total = sum(counts.values())
    pdf = f"quantum-leios-draft-{version}.pdf"
    url = SITE + SLUG

    desc = (
        f"Draft {version} of Quantum Leios: a post-quantum path for Ouroboros Leios votes and certificates. "
        "A one-byte scheme tag before the hard fork, hash-signed votes checked at the tip with nothing "
        "post-quantum stored in a block, and a lattice proof as a second line. Research proposal: "
        "unaudited, unreviewed, and not from the Leios team."
    )
    short_title = "Quantum Leios: a post-quantum path for Ouroboros Leios"
    ld = {
        "@context": "https://schema.org",
        "@type": "ScholarlyArticle",
        "headline": title,
        "version": version,
        "datePublished": PUBLISHED,
        "dateModified": datetime.strptime(date, "%d %B %Y").date().isoformat(),
        "description": desc,
        "url": url,
        "image": url + "card.png",
        "isPartOf": {"@type": "WebSite", "name": "Tesseract", "url": SITE},
        "codeRepository": REPO,
        "author": {"@type": "Organization", "name": "Tesseract contributors", "url": REPO},
    }

    stats = [
        ("161 B", "today's BLS certificate, breakable by a quantum computer", "#2-leios-in-one-page"),
        ("196,662 B", "smallest hash-based certificate measured at 900 seats", "#4-why-the-direct-fix-does-not-fit"),
        ("1 byte", "the scheme tag that keeps every option open", "#51-step-one-a-scheme-tag-before-the-hard-fork"),
        (f"{total}", "claims, each with its evidence label", "#10-claim-register"),
    ]
    ids = set(re.findall(r'id="([^"]+)"', body))
    for _, _, h in stats:
        if h[1:] not in ids:
            sys.exit(f"stat link {h} has no heading")
    stats_html = "".join(
        f'<a class="stat" href="{h}"><b>{v}</b><span>{html.escape(t)}</span></a>' for v, t, h in stats
    )
    legend = "".join(f'<li><span class="lbl {k}">{LABELS[k]}</span></li>' for k in LABELS)

    page = TEMPLATE.format(
        title=html.escape(title),
        short_title=html.escape(short_title),
        desc=html.escape(desc),
        url=url,
        repo=REPO,
        version=version,
        date=html.escape(date),
        published=PUBLISHED,
        modified=ld["dateModified"],
        status=html.escape(status),
        changes=changes_html,
        abstract=abstract_html if (abstract_html := inline(abstract)) else "",
        toc=toc_html(tokens),
        body=body,
        minutes=minutes,
        pdf=pdf,
        pv=PAPER_ASSET_VERSION,
        v=ASSET_VERSION,
        stats=stats_html,
        legend=legend,
        ld=json.dumps(ld, ensure_ascii=False),
        bibtex=html.escape(
            "@misc{quantumleios2026,\n"
            f"  title  = {{{title}}},\n"
            "  author = {{Tesseract contributors}},\n"
            f"  note   = {{White paper, draft {version}. Research proposal, not audited}},\n"
            "  year   = {2026},\n"
            f"  url    = {{{url}}}\n"
            "}"
        ),
    )
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(page, encoding="utf-8")
    print(f"wrote {OUT.relative_to(ROOT)}: draft {version}, {total} claims {counts}, ~{minutes} min read")


ICON = (
    "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32' fill='none' "
    "stroke='%231d2bd8' stroke-width='2'%3E%3Ccircle cx='16' cy='16' r='12'/%3E%3Ccircle cx='16' cy='16' "
    "r='4' fill='%231d2bd8'/%3E%3C/svg%3E"
)

TEMPLATE = (
    """<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<meta name="description" content="{desc}">
<link rel="canonical" href="{url}">
<meta name="theme-color" content="#1d2bd8">
<meta property="og:type" content="article">
<meta property="og:site_name" content="Tesseract">
<meta property="og:title" content="{short_title}">
<meta property="og:description" content="{desc}">
<meta property="og:url" content="{url}">
<meta property="og:image" content="{url}card.png">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="Quantum Leios white paper, draft {version}: a ring of committee seats sending votes to a node, beside the title and the paper's key figures.">
<meta property="article:published_time" content="{published}">
<meta property="article:modified_time" content="{modified}">
<meta name="twitter:card" content="summary_large_image">
<meta name="twitter:title" content="{short_title}">
<meta name="twitter:description" content="{desc}">
<meta name="twitter:image" content="{url}card.png">
<link rel="icon" href="__ICON__">
<link rel="preconnect" href="https://fonts.googleapis.com">
<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
<link href="https://fonts.googleapis.com/css2?family=Inter:wght@400;500;600&family=JetBrains+Mono:wght@400;500&family=Spectral:ital,wght@0,300;0,400;0,500;0,600;1,400&display=swap" rel="stylesheet">
<link rel="stylesheet" href="../paper/paper.css?v={pv}">
<link rel="stylesheet" href="leios.css?v={v}">
<script>try{{var t=localStorage.getItem('tesseract-theme');if(t)document.documentElement.dataset.theme=t}}catch(e){{}}</script>
<script type="application/ld+json">{ld}</script>
</head>
<body class="ql">
<a class="skip" href="#paper">Skip to the paper</a>
<div class="progress" aria-hidden="true"><span></span></div>
<header class="bar">
  <div class="bar-in">
    <a class="brand" href="../" aria-label="Tesseract project site">
      <svg viewBox="0 0 32 32" width="24" height="24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.6"><rect x="3" y="3" width="26" height="26" rx="2"/><rect x="10" y="10" width="12" height="12" rx="1" class="bi"/><path d="M3 3l7 7M29 3l-7 7M3 29l7-7M29 29l-7-7" class="bi"/></svg>
      <span>Tesseract</span>
    </a>
    <span class="bar-title" aria-hidden="true">Quantum Leios <em>draft {version}</em></span>
    <span class="bar-sec" aria-live="off"></span>
    <nav class="bar-links" aria-label="Paper">
      <button type="button" class="toc-btn" aria-expanded="false" aria-controls="toc">Contents</button>
      <a href="{pdf}">PDF</a>
      <a href="../paper/" class="nl-x">Tesseract paper</a>
      <a href="{repo}">Code</a>
      <button type="button" class="theme" aria-label="Switch colour theme" title="Theme"><span aria-hidden="true"></span></button>
    </nav>
  </div>
</header>

<main id="top">
<section class="cover">
  <figure class="cover-fig"><canvas id="qhero" role="img" aria-label="Animation: a ring of committee seats around one node. In most rounds the seats send hash-signed votes to the node and BLS signatures to a small certificate; the node's meter passes 75 percent and it accepts the block. In every third round a forged certificate arrives with no hash-signed votes, the meter stays empty and the node rejects it."></canvas>
    <figcaption><b>Fig. 1.</b> The tip check of section 5.2. Every third round shows a forged certificate.</figcaption></figure>
  <div class="cover-text">
    <p class="kicker"><span>White paper</span><span>Draft {version}</span><span>{date}</span></p>
    <h1>Quantum Leios:<br>a post&#8209;quantum path for Ouroboros Leios</h1>
    <p class="dek">Leios certifies large blocks with a signature a quantum computer breaks, and no quantum-safe certificate fits in a block. This paper proposes a way around the size limit instead of through it.</p>
    <p class="status"><b>{status}</b> The central idea, hash-signed votes checked at the tip, is a conjecture with no proof and no review.</p>
    <div class="cover-cta">
      <a class="btn primary" href="#abstract">Read the paper <span aria-hidden="true">&darr;</span></a>
      <a class="btn" href="{pdf}">Download PDF</a>
      <a class="btn ghost" href="../paper/">Tesseract paper</a>
    </div>
    <p class="meta">About {minutes} minutes to read &middot; <a href="{repo}/blob/main/docs/quantum-leios.md">Source</a> &middot; <a href="#cite">Cite</a></p>
  </div>
  <div class="stats">{stats}</div>
</section>

<div class="layout">
  <aside class="toc" id="toc" aria-label="Contents">
    <p class="toc-h">Contents</p>
    <nav>{toc}</nav>
    <p class="toc-foot"><a href="{pdf}">PDF</a> &middot; <a href="../paper/">Tesseract paper</a></p>
  </aside>
  <article class="paper" id="paper">
    <section class="abstract" id="abstract" aria-labelledby="abstract-h">
      <h2 id="abstract-h">Abstract</h2>
      {abstract}
    </section>
    <aside class="news" aria-label="What this draft contains">
      <p class="news-h">In draft {version}</p>
      {changes}
    </aside>
    <div class="legend" aria-label="Claim labels used in this paper">
      <p>Every claim carries a label:</p><ul>{legend}</ul>
    </div>
    {body}
    <section class="cite" id="cite" aria-labelledby="cite-h">
      <h2 id="cite-h">Cite this draft</h2>
      <pre><code>{bibtex}</code></pre>
      <button type="button" class="btn copy" data-copy="#cite pre">Copy BibTeX</button>
    </section>
  </article>
</div>
</main>

<footer class="foot">
  <div class="foot-in">
    <p><b>Quantum Leios</b> is a research proposal from the Tesseract project. Not audited, not for production, and not a proposal from Input Output, the Cardano Foundation or the Leios team.</p>
    <p><a href="../">Project site</a> &middot; <a href="../paper/">Tesseract paper</a> &middot; <a href="{repo}">Repository</a> &middot; <a href="{pdf}">PDF</a> &middot; <a href="#top">Back to top</a></p>
  </div>
</footer>
<script src="../paper/paper.js?v={pv}" defer></script>
<script src="leios.js?v={v}" defer></script>
</body>
</html>
""".replace("__ICON__", ICON)
)

if __name__ == "__main__":
    main()
