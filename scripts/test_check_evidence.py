#!/usr/bin/env python3
"""Regression tests for check_evidence row accounting (issues #240, #243, #407).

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
import shutil
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
_spec = importlib.util.spec_from_file_location("check_evidence", ROOT / "scripts/check_evidence.py")
ce = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(ce)

ROWS = json.loads((ROOT / "bench/results/xeon-4core.json").read_text())
COLUMNS = ce.COLUMNS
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


DOC = (ROOT / "docs/signature-choice.md").read_text()


def check_doc(text):
    ce.FAILS.clear()
    with tempfile.TemporaryDirectory() as d:
        p = Path(d) / "signature-choice.md"
        p.write_text(text)
        ce.check_table(p, ROWS, COLUMNS, annotated=True)
    return list(ce.FAILS)


class SignatureChoiceAnnotations(unittest.TestCase):
    """Issue #407: keygen, hand-written NIST labels and Falcon typical
    sizes in docs/signature-choice.md used to be skipped entirely."""

    def assertMutationFails(self, old, new, needle):
        self.assertIn(old, DOC)
        fails = check_doc(DOC.replace(old, new, 1))
        self.assertTrue(any(needle in f for f in fails), (old, fails))

    def test_unmutated_doc_passes(self):
        self.assertEqual(check_doc(DOC), [])

    def test_hand_edited_keygen_fails(self):
        self.assertMutationFails("| ML-DSA-44 | 2 | 1,312 | 2,420 | 40.5 |",
                                 "| ML-DSA-44 | 2 | 1,312 | 2,420 | 99999 |",
                                 "keygen_us")
        # A rounded slow scheme is checked too, at the precision shown.
        self.assertMutationFails("| 810,283 per epoch |", "| 810,284 per epoch |",
                                 "keygen_us")

    def test_nist_labels_are_exact(self):
        for old, new in [
                ("| ML-DSA-44 | 2 |", "| ML-DSA-44 | 5 |"),
                ("| ML-DSA-44 | 2 |", "| ML-DSA-44 | – |"),
                ("| ML-DSA-44 | 2 |", "| ML-DSA-44 | 2* |"),
                ("| 1* |", "| 5* |"),
                ("| 1* |", "| 1 |"),
                ("| Ed25519 (today's Cardano, not PQ) | – |",
                 "| Ed25519 (today's Cardano, not PQ) | 5 |"),
                ("| Ed25519 (today's Cardano, not PQ) | – |",
                 "| Ed25519 (today's Cardano, not PQ) | 0 |")]:
            with self.subTest(new=new):
                self.assertMutationFails(old, new, "nist_level")

    def test_falcon_typical_and_maximum_both_checked(self):
        self.assertMutationFails("666 typ.", "100 typ.", "TYPICAL_SIG")
        self.assertMutationFails("1,280 typ.", "100 typ.", "TYPICAL_SIG")
        self.assertMutationFails("(752 max)", "(753 max)", "raw 752")
        self.assertMutationFails("666 typ. (752 max)", "752", "malformed")
        # Bare commas are a named failure, not a traceback (issue #278).
        self.assertMutationFails("666 typ. (752 max)", ", typ. (752 max)", "malformed")
        self.assertMutationFails("666 typ. (752 max)", "666 typ. (, max)", "malformed")

    def test_stray_annotation_on_a_plain_scheme_is_refused(self):
        for old, new in [
                ("| ML-DSA-44 | 2 | 1,312 | 2,420 |",
                 "| ML-DSA-44 | 2 | 1,312 | 100 typ. (2,420 max) |"),
                ("| ML-DSA-44 | 2 | 1,312 | 2,420 |",
                 "| ML-DSA-44 | 2 | 1,312 | 2,420 MAX (100 TYP) |"),
                ("| ML-DSA-44 | 2 | 1,312 |",
                 "| ML-DSA-44 | 2 | 1,312 typ. (9999 max) |"),
                ("| 7,130 |", "| 7,130 typ. (99999 max) |"),
                ("| 96,168 |", "| 96,168 typ. (1 max) |")]:
            with self.subTest(new=new):
                self.assertMutationFails(old, new, "unexpected annotation")

    def test_typical_sig_must_be_one_unmutated_literal(self):
        real = (ROOT / "bench/model/cert_size.py").read_text()
        ce.FAILS.clear()
        self.assertEqual(ce.typical_sig(),
                         {"FN-DSA-512 (Falcon)": 666, "FN-DSA-1024 (Falcon)": 1280})
        self.assertEqual(ce.FAILS, [])
        for extra in ['TYPICAL_SIG = {"FN-DSA-512 (Falcon)": 100}\n',
                      'TYPICAL_SIG["FN-DSA-512 (Falcon)"] = 100\n',
                      'TYPICAL_SIG |= {"FN-DSA-512 (Falcon)": 100}\n',
                      'TYPICAL_SIG.update({"FN-DSA-512 (Falcon)": 100})\n']:
            with self.subTest(extra=extra), tempfile.TemporaryDirectory() as d:
                p = Path(d) / "cert_size.py"
                p.write_text(real + "\n" + extra)
                ce.FAILS.clear()
                self.assertEqual(ce.typical_sig(p), {})
                self.assertTrue(any("unmutated" in f for f in ce.FAILS), ce.FAILS)

    def test_plain_table_refuses_the_annotated_form(self):
        lines = [l.replace("| 752 |", "| 666 typ. (752 max) |")
                 if l.startswith("| FN-DSA-512") else l for l in TABLE]
        fails = check(lines)
        self.assertTrue(any("unexpected annotation" in f for f in fails), fails)


HEADER_FILES = ["bench/results/header-sizes.md", "docs/SPEC.md",
                "docs/whitepaper.md", "site/index.html"]
SPEC_HASH = "| Hash KES | 2,280 B (0x03) | 2,344 B (0x02) |"
WP_HASH = "| PQ-only, hash KES | 2,280 | bench |"
SITE_HASH = ('<div class="bar-row"><span class="bar-name">PQ-only, hash KES</span>'
             '<span class="bar-track"><span class="bar" style="width:35.1%"></span></span>'
             '<span class="bar-val">2,280</span></div>')


def check_headers(mutate=None):
    """check_header_sizes over a temp copy of the real inputs (issue #243)."""
    ce.FAILS.clear()
    with tempfile.TemporaryDirectory() as d:
        root = Path(d)
        for f in HEADER_FILES:
            (root / f).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / f, root / f)
        if mutate:
            mutate(root)
        ce.check_header_sizes(root)
    return list(ce.FAILS)


def edited(path, old, new):
    def mutate(root):
        p = root / path
        text = p.read_text()
        assert old in text, (path, old)
        p.write_text(text.replace(old, new, 1))
    return mutate


class HeaderRowAccounting(unittest.TestCase):
    def assertFails(self, mutate, *needles):
        fails = check_headers(mutate)
        for needle in needles:
            self.assertTrue(any(needle in f for f in fails), (needle, fails))

    def test_unmutated_inputs_pass(self):
        self.assertEqual(check_headers(), [])

    def test_spec_unknown_row_is_refused(self):
        self.assertFails(edited("docs/SPEC.md", SPEC_HASH,
                                SPEC_HASH + "\n| Invented KES | 1 B | 2 B |"),
                         "Invented KES", "not in the raw results")

    def test_spec_duplicate_row_is_named(self):
        self.assertFails(edited("docs/SPEC.md", SPEC_HASH, SPEC_HASH + "\n" + SPEC_HASH),
                         "duplicate")

    def test_spec_short_row_fails_instead_of_crashing(self):
        self.assertFails(edited("docs/SPEC.md", SPEC_HASH, "| Hash KES | 2,280 B |"),
                         "too few")

    def test_spec_missing_row_is_named_by_kind(self):
        self.assertFails(edited("docs/SPEC.md", SPEC_HASH + "\n", ""),
                         "('hash', 'PqOnly')", "missing")

    def test_whitepaper_unknown_row_is_refused(self):
        self.assertFails(edited("docs/whitepaper.md", WP_HASH,
                                WP_HASH + "\n| PQ-only, invented KES | 1 | bench |"),
                         "invented KES", "not in the raw results")

    def test_whitepaper_duplicate_and_reference_duplicate_are_named(self):
        self.assertFails(edited("docs/whitepaper.md", WP_HASH, WP_HASH + "\n" + WP_HASH),
                         "duplicate")
        ref = "| Praos today (not PQ) | ~0.9 KB | `docs/ouroboros-pq.md` |"
        self.assertFails(edited("docs/whitepaper.md", ref, ref + "\n" + ref),
                         "duplicate reference")

    def test_whitepaper_short_row_fails_instead_of_crashing(self):
        self.assertFails(edited("docs/whitepaper.md", WP_HASH, "| PQ-only, hash KES |"),
                         "too few")

    def test_site_unknown_bars_are_refused(self):
        for label in ("PQ-only, invented KES", "Invented configuration"):
            bar = (f'<div class="bar-row"><span class="bar-name">{label}</span>'
                   '<span class="bar-track"></span><span class="bar-val">1</span></div>')
            self.assertFails(edited("site/index.html", SITE_HASH, SITE_HASH + "\n" + bar),
                             label, "not in the raw results")

    def test_site_duplicate_bar_is_named(self):
        self.assertFails(edited("site/index.html", SITE_HASH, SITE_HASH + "\n" + SITE_HASH),
                         "duplicate")

    def test_site_malformed_value_is_named(self):
        self.assertFails(edited("site/index.html", '<span class="bar-val">2,280</span>',
                                '<span class="bar-val">abc</span>'),
                         "malformed header size")

    def test_hand_edited_header_number_still_fails(self):
        self.assertFails(edited("docs/SPEC.md", SPEC_HASH, SPEC_HASH.replace("2,280", "2,281")),
                         "raw 2280")

    def test_raw_unknown_scheme_and_era_fail_instead_of_crashing(self):
        self.assertFails(edited("bench/results/header-sizes.md", "MlDsa44, PqOnly",
                                "Invented, PqOnly"), "unknown forged header Invented")
        self.assertFails(lambda r: (r / "bench/results/header-sizes.md").write_text(
            (r / "bench/results/header-sizes.md").read_text()
            + "  HashWots, Weird scheme 0x09 1 B\n"), "unknown forged header HashWots, Weird")

    def test_raw_duplicate_lines_are_named(self):
        def duplicate(root, first):
            p = root / "bench/results/header-sizes.md"
            text = p.read_text()
            line = next(l for l in text.splitlines() if "HashWots, PqOnly" in l)
            p.write_text(text.replace(line, first(line) + "\n" + line, 1))
        self.assertFails(lambda r: duplicate(r, lambda l: l), "duplicate forged header")
        self.assertFails(lambda r: duplicate(r, lambda l: l.replace("2280", "1")),
                         "duplicate forged header")


class Num(unittest.TestCase):
    def test_bare_commas_are_none_not_a_traceback(self):
        # Issue #278 minor: [\d,]+ matched bare commas, float('') crashed.
        self.assertIsNone(ce.num(","))
        self.assertIsNone(ce.num(" ,,, "))
        self.assertEqual(ce.num("1,312"), 1312.0)
        self.assertEqual(ce.num("666 typ. (752 max)"), 666.0)


if __name__ == "__main__":
    unittest.main()
