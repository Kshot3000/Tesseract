#!/usr/bin/env python3
"""Check that published benchmark numbers match the raw results.

Every figure in the docs should be traceable to a raw file in bench/results/.
This script recomputes what it can and fails on any mismatch, so a stale
table or a hand-edited number cannot slip through review. The pattern comes
from UMBRA's scripts/verify_quantum_resistance.py.

Checks:
  1. bench/results/cert-model.md is exactly what bench/model/cert_size.py
     prints for bench/results/xeon-4core.json.
  2. Every row of bench/results/xeon-4core.md matches the JSON.
  3. Every row of the measured table in docs/signature-choice.md matches
     the JSON (after removing thousands separators and annotations).
  4. Header sizes in docs/SPEC.md §6, docs/whitepaper.md §8.1 and the
     site's bar chart match bench/results/header-sizes.md (forged headers).

Run from the repository root:  python3 scripts/check_evidence.py
"""
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RAW = ROOT / "bench/results/xeon-4core.json"
FAILS = []


def fail(msg):
    FAILS.append(msg)


def num(cell):
    """First number in a table cell: '1,312' -> 1312.0, '666 typ. (752 max)' -> 666."""
    m = re.search(r"-?[\d,]+(?:\.\d+)?", cell)
    return float(m.group(0).replace(",", "")) if m else None


def close(doc, raw, cell):
    """A doc number matches if it equals the raw value at the precision shown."""
    if doc is None:
        return False
    decimals = len(cell.split(".")[1]) if re.search(r"\d\.\d", cell) else 0
    return abs(doc - raw) <= 0.5 * 10 ** -decimals + 1e-9


def table_rows(text, header_marker):
    """Body rows of every Markdown table whose header row contains header_marker."""
    in_table = False
    for line in text.splitlines():
        if not line.startswith("|"):
            in_table = False
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if line.startswith("|---"):
            continue
        if not in_table:
            in_table = True
            wanted = header_marker in line
            continue
        if wanted:
            yield cells


def scheme_key(name):
    """Match doc scheme labels to JSON labels by their leading token."""
    return name.split(" (")[0].strip()


def check_cert_model():
    out = subprocess.run(
        [sys.executable, "-I", str(ROOT / "bench/model/cert_size.py"), str(RAW)],
        capture_output=True, text=True, check=True,
    ).stdout
    committed = (ROOT / "bench/results/cert-model.md").read_text()
    if out != committed:
        fail("bench/results/cert-model.md is stale: re-run bench/model/cert_size.py")


def where(path):
    try:
        return path.relative_to(ROOT)
    except ValueError:
        return path


def check_table(path, rows, columns):
    """columns: list of (column index, JSON field) pairs to compare.

    Rows are accounted for by scheme identity, never by count (issue
    #240): with a counter, deleting one scheme and duplicating another
    verbatim kept the total and passed, and a row naming a scheme the
    raw results do not contain was skipped, so invented numbers in a
    published measured table were never examined.
    """
    by_key = {}
    for r in rows:
        key = scheme_key(r["scheme"])
        if key in by_key:
            fail(f"raw results: duplicate scheme {key!r}")
        by_key[key] = r
    seen = set()
    for cells in table_rows(path.read_text(), "NIST level"):
        key = scheme_key(cells[0])
        r = by_key.get(key)
        if r is None:
            fail(f"{where(path)}: {cells[0]}: scheme not in the raw results")
            continue
        if key in seen:
            fail(f"{where(path)}: {cells[0]}: duplicate row")
            continue
        seen.add(key)
        if len(cells) <= max(idx for idx, _ in columns):
            fail(f"{where(path)}: {cells[0]}: row has {len(cells)} cells, too few to check")
            continue
        for idx, field in columns:
            cell = cells[idx]
            raw = r[field]
            # Falcon rows quote the typical size first and the raw maximum in brackets.
            if "max" in cell:
                m = re.search(r"\(([\d,]+) max\)", cell)
                if m is None:
                    fail(f"{where(path)}: {cells[0]} {field}: malformed maximum {cell!r}")
                    continue
                cell = m.group(1)
            if not close(num(cell), raw, cell):
                fail(f"{where(path)}: {cells[0]} {field}: doc {cells[idx]!r}, raw {raw}")
    for key in sorted(by_key.keys() - seen):
        fail(f"{where(path)}: {key}: raw scheme missing from the table")


HEADERS = ROOT / "bench/results/header-sizes.md"


def header_kind(label):
    """('anchored'|'hash'|'mldsa', 'PqOnly'|'Hybrid') from a doc or site row label."""
    low = label.lower()
    kes = "anchored" if "anchored" in low else "mldsa" if "ml-dsa" in low else "hash" if "hash" in low else None
    era = "Hybrid" if "hybrid" in low else "PqOnly" if "pq-only" in low else None
    return kes, era


def check_header_sizes():
    raw = {}
    names = {"HashAnchored": "anchored", "HashWots": "hash", "MlDsa44": "mldsa"}
    for m in re.finditer(r"(\w+), (PqOnly|Hybrid)\s+scheme 0x[0-9a-f]{2}\s+(\d+) B", HEADERS.read_text()):
        raw[(names[m.group(1)], m.group(2))] = int(m.group(3))
    if len(raw) != 6:
        fail(f"{HEADERS.relative_to(ROOT)}: expected 6 forged header sizes, found {len(raw)}")
        return 0
    checked = set()

    def check(where, kind, cell):
        if kind not in raw:
            return
        if num(cell) != raw[kind]:
            fail(f"{where}: {kind} header: doc {cell!r}, raw {raw[kind]}")
        checked.add((where, kind))

    spec = ROOT / "docs/SPEC.md"
    for cells in table_rows(spec.read_text(), "| KES | PQ-only |"):
        kes, _ = header_kind(cells[0])
        check("docs/SPEC.md", (kes, "PqOnly"), cells[1])
        check("docs/SPEC.md", (kes, "Hybrid"), cells[2])
    paper = ROOT / "docs/whitepaper.md"
    for cells in table_rows(paper.read_text(), "Header bytes"):
        check("docs/whitepaper.md", header_kind(cells[0]), cells[1])
    site = (ROOT / "site/index.html").read_text()
    for m in re.finditer(r'<span class="bar-name">([^<]*(?:KES|anchored)[^<]*)</span>.*?<span class="bar-val">([\d,]+)</span>', site):
        check("site/index.html", header_kind(m.group(1)), m.group(2))
    for where in ("docs/SPEC.md", "docs/whitepaper.md", "site/index.html"):
        n = sum(1 for w, _ in checked if w == where)
        if n != 6:
            fail(f"{where}: {n} of 6 forged header sizes found in its table")
    return len(checked)


def main():
    rows = json.loads(RAW.read_text())
    check_cert_model()
    measured = [(2, "pk_bytes"), (3, "sig_bytes"), (5, "sign_us"),
                (6, "verify_us"), (7, "par_verify_per_s")]
    check_table(ROOT / "bench/results/xeon-4core.md", rows, [(1, "nist_level"), (4, "keygen_us")] + measured)
    # signature-choice.md rounds keygen for slow schemes and labels levels by hand,
    # so it is checked on the columns it quotes exactly.
    check_table(ROOT / "docs/signature-choice.md", rows, measured)
    headers = check_header_sizes()
    if FAILS:
        print("FAIL")
        for f in FAILS:
            print("  " + f)
        sys.exit(1)
    print(f"PASS: {len(rows)} schemes checked in 3 published tables; {headers} header sizes in 3 places")


if __name__ == "__main__":
    main()
