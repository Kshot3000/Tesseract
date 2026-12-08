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


def check_table(path, rows, columns):
    """columns: list of (column index, JSON field) pairs to compare."""
    by_key = {scheme_key(r["scheme"]): r for r in rows}
    seen = 0
    for cells in table_rows(path.read_text(), "NIST level"):
        r = by_key.get(scheme_key(cells[0]))
        if r is None:
            continue
        seen += 1
        for idx, field in columns:
            cell = cells[idx]
            raw = r[field]
            # Falcon rows quote the typical size first and the raw maximum in brackets.
            if "max" in cell:
                cell = re.search(r"\(([\d,]+) max\)", cell).group(1)
            if not close(num(cell), raw, cell):
                fail(f"{path.relative_to(ROOT)}: {cells[0]} {field}: doc {cells[idx]!r}, raw {raw}")
    if seen < len(rows):
        fail(f"{path.relative_to(ROOT)}: only {seen} of {len(rows)} raw schemes found in the table")


def main():
    rows = json.loads(RAW.read_text())
    check_cert_model()
    measured = [(2, "pk_bytes"), (3, "sig_bytes"), (5, "sign_us"),
                (6, "verify_us"), (7, "par_verify_per_s")]
    check_table(ROOT / "bench/results/xeon-4core.md", rows, [(1, "nist_level"), (4, "keygen_us")] + measured)
    # signature-choice.md rounds keygen for slow schemes and labels levels by hand,
    # so it is checked on the columns it quotes exactly.
    check_table(ROOT / "docs/signature-choice.md", rows, measured)
    if FAILS:
        print("FAIL")
        for f in FAILS:
            print("  " + f)
        sys.exit(1)
    print(f"PASS: {len(rows)} schemes checked in 3 published tables")


if __name__ == "__main__":
    main()
