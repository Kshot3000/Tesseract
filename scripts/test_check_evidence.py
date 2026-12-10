#!/usr/bin/env python3
"""Regression tests for check_evidence.check_table row accounting (issue #240).

The gate's measured-table check used to count rows instead of naming
them: a duplicated scheme masked a deleted one, and a row for a scheme
the raw results do not contain was skipped unexamined. Each mutation
below is applied to a copy of the real published table and checked
against the real raw JSON.

Run from the repository root:
  python3 -m unittest discover -s scripts -p 'test_*.py'
"""
import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
_spec = importlib.util.spec_from_file_location("check_evidence", ROOT / "scripts/check_evidence.py")
ce = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(ce)

ROWS = json.loads((ROOT / "bench/results/xeon-4core.json").read_text())
# The columns main() checks for bench/results/xeon-4core.md.
COLUMNS = [(1, "nist_level"), (4, "keygen_us"), (2, "pk_bytes"), (3, "sig_bytes"),
           (5, "sign_us"), (6, "verify_us"), (7, "par_verify_per_s")]
TABLE = (ROOT / "bench/results/xeon-4core.md").read_text().splitlines()


def check(lines, rows=ROWS):
    ce.FAILS.clear()
    with tempfile.TemporaryDirectory() as d:
        p = Path(d) / "table.md"
        p.write_text("\n".join(lines) + "\n")
        ce.check_table(p, rows, COLUMNS)
    return list(ce.FAILS)


class RowAccounting(unittest.TestCase):
    def test_unmutated_table_passes(self):
        self.assertEqual(check(TABLE), [])

    def test_duplicate_cannot_mask_a_missing_scheme(self):
        lines = [l for l in TABLE if not l.startswith("| ML-DSA-87")]
        lines.append(next(l for l in TABLE if l.startswith("| ML-DSA-44")))
        fails = check(lines)
        self.assertTrue(any("duplicate" in f for f in fails), fails)
        self.assertTrue(any("ML-DSA-87" in f and "missing" in f for f in fails), fails)

    def test_unknown_scheme_row_is_refused(self):
        lines = TABLE + ["| Invented-PQ-9000 | 5 | 32 | 64 | 1.0 | 1.0 | 1.0 | 999999999 |"]
        fails = check(lines)
        self.assertTrue(any("Invented-PQ-9000" in f for f in fails), fails)

    def test_missing_scheme_alone_is_named(self):
        fails = check([l for l in TABLE if not l.startswith("| ML-DSA-87")])
        self.assertTrue(any("ML-DSA-87" in f and "missing" in f for f in fails), fails)

    def test_truncated_row_fails_instead_of_crashing(self):
        lines = ["| ML-DSA-44 | 2 | 1312 |" if l.startswith("| ML-DSA-44") else l
                 for l in TABLE]
        fails = check(lines)
        self.assertTrue(any("ML-DSA-44" in f and "too few" in f for f in fails), fails)

    def test_hand_edited_number_still_fails(self):
        lines = [l.replace("| 2420 |", "| 2421 |") if l.startswith("| ML-DSA-44") else l
                 for l in TABLE]
        fails = check(lines)
        self.assertTrue(any("sig_bytes" in f for f in fails), fails)

    def test_duplicate_raw_scheme_is_refused(self):
        fails = check(TABLE, rows=ROWS + [ROWS[1]])
        self.assertTrue(any("duplicate scheme" in f for f in fails), fails)


if __name__ == "__main__":
    unittest.main()
