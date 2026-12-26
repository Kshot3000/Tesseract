#!/usr/bin/env python3
"""Build the white paper's website, site/paper/index.html, from docs/whitepaper.md.

    pip install markdown latex2mathml
    python3 scripts/build_paper.py

The Markdown file stays the single source. This script:
  * renders TeX ($...$ and $$...$$) to MathML at build time, so the page needs no math library;
  * turns claim labels such as **[Proven]** into coloured labels and counts the claim register;
  * replaces <!-- fig:NAME --> markers with the animated figures drawn by site/paper/paper.js;
  * writes the title page, the table of contents and the share-card metadata around the text.

The PDF and the share card are rendered from the built page by scripts/render_paper_assets.js.
"""

import html
import json
import re
import sys
from datetime import datetime
from pathlib import Path

import markdown
from latex2mathml.converter import convert as tex_to_mathml

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "docs" / "whitepaper.md"
OUT = ROOT / "site" / "paper" / "index.html"
SITE = "https://tesseract.kshot.tech/"
REPO = "https://github.com/Kshot3000/Tesseract"

# Bump when paper.css or paper.js change, so browsers fetch the new files.
ASSET_VERSION = "8"

LABELS = {
    "proven": "Proven",
    "cited": "Cited",
    "measured": "Measured",
    "estimate": "Estimate",
    "conjectured": "Conjectured",
    "gap": "Gap",
}

# Figures: (number assigned in order of appearance), title, caption, accessible description.
FIGURES = {
    "ivrf": (
        "Leader election with the indexed VRF",
        "A pool commits to one secret per slot with a Merkle root <i>C</i>, registered on chain on "
        "the intended schedule before a fresh epoch nonce &eta;; section 6.3 records an empty-window exception. When &eta; arrives, each slot's leader value is a hash of "
        "<i>C</i>, the slot's secret and &eta;. Slots under the stake threshold win, and a winner proves it "
        "by opening one leaf and its path. Each loop draws a new nonce, so a new set of slots wins.",
        "Animation: sixteen slot secrets are hashed up a Merkle tree into a commitment. A nonce "
        "arrives, each slot gets a leader value shown as a bar, the bars under a threshold line light "
        "up as leader slots, and one of them reveals its Merkle path to the root.",
    ),
    "kes": (
        "Forward-secure block signing with the hash KES",
        "Each slot has its own one-time WOTS+ key, signed into a period tree. Moving to the next period "
        "replaces the seed with its hash and erases the old one, so a thief who takes the key today "
        "cannot sign for a slot that has passed.",
        "Animation: a row of period seeds linked by hash arrows. Within the current period a cursor "
        "signs one slot after another; at each period change the old seed is erased. Then an attacker "
        "steals the current key and tries to sign an old slot, which fails because its seed is gone.",
    ),
    "migration": (
        "Migration and the checkpoint",
        "Blocks move from the classical era (Ed25519) through the hybrid era (Ed25519 and a "
        "post-quantum signature, both required) to post-quantum only. A quantum adversary can forge "
        "classical-era history, so the cutover names a checkpoint; a rewritten history cannot match it.",
        "Animation: a chain of blocks crosses three coloured eras. A checkpoint flag stands at the "
        "cutover. A forged branch splits off in the classical era and is rejected at the checkpoint.",
    ),
    "telescope": (
        "An ALBA Telescope certificate",
        "Seats fall into hash bins on a ring. A proof is a chain: each hash points to a bin, a seat from "
        "that bin extends the chain, and after <i>u</i> hops a final filter must pass. With many honest "
        "votes a chain is easy to find; with at most <i>n<sub>f</sub></i> it dead-ends.",
        "Animation: dots for committee seats sit in bins around a ring. A glowing chain hops from bin to "
        "bin until a check mark appears. In alternate loops most seats are missing, and the chain "
        "reaches an empty bin and fails.",
    ),
    "sizes": (
        "Certificate size for a 500-seat committee",
        "Measured bytes for one certificate proving more than 300 of 450 honest votes. The dashed line "
        "is the cited size of the Lemur lattice multisignature at 1,024 signers.",
        "Bar chart: every vote 634 KB, ALBA lottery 376 KB, Telescope 260 KB, Telescope over short "
        "votes 134 KB; a dashed reference at 190 KB for Lemur.",
    ),
    "finality": (
        "Finality under a network split",
        "The adversary splits honest stake 4 to 5 and votes for both branches. A branch is finalized "
        "when its votes pass two thirds of stake. Drag the slider: below 40% adversarial stake only one "
        "branch can finalize; above it both do, which is the safety violation measured in section 8.5.",
        "Interactive animation: a chain forks into two branches. Vote particles fly from two groups of "
        "honest pools and from a red adversary to each branch. Two meters show each branch's support "
        "against a two-thirds line. A slider sets the adversary's stake.",
    ),
    "lam": (
        "Withholding planned from the adversary's own schedule",
        "Top: once the epoch nonce is fixed, the adversary (red) knows its own leader slots, plans a "
        "segment where they outnumber the honest blocks it expects, withholds inside it and releases "
        "at its end, displacing honest blocks. Bottom: measured share of the final chain over three "
        "seeds per stake, against the private-chain attacker; common prefix held in all 18 runs.",
        "Animation: a strip of slots with the adversary's slots marked in red ahead of time. A cursor "
        "sweeps the epoch; honest blocks join the chain, the adversary's blocks inside a shaded segment "
        "drop to a withheld row, then rise together and replace two honest blocks. Below, a chart of "
        "chain share against stake: lookahead-aware points sit on or just above the share-equals-stake "
        "line at 5%, 20% and 30%, private-chain points mostly at zero.",
    ),
    "rollup": (
        "How a false batch falls",
        "Payments are collected into batches and posted to Cardano. Here batch 42 claims a balance that "
        "is not there. A watcher posts a notice, waits an hour, then sends the proof. The contract runs "
        "that one step again, reverts the batch and splits the bond: half to the watcher, half kept for "
        "good. Batch 41 is untouched and becomes final.",
        "Animation: payments fly from wallets to a sequencer, which posts two batches to a contract on "
        "Cardano. The second batch is false. A watcher spots it, posts a notice, and after an hour sends a "
        "fraud proof. The batch is crossed out and the 100 ada bond splits into two halves.",
    ),
    "capacity": (
        "One Cardano transaction, three ways to fill it",
        "Each dot is one transfer, and each square is one transaction of at most 16,384 bytes. Posting "
        "every ML-DSA-44 signature with its key would leave room for about four (an estimate). The first version left "
        "signatures out and held 280. Sharing one state root between up to six records brought it to 820 (measured).",
        "Three squares of dots at the same scale: about 4 transfers with every signature posted, 280 in "
        "the first version, and 820 now.",
    ),
    "bridge": (
        "The round trip that ran on both test networks",
        "Five test ada leave the layer 2 for Midnight and four come back, while the ada itself stays "
        "locked on Cardano until the last step. Each crossing needs two of three attestors, which is the "
        "part that has to be trusted.",
        "Animation: three columns for Cardano, the layer 2 and Midnight. A token worth 5 passes three "
        "attestors, two of whom agree, and arrives on Midnight. A token worth 4 comes back the same way "
        "and is then paid out on Cardano. One stays on Midnight.",
    ),
}


def protect_math(src):
    """Swap TeX for placeholders so Markdown cannot touch underscores or backslashes."""
    store = []

    def keep(tex, display):
        store.append(tex_to_mathml(tex.strip(), display="block" if display else "inline"))
        return f"MATHPH{len(store) - 1:04d}{'D' if display else 'I'}X"

    src = re.sub(r"\$\$(.+?)\$\$", lambda m: keep(m.group(1), True), src, flags=re.S)
    src = re.sub(r"(?<![\\$])\$([^$]+?)\$", lambda m: keep(m.group(1).replace("\n", " "), False), src)
    return src, store


def restore_math(body, store):
    body = re.sub(
        r"<p>MATHPH(\d{4})DX</p>",
        lambda m: f'<div class="math-display">{store[int(m.group(1))]}</div>',
        body,
    )
    return re.sub(r"MATHPH(\d{4})[DI]X", lambda m: store[int(m.group(1))], body)


def label_html(inner):
    """'Proven, classical ROM' -> label pill and note. None if inner is not a claim label."""
    text = html.unescape(re.sub(r"<[^>]+>", "", inner)).strip()
    first = re.split(r"[ ,]", text, maxsplit=1)[0]
    key = first.lower()
    if key not in LABELS:
        return None
    rest = text[len(first):].strip(" ,")
    note = f'<span class="lbl-note">{html.escape(rest)}</span>' if rest else ""
    return f'<span class="lbl {key}">{LABELS[key]}</span>{note}'


def style_labels(body):
    # **[Proven ...]** in running text.
    def strong(m):
        out = label_html(m.group(1))
        return f'<span class="claim">{out}</span>' if out else m.group(0)

    body = re.sub(r"<strong>\[([^\]<]+)\]</strong>", strong, body)

    # Labels inside a bold lead-in: **Completeness [Measured].**
    def lead(m):
        inner = m.group(1)

        def br(b):
            out = label_html(b.group(1))
            return f'</strong><span class="claim">{out}</span><strong>' if out else b.group(0)

        inner = re.sub(r"\s*\[([^\]<]+)\]", br, inner)
        return re.sub(r"<strong>[.\s]*</strong>", "", f"<strong>{inner}</strong>")

    body = re.sub(r"<strong>([^<]*?\[[^\]<]+\][^<]*)</strong>", lead, body)

    # [Measured] / [SPEC §5] in headings.
    def heading(m):
        tag, attrs, text = m.group(1), m.group(2), m.group(3)

        def br(b):
            inner = b.group(1)
            if inner.startswith("SPEC") or inner.startswith("PR"):
                return f'<span class="ref">{inner}</span>'
            out = label_html(inner)
            return f'<span class="claim">{out}</span>' if out else b.group(0)

        text = re.sub(r"\[([^\]]+)\]", br, text)
        return f"<{tag}{attrs}>{text}</{tag}>"

    body = re.sub(r"<(h[23])([^>]*)>(.*?)</\1>", heading, body)

    # Theorem-like paragraphs and proofs.
    body = re.sub(
        r"<p><strong>((?:Lemma|Theorem|Proposition|Conjecture) \d+[^<]*)</strong>",
        lambda m: '<p class="thm"><strong>' + m.group(1) + "</strong>",
        body,
    )
    body = re.sub(r"<p><em>(Proof[^<]*|Sketch\.|Proof for[^<]*)</em>", r'<p class="proof"><em>\1</em>', body)
    body = body.replace("∎", '<span class="qed" aria-label="end of proof">∎</span>')
    return body


def style_claim_register(body, heading_id="14-claim-register", key_phrase="open proof"):
    """Label cells of the claim register become pills; returns (body, counts)."""
    counts = {k: 0 for k in LABELS}
    m = re.search(rf'(<h2 id="{heading_id}">.*?</h2>\s*<table>)(.*?)(</table>)', body, re.S)
    if not m:
        sys.exit("claim register not found")
    table = m.group(2)

    def row(r):
        cells = re.findall(r"<td>(.*?)</td>", r.group(0), re.S)
        if len(cells) != 3:
            return r.group(0)
        num, claim, lab = cells
        plain = re.sub(r"<[^>]+>", "", lab)
        first = re.split(r"[ ,(/]", plain.strip(), maxsplit=1)[0].lower()
        if first not in counts:
            sys.exit(f"claim {num}: unknown label {plain!r}")
        counts[first] += 1
        rest = plain.strip()[len(first):].strip(" ,")
        note = f'<span class="lbl-note">{rest}</span>' if rest else ""
        key = ' class="key"' if key_phrase in plain else ""
        return (
            f'<tr data-k="{first}"{key}><td class="num">{num}</td><td>{claim}</td>'
            f'<td><span class="lbl {first}">{LABELS[first]}</span>{note}</td></tr>'
        )

    table = re.sub(r"<tr>\s*<td>.*?</tr>", row, table, flags=re.S)
    filters = "".join(
        f'<button type="button" class="chip" data-f="{k}" aria-pressed="false">{LABELS[k]} '
        f"<span>{n}</span></button>"
        for k, n in counts.items()
        if n
    )
    total = sum(counts.values())
    bar = "".join(
        f'<span class="t-{k}" style="flex:{n}" title="{LABELS[k]}: {n}"></span>' for k, n in counts.items() if n
    )
    lead = (
        f'<div class="tally" role="img" aria-label="'
        + ", ".join(f"{n} {LABELS[k].lower()}" for k, n in counts.items() if n)
        + f'">{bar}</div>'
        f'<div class="filters" role="group" aria-label="Filter claims by label">'
        f'<button type="button" class="chip on" data-f="all" aria-pressed="true">All <span>{total}</span></button>'
        f"{filters}</div>"
    )
    new = m.group(1).replace("<table>", lead + '<div class="table-wrap"><table class="register" id="register">')
    body = body[: m.start()] + new + table + "</table></div>" + body[m.end():]
    return body, counts


def figures(body):
    n = [0]

    def fig(m):
        name = m.group(1)
        if name not in FIGURES:
            sys.exit(f"unknown figure {name}")
        title, caption, alt = FIGURES[name]
        n[0] += 1
        controls = ""
        if name == "finality":
            controls = (
                '<div class="fig-controls"><label for="adv">Adversary stake</label>'
                '<input id="adv" type="range" min="0" max="50" step="1" value="30" '
                'aria-describedby="adv-out"><output id="adv-out" for="adv">30%</output></div>'
            )
        return (
            f'<figure class="fig" data-fig="{name}" id="fig-{name}">'
            f'<div class="fig-stage"><canvas role="img" aria-label="{html.escape(alt)}"></canvas>'
            f'<button type="button" class="fig-play" aria-label="Pause animation" title="Pause">'
            f'<span aria-hidden="true"></span></button></div>{controls}'
            f'<figcaption><b>Fig. {n[0] + 1}.</b> <span class="fig-title">{title}.</span> {caption}</figcaption>'
            f"</figure>"
        )

    return re.sub(r"<!-- fig:(\w+) -->", fig, body)


def ledger_html(src):
    """The '## Since draft x' table becomes the before-and-now page that follows the cover."""
    m = re.search(r"^## (Since draft [\d.]+)\n\n((?:\|.*\n)+)", src, re.M)
    if not m:
        sys.exit("no 'Since draft' table found")
    rows = [[c.strip() for c in line.strip().strip("|").split("|")] for line in m.group(2).splitlines()]
    head, body = rows[0], rows[2:]
    out = []
    for what, then, now, where in body:
        # A number leads the row; an unchanged row says so instead of showing progress.
        kind = "same" if then == now else "new"
        num = " num" if re.fullmatch(r"[\d,.]+", now) else ""
        link = re.sub(r"\[([^\]]+)\]\(([^)]+)\)", r'<a href="\2">\1</a>', where)
        out.append(
            f'<tr class="{kind}"><th scope="row">{html.escape(what)}</th>'
            f'<td class="then" data-l="{html.escape(head[1])}">{html.escape(then)}</td>'
            f'<td class="now{num}" data-l="{html.escape(head[2])}">{html.escape(now)}</td>'
            f'<td class="at">{link}</td></tr>'
        )
    cols = "".join(f'<th scope="col">{html.escape(c)}</th>' for c in head)
    return m.group(1), f'<table class="ledger"><thead><tr>{cols}</tr></thead><tbody>{"".join(out)}</tbody></table>'


def wrap_tables(body):
    return re.sub(r"(?<!table-wrap\">)<table>(.*?)</table>", r'<div class="table-wrap"><table>\1</table></div>', body, flags=re.S)


def toc_html(tokens):
    items = []
    for t in tokens:
        if t["level"] != 2:
            continue
        name = re.sub(r"\s*\[[^\]]*\]", "", html.unescape(t["name"]))
        num, _, rest = name.partition(" ")
        if not num.rstrip(".").isdigit():
            num, rest = "", name
        sub = "".join(
            f'<li><a href="#{c["id"]}">{html.escape(re.sub(r"\s*\[[^\]]*\]", "", html.unescape(c["name"])))}</a></li>'
            for c in t["children"]
        )
        items.append(
            f'<li><a href="#{t["id"]}"><span class="toc-n">{num.rstrip(".")}</span>{html.escape(rest)}</a>'
            + (f"<ol>{sub}</ol>" if sub else "")
            + "</li>"
        )
    return "<ol>" + "".join(items) + "</ol>"


def main():
    src = SRC.read_text(encoding="utf-8")
    title = re.search(r"^# (.+)$", src, re.M).group(1).strip()
    meta = re.search(r"^White paper, draft ([\d.]+), ([^.]+)\. (.+)$", src, re.M)
    version, date, status = meta.group(1), meta.group(2), meta.group(3)
    changes = re.search(r"^(Draft [\d.]+ .+?)\n\n", src, re.M | re.S).group(1)
    abstract = re.search(r"^## Abstract\n\n(.+?)\n## ", src, re.M | re.S).group(1)

    # The body starts at section 1; title page and abstract are laid out by the template.
    body_md = src[src.index("## 1. "):]
    body_md, store = protect_math(body_md)
    md = markdown.Markdown(extensions=["tables", "toc", "fenced_code", "sane_lists"], extension_configs={"toc": {"toc_depth": "2-3"}})
    body = md.convert(body_md)
    tokens = md.toc_tokens
    body = restore_math(body, store)
    body, counts = style_claim_register(body)
    body = style_labels(body)
    body = figures(body)
    body = wrap_tables(body)
    body = body.replace("<a href=\"", "<a href=\"")  # keep links as written

    def inline(text):
        t, st = protect_math(text)
        return restore_math(markdown.markdown(t), st)

    abstract_html = inline(abstract)
    since, ledger = ledger_html(src)
    # "Draft x solves ...:" then "- " items: a lead line and a checked list.
    lead, *items = re.split(r"\n- ", changes)
    changes_html = inline(lead)
    if items:
        lis = "".join(f"<li>{inline(' '.join(i.split()))[3:-4]}</li>" for i in items)
        changes_html += f'<ul class="solved">{lis}</ul>'

    words = len(re.sub(r"<[^>]+>", " ", body).split()) + len(abstract.split())
    minutes = round(words / 230)
    total = sum(counts.values())
    pdf = f"tesseract-whitepaper-draft-{version}.pdf"

    desc = (
        f"Draft {version} of the Tesseract white paper: Ouroboros Praos with hash-based post-quantum leader "
        "election, block signing and cold keys, and a layer 2 for Cardano and Midnight that has run on both "
        "test networks. Research only: not audited, and all four Praos proof gaps remain open."
    )
    short_title = "Tesseract white paper: post-quantum Ouroboros and a layer 2 for Cardano and Midnight"
    ld = {
        "@context": "https://schema.org",
        "@type": "ScholarlyArticle",
        "headline": title,
        "version": version,
        "datePublished": "2026-12-09",
        "dateModified": datetime.strptime(date, "%d %B %Y").date().isoformat(),
        "description": desc,
        "url": SITE + "paper/",
        "image": SITE + "paper/card.png",
        "isPartOf": {"@type": "WebSite", "name": "Tesseract", "url": SITE},
        "codeRepository": REPO,
        "author": {"@type": "Organization", "name": "Tesseract contributors", "url": REPO},
    }

    stats = [
        ("1,598 B", "post-quantum block header, 30% smaller", "#81-headers-measured"),
        ("820", "transfers in one Cardano transaction, on a test network", "#123-what-fits-in-a-batch-measured"),
        (f"{total}", "claims, each with its evidence label", "#14-claim-register"),
        ("4", "Praos proof gaps, still open", "#63-proof-strategy"),
    ]
    stats_html = "".join(
        f'<a class="stat" href="{h}"><b>{v}</b><span>{t}</span></a>' for v, t, h in stats
    )
    legend = "".join(
        f'<li><span class="lbl {k}">{LABELS[k]}</span></li>' for k in LABELS
    )

    page = TEMPLATE.format(
        title=html.escape(title),
        h1=html.escape(title).replace("Post-Quantum", "Post&#8209;Quantum").replace(": ", ":<br>", 1),
        short_title=html.escape(short_title),
        desc=html.escape(desc),
        site=SITE,
        repo=REPO,
        version=version,
        date=html.escape(date),
        status=html.escape(status),
        changes=changes_html,
        since=html.escape(since),
        ledger=ledger,
        modified=datetime.strptime(date, "%d %B %Y").date().isoformat(),
        abstract=abstract_html,
        toc=toc_html(tokens),
        body=body,
        minutes=minutes,
        pdf=pdf,
        v=ASSET_VERSION,
        stats=stats_html,
        legend=legend,
        ld=json.dumps(ld, ensure_ascii=False),
        bibtex=html.escape(
            "@misc{tesseract2026,\n"
            f"  title  = {{{title}}},\n"
            "  author = {{Tesseract contributors}},\n"
            f"  note   = {{White paper, draft {version}. Research prototype, not audited}},\n"
            "  year   = {2026},\n"
            f"  url    = {{{SITE}paper/}}\n"
            "}"
        ),
    )
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(page, encoding="utf-8")

    # The old address keeps working.
    (ROOT / "site" / "whitepaper.html").write_text(REDIRECT.format(site=SITE), encoding="utf-8")
    print(f"wrote {OUT.relative_to(ROOT)}: draft {version}, {total} claims {counts}, ~{minutes} min read")


TEMPLATE = """<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<meta name="description" content="{desc}">
<meta name="claude:search" content="The Tesseract white paper as its own website: a long-form research paper on post-quantum Ouroboros consensus with animated figures (a turning tesseract, iVRF leader election, hash KES forward security, the migration checkpoint, an ALBA Telescope certificate, an interactive finality split, a lookahead withholding attack, and a layer 2 with its fraud proof, batch capacity and Midnight round trip), labelled claims and a printable PDF.">
<link rel="canonical" href="{site}paper/">
<meta name="theme-color" content="#1d2bd8">
<meta property="og:type" content="article">
<meta property="og:site_name" content="Tesseract">
<meta property="og:title" content="{short_title}">
<meta property="og:description" content="{desc}">
<meta property="og:url" content="{site}paper/">
<meta property="og:image" content="{site}paper/card.png">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="Tesseract white paper, draft {version}: a fine-line tesseract beside the title, with the paper's key figures.">
<meta property="article:published_time" content="2026-12-09">
<meta property="article:modified_time" content="{modified}">
<meta name="twitter:card" content="summary_large_image">
<meta name="twitter:title" content="{short_title}">
<meta name="twitter:description" content="{desc}">
<meta name="twitter:image" content="{site}paper/card.png">
<link rel="icon" href="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32' fill='none' stroke='%231d2bd8' stroke-width='2'%3E%3Crect x='3' y='3' width='26' height='26' rx='2'/%3E%3Crect x='10' y='10' width='12' height='12' rx='1'/%3E%3Cpath d='M3 3l7 7M29 3l-7 7M3 29l7-7M29 29l-7-7'/%3E%3C/svg%3E">
<link rel="preconnect" href="https://fonts.googleapis.com">
<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
<link href="https://fonts.googleapis.com/css2?family=Inter:wght@400;500;600&family=JetBrains+Mono:wght@400;500&family=Spectral:ital,wght@0,300;0,400;0,500;0,600;1,400&display=swap" rel="stylesheet">
<link rel="stylesheet" href="paper.css?v={v}">
<script>try{{var t=localStorage.getItem('tesseract-theme');if(t)document.documentElement.dataset.theme=t}}catch(e){{}}</script>
<script type="application/ld+json">{ld}</script>
</head>
<body>
<a class="skip" href="#paper">Skip to the paper</a>
<div class="progress" aria-hidden="true"><span></span></div>
<header class="bar">
  <div class="bar-in">
    <a class="brand" href="../" aria-label="Tesseract project site">
      <svg viewBox="0 0 32 32" width="24" height="24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.6"><rect x="3" y="3" width="26" height="26" rx="2"/><rect x="10" y="10" width="12" height="12" rx="1" class="bi"/><path d="M3 3l7 7M29 3l-7 7M3 29l7-7M29 29l-7-7" class="bi"/></svg>
      <span>Tesseract</span>
    </a>
    <span class="bar-title" aria-hidden="true">White paper <em>draft {version}</em></span>
    <span class="bar-sec" aria-live="off"></span>
    <nav class="bar-links" aria-label="Paper">
      <button type="button" class="toc-btn" aria-expanded="false" aria-controls="toc">Contents</button>
      <a href="{pdf}">PDF</a>
      <a href="{repo}">Code</a>
      <a href="../" class="nl-x">Project site</a>
      <button type="button" class="theme" aria-label="Switch colour theme" title="Theme"><span aria-hidden="true"></span></button>
    </nav>
  </div>
</header>

<main id="top">
<section class="cover-band"><div class="cover deep">
  <figure class="cover-fig"><canvas id="hero" role="img" aria-label="A tesseract, the four-dimensional cube, turning slowly. Drag to turn it."></canvas>
    <figcaption><b>Fig. 1.</b> A tesseract turning in four dimensions. Drag to turn it.</figcaption></figure>
  <div class="cover-text">
    <p class="kicker"><span>White paper</span><span>Draft {version}</span><span>{date}</span></p>
    <h1>{h1}</h1>
    <p class="dek">Ouroboros Praos keeps its structure. Its elliptic-curve VRF, block signatures, cold keys and committee votes are replaced by constructions whose security rests on hash functions alone. Beside it, a layer 2 prototype brings post-quantum payments to the Cardano and Midnight test networks.</p>
    <p class="status"><b>{status}</b> Lemma 2 is under repair, the hand-written hash KES still needs an exact-construction proof or audit, and all four iVRF-to-Praos proof gaps remain open.</p>
    <div class="cover-cta">
      <a class="btn primary" href="#abstract">Read the paper <span aria-hidden="true">&darr;</span></a>
      <a class="btn" href="{pdf}">Download PDF</a>
      <a class="btn ghost" href="../">Project site</a>
    </div>
    <p class="meta">About {minutes} minutes to read &middot; <a href="{repo}/blob/main/docs/whitepaper.md">Source</a> &middot; <a href="#cite">Cite</a></p>
  </div>
  <div class="stats">{stats}</div>
</div></section>

<section class="since" id="since" aria-labelledby="since-h">
  <div class="since-in">
    <h2 id="since-h">{since}</h2>
    {ledger}
  </div>
</section>

<div class="layout">
  <aside class="toc" id="toc" aria-label="Contents">
    <p class="toc-h">Contents</p>
    <nav>{toc}</nav>
    <p class="toc-foot"><a href="{pdf}">PDF</a> &middot; <a href="../">Project site</a></p>
  </aside>
  <article class="paper" id="paper">
    <section class="abstract" id="abstract" aria-labelledby="abstract-h">
      <h2 id="abstract-h">Abstract</h2>
      {abstract}
    </section>
    <aside class="news" aria-label="What changed in this draft">
      <p class="news-h">New in draft {version}</p>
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
    <p><b>Tesseract</b> is a research prototype. Not audited, not for production, and not a proposal from Cardano or Midnight. Every number on this page comes from the repository.</p>
    <p><a href="../">Project site</a> &middot; <a href="{repo}">Repository</a> &middot; <a href="{pdf}">PDF</a> &middot; <a href="#top">Back to top</a></p>
  </div>
</footer>
<script src="paper.js?v={v}" defer></script>
</body>
</html>
"""

REDIRECT = """<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>Tesseract white paper</title>
<link rel="canonical" href="{site}paper/">
<meta http-equiv="refresh" content="0; url=paper/">
<meta property="og:title" content="Tesseract white paper: post-quantum Ouroboros for Cardano and Midnight">
<meta property="og:image" content="{site}paper/card.png">
<meta name="twitter:card" content="summary_large_image">
<script>location.replace('paper/' + location.hash)</script>
</head>
<body><p>The white paper has moved to <a href="paper/">its own site</a>.</p></body>
</html>
"""

if __name__ == "__main__":
    main()
