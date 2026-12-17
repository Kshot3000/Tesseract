#!/usr/bin/env python3
"""Regression tests for check_evidence row accounting (issues #240, #243, #407, #415, #416, #423, #469, #471, #489, #493, #495, #497, #499).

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
import subprocess
import sys
import tempfile
import time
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
        ce.check_table(p, rows, COLUMNS, ce.XEON_MEASURED_HEADER)
    return list(ce.FAILS)


class RowAccounting(unittest.TestCase):
    def test_unmutated_table_passes(self):
        self.assertEqual(check(TABLE), [])

    def test_unreadable_table_is_named_once(self):
        # Issue #499: the table was read bare, so a missing or
        # undecodable measured table tracebacked; the trailing
        # missing-scheme accounting must not re-name the same cause
        # once per raw scheme.
        with tempfile.TemporaryDirectory() as d:
            d = Path(d)
            bad = d / "bad.md"
            bad.write_bytes(b"\xff\xfe\x00bad")
            for path, header, annotated in [
                    (d / "missing.md", ce.XEON_MEASURED_HEADER, False),
                    (bad, ce.XEON_MEASURED_HEADER, False),
                    (d / "missing.md", ce.SIGNATURE_CHOICE_MEASURED_HEADER,
                     True)]:
                with self.subTest(path=path.name, annotated=annotated):
                    ce.FAILS.clear()
                    ce.check_table(path, ROWS, COLUMNS, header,
                                   annotated=annotated)
                    fails = list(ce.FAILS)
                    self.assertEqual(len(fails), 1, fails)
                    self.assertIn("cannot read document", fails[0])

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
        self.assertTrue(any("ML-DSA-44" in f and "expected 8" in f for f in fails), fails)

    def test_hand_edited_number_still_fails(self):
        lines = [l.replace("| 2420 |", "| 2421 |") if l.startswith("| ML-DSA-44") else l
                 for l in TABLE]
        fails = check(lines)
        self.assertTrue(any("sig_bytes" in f for f in fails), fails)

    def test_column_headings_and_row_width_are_pinned(self):
        # Issue #423: correct positional cells under swapped, re-unit-ed
        # or extended headings are wrong published numbers.
        head = TABLE[0]
        for bad in (head.replace("Sign (µs) | Verify (µs)",
                                 "Verify (µs) | Sign (µs)"),
                    head.replace("Sign (µs)", "Sign (ms)"),
                    head.replace("Verify/s, all 4 cores", "Verify/s, 4 cores"),
                    head + " Extra |"):
            with self.subTest(bad=bad):
                fails = check([bad] + TABLE[1:])
                self.assertTrue(any("measured-table columns" in f for f in fails), fails)
        lines = [l + " 999 |" if l.startswith("| ML-DSA-44") else l for l in TABLE]
        fails = check(lines)
        self.assertTrue(any("ML-DSA-44" in f and "expected 8" in f for f in fails), fails)

    def test_duplicate_raw_scheme_is_refused(self):
        fails = check(TABLE, rows=ROWS + [ROWS[1]])
        self.assertTrue(any("duplicate scheme" in f for f in fails), fails)


DOC = (ROOT / "docs/signature-choice.md").read_text()


def check_doc(text):
    ce.FAILS.clear()
    with tempfile.TemporaryDirectory() as d:
        p = Path(d) / "signature-choice.md"
        p.write_text(text)
        ce.check_table(p, ROWS, COLUMNS,
                       ce.SIGNATURE_CHOICE_MEASURED_HEADER, annotated=True)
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

    def test_typical_sig_unreadable_source_is_named_once(self):
        # Issue #501: the read was guarded by (OSError, SyntaxError),
        # so undecodable bytes tracebacked with UnicodeDecodeError --
        # a ValueError -- instead of the one named failure a missing
        # file already produced.
        with tempfile.TemporaryDirectory() as d:
            d = Path(d)
            bad = d / "cert_size.py"
            bad.write_bytes(b'TYPICAL_SIG = {"a": 1}\n\xff\xfe\x00bad')
            for source in [d / "missing.py", bad]:
                with self.subTest(source=source.name):
                    ce.FAILS.clear()
                    self.assertEqual(ce.typical_sig(source), {})
                    fails = list(ce.FAILS)
                    self.assertEqual(len(fails), 1, fails)
                    self.assertIn("cannot read TYPICAL_SIG", fails[0])

    def test_measured_column_headings_are_pinned(self):
        # Issue #423, annotated publication: its final Verify/s wording
        # differs from xeon-4core.md and is pinned as written here.
        for old, new in [("Sign (µs)", "Sign (ms)"),
                         ("Sign (µs) | Verify (µs)", "Verify (µs) | Sign (µs)"),
                         ("Verify/s, 4 cores |", "Verify/s, all 4 cores |"),
                         ("Verify/s, 4 cores |", "Verify/s, 4 cores | Extra |")]:
            with self.subTest(new=new):
                self.assertMutationFails(old, new, "measured-table columns")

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
                         "row has 2 cells, expected 3")

    def test_spec_missing_row_is_named_by_kind(self):
        self.assertFails(edited("docs/SPEC.md", SPEC_HASH + "\n", ""),
                         "('hash', 'PqOnly')", "missing")

    def test_spec_column_headings_and_row_width_are_pinned(self):
        # Issue #423. The white-paper table is outside this slice.
        head = "| KES | PQ-only | Hybrid (+ Ed25519) |"
        for bad in (head.replace("Ed25519", "Falcon"), head + " Extra |"):
            with self.subTest(bad=bad):
                self.assertFails(edited("docs/SPEC.md", head, bad),
                                 "header-size columns")
        self.assertFails(edited("docs/SPEC.md", SPEC_HASH, SPEC_HASH + " 999 B |"),
                         "Hash KES", "expected 3")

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


class HeaderSizeInputReads(unittest.TestCase):
    """Issue #493: check_header_sizes read all four inputs bare, so a
    missing or undecodable file tracebacked out of main() and lost
    every other check's accumulated failures."""

    def assertNamedOnce(self, mutate, victim):
        fails = check_headers(mutate)
        self.assertEqual(len(fails), 1, fails)
        self.assertIn(victim, fails[0])
        self.assertIn("cannot read header-size input", fails[0])

    def test_each_input_missing_is_named_once(self):
        for victim in HEADER_FILES:
            with self.subTest(victim=victim):
                self.assertNamedOnce(lambda r, v=victim: (r / v).unlink(), victim)

    def test_each_input_undecodable_is_named_once(self):
        for victim in HEADER_FILES:
            with self.subTest(victim=victim):
                self.assertNamedOnce(
                    lambda r, v=victim: (r / v).write_bytes(b"\xff\xfe\x00bad"),
                    victim)

    def test_main_still_reports_other_checks_on_a_missing_input(self):
        files = DERIVED_FILES + HEADER_FILES + [
            "scripts/check_evidence.py", "bench/results/cert-model.md",
            "bench/results/xeon-4core.md"]
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            for f in set(files):
                (root / f).parent.mkdir(parents=True, exist_ok=True)
                shutil.copy(ROOT / f, root / f)
            (root / "site/index.html").unlink()
            edited("docs/SPEC.md", SPEC_HASH,
                   SPEC_HASH.replace("2,280", "2,281"))(root)
            run = subprocess.run(
                [sys.executable, str(root / "scripts/check_evidence.py")],
                capture_output=True, text=True)
        self.assertEqual(run.returncode, 1, run.stdout + run.stderr)
        self.assertNotIn("Traceback", run.stderr)
        needle = "site/index.html: cannot read header-size input"
        self.assertEqual(run.stdout.count(needle), 1, run.stdout)
        # No cascade namings of the same cause.
        self.assertNotIn("header size chart not found", run.stdout)
        self.assertNotIn("site/index.html: (", run.stdout)
        # The independent SPEC failure still reports.
        self.assertIn("raw 2280", run.stdout)


DERIVED_FILES = ["bench/model/cert_size.py", "bench/results/xeon-4core.json",
                 "docs/signature-choice.md"]
MLDSA_HEADER = "| ML-DSA-44 | 3,924 | 640 | 4,564 |"
SLH_HEADER = "| SLH-DSA-128s | 8,080 | 640 | 8,720 |"


def check_derived(mutate=None, model=None):
    """check_derived_header_crypto over a temp copy of the real inputs.

    No cert-model.md is copied: expected values must come from re-running
    cert_size.py on the raw JSON, not from printed numbers (issue #415).
    """
    ce.FAILS.clear()
    with tempfile.TemporaryDirectory() as d:
        root = Path(d)
        for f in DERIVED_FILES:
            (root / f).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / f, root / f)
        if mutate:
            mutate(root)
        checked = ce.check_derived_header_crypto(root, model=model)
    return checked, list(ce.FAILS)


class DerivedHeaderCrypto(unittest.TestCase):
    def assertFails(self, mutate, *needles, model=None):
        _, fails = check_derived(mutate, model=model)
        for needle in needles:
            self.assertTrue(any(needle in f for f in fails), (needle, fails))

    def test_unmutated_inputs_pass(self):
        self.assertEqual(check_derived(), (4, []))

    def test_unreadable_document_is_named_once(self):
        # Issue #497: the document was read bare, so a missing or
        # undecodable signature-choice.md tracebacked; the trailing
        # missing-row accounting must not re-name the same cause.
        for mutate in [
                lambda r: (r / "docs/signature-choice.md").unlink(),
                lambda r: (r / "docs/signature-choice.md").write_bytes(
                    b"\xff\xfe\x00bad")]:
            with self.subTest(mutate=mutate):
                checked, fails = check_derived(mutate)
                self.assertEqual(checked, 0)
                self.assertEqual(len(fails), 1, fails)
                self.assertIn("docs/signature-choice.md", fails[0])
                self.assertIn("cannot read document", fails[0])

    def test_wrong_cell_in_each_column_fails(self):
        for old, new, needle in [
                ("| 448 | 80 | 528 |", "| 44 | 80 | 528 |", "KES sig"),
                ("| FN-DSA-512 | 1,755 | 640 |", "| FN-DSA-512 | 1,755 | 64 |", "VRF"),
                (MLDSA_HEADER, MLDSA_HEADER.replace("4,564", "1"), "recomputed 4564")]:
            with self.subTest(needle=needle):
                self.assertFails(edited("docs/signature-choice.md", old, new), needle)

    def test_raw_json_drift_fails_without_any_printed_model(self):
        # A raw size change moves the recomputation; the stale doc fails
        # even though no cert-model.md exists in the temp tree.
        def mutate(root):
            p = root / "bench/results/xeon-4core.json"
            rows = json.loads(p.read_text())
            next(r for r in rows if r["scheme"] == "ML-DSA-44")["sig_bytes"] += 1
            p.write_text(json.dumps(rows))
        self.assertFails(mutate, "ML-DSA-44 KES sig", "recomputed 3925")

    def test_deleted_and_invented_and_duplicate_rows_are_named(self):
        self.assertFails(edited("docs/signature-choice.md", SLH_HEADER + "\n", ""),
                         "SLH-DSA-128s", "missing")
        self.assertFails(edited("docs/signature-choice.md", SLH_HEADER,
                                SLH_HEADER + "\n| Invented-9000 | 1 | 1 | 2 |"),
                         "Invented-9000", "pinned subset")
        # A duplicate cannot mask a missing row (issue #240's lesson).
        self.assertFails(edited("docs/signature-choice.md", SLH_HEADER, MLDSA_HEADER),
                         "duplicate", "SLH-DSA-128s")

    def test_short_and_malformed_cells_fail_instead_of_crashing(self):
        self.assertFails(edited("docs/signature-choice.md", MLDSA_HEADER,
                                "| ML-DSA-44 | 3,924 | 640 |"), "expected 4")
        self.assertFails(edited("docs/signature-choice.md", MLDSA_HEADER,
                                MLDSA_HEADER + " extra |"), "expected 4")
        for bad in ("4,564 approx", "4,56", "4564.0", "-4564", ",", "abc"):
            with self.subTest(bad=bad):
                self.assertFails(edited("docs/signature-choice.md", MLDSA_HEADER,
                                        MLDSA_HEADER.replace("4,564", bad)),
                                 "malformed header-crypto cell")

    def test_column_headings_are_pinned_on_both_sides(self):
        # Positional values under swapped/renamed headings are wrong
        # published numbers (independent review of issue #415).
        doc = "| Scheme for KES leaves | KES sig (B) | + VRF (B) | Total (B) |"
        for bad in ("| Scheme for KES leaves | Total (B) | + VRF (B) | KES sig (B) |",
                    doc.replace("(B)", "(KiB)"),
                    doc + " Extra |"):
            with self.subTest(bad=bad):
                self.assertFails(edited("docs/signature-choice.md", doc, bad),
                                 "header-crypto columns")
        model = ce.cert_model_output()
        head = next(l for l in model.splitlines() if "Header crypto total (B)" in l)
        swapped = (head.replace("KES sig (B)", "TMP")
                   .replace("Header crypto total (B)", "KES sig (B)")
                   .replace("TMP", "Header crypto total (B)"))
        self.assertFails(None, "cert_size.py output: header-crypto columns",
                         model=model.replace(head, swapped, 1))
        self.assertFails(None, "header-crypto columns",
                         model=model.replace(head, head + " Extra |", 1))

    def test_main_wiring_refuses_a_wrong_derived_cell(self):
        files = DERIVED_FILES + HEADER_FILES + [
            "scripts/check_evidence.py", "bench/results/cert-model.md",
            "bench/results/xeon-4core.md"]
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            for f in set(files):
                (root / f).parent.mkdir(parents=True, exist_ok=True)
                shutil.copy(ROOT / f, root / f)
            edited("docs/signature-choice.md", MLDSA_HEADER,
                   MLDSA_HEADER.replace("4,564", "1"))(root)
            run = subprocess.run([sys.executable, str(root / "scripts/check_evidence.py")],
                                 capture_output=True, text=True)
        self.assertEqual(run.returncode, 1, run.stdout + run.stderr)
        self.assertIn("recomputed 4564", run.stdout)

    def test_missing_or_malformed_model_scheme_is_named(self):
        model = ce.cert_model_output()
        line = next(l for l in model.splitlines() if l.startswith("| ML-DSA-44 | 2420"))
        self.assertFails(None, "ML-DSA-44: mapped scheme missing",
                         model=model.replace(line + "\n", "", 1))
        self.assertFails(None, "duplicate scheme",
                         model=model.replace(line, line + "\n" + line, 1))
        self.assertFails(None, "malformed header-crypto row",
                         model=model.replace(line, "| ML-DSA-44 | 2420 | x | 640 | 4564 |", 1))
        self.assertFails(None, "malformed header-crypto row",
                         model=model.replace(line, "| ML-DSA-44 | 2420 |", 1))


MLDSA_VOTE = "| ML-DSA-44 | 887 KiB, 4 ms | 1.7 MiB, 8 ms | 5.0 MiB, 22 ms |"
SLH_VOTE = "| SLH-DSA-128s | 2.8 MiB, 35 ms | 5.6 MiB, 70 ms | 16 MiB, 201 ms |"


def check_vote(mutate=None):
    """check_vote_certificate_and_registry over a temp copy of the inputs.

    No cert-model.md is copied: expected values must come from the
    unrounded model functions and raw JSON, not printed KiB (#416).
    """
    ce.FAILS.clear()
    with tempfile.TemporaryDirectory() as d:
        root = Path(d)
        for f in DERIVED_FILES:
            (root / f).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / f, root / f)
        if mutate:
            mutate(root)
        checked = ce.check_vote_certificate_and_registry(root)
    return checked, list(ce.FAILS)


class VoteCertificateAndRegistry(unittest.TestCase):
    def assertFails(self, mutate, *needles):
        _, fails = check_vote(mutate)
        for needle in needles:
            self.assertTrue(any(needle in f for f in fails), (needle, fails))

    def test_unmutated_inputs_pass(self):
        self.assertEqual(check_vote(), (4, []))

    def test_publication_size_rounds_once_at_the_stated_precision(self):
        self.assertEqual(ce.published_size(2560), "2 KiB")  # exact tie, half-even
        self.assertEqual(ce.published_size(1024 ** 2 - 1), "1024 KiB")
        self.assertEqual(ce.published_size(1024 ** 2), "1.0 MiB")
        self.assertEqual(ce.published_size(10 * 1024 ** 2), "10 MiB")
        # One byte below 1.75 MiB is 1.7 MiB directly; rounding to
        # 1792 KiB first and converting again would publish 1.8 MiB.
        nbytes = 1792 * 1024 - 1
        self.assertEqual(f"{nbytes / 1024:.0f}", "1792")
        self.assertEqual(ce.published_size(nbytes), "1.7 MiB")

    def test_wrong_size_time_and_malformed_cells_fail(self):
        for old, new, needle in [
                (MLDSA_VOTE, MLDSA_VOTE.replace("5.0 MiB", "1.0 MiB"),
                 "recomputed '5.0 MiB, 22 ms'"),
                (SLH_VOTE, SLH_VOTE.replace("201 ms", "1 ms"),
                 "recomputed '16 MiB, 201 ms'"),
                (MLDSA_VOTE, MLDSA_VOTE.replace("887 KiB", "887 KiB approx"),
                 "ML-DSA-44 N=500"),
                (MLDSA_VOTE, MLDSA_VOTE.replace("1.7 MiB", "1774 KiB"),
                 "ML-DSA-44 N=1000")]:
            with self.subTest(needle=needle):
                self.assertFails(edited("docs/signature-choice.md", old, new), needle)
        self.assertFails(edited("docs/signature-choice.md", MLDSA_VOTE,
                                "| ML-DSA-44 | 887 KiB, 4 ms |"), "expected 4")
        self.assertFails(edited("docs/signature-choice.md", MLDSA_VOTE,
                                MLDSA_VOTE + " extra |"), "expected 4")

    def test_rows_and_headings_are_accounted_for_by_identity(self):
        self.assertFails(edited("docs/signature-choice.md", SLH_VOTE + "\n", ""),
                         "SLH-DSA-128s", "missing")
        self.assertFails(edited(
            "docs/signature-choice.md", SLH_VOTE,
            SLH_VOTE + "\n| Invented-9000 | 1 KiB, 1 ms | 1 KiB, 1 ms | 1 KiB, 1 ms |"),
            "Invented-9000", "pinned subset")
        self.assertFails(edited("docs/signature-choice.md", SLH_VOTE, MLDSA_VOTE),
                         "duplicate", "SLH-DSA-128s")
        head = "| Scheme | N = 500 | N = 1,000 | N = 2,880 (every pool) |"
        for bad in (head.replace("N = 500", "N = 600"),
                    "| Scheme | N = 1,000 | N = 500 | N = 2,880 (every pool) |",
                    head.replace(" (every pool)", ""),
                    head + " Extra |"):
            with self.subTest(bad=bad):
                self.assertFails(edited("docs/signature-choice.md", head, bad),
                                 "vote-certificate columns")

    def test_registry_and_assumption_claims_are_checked(self):
        for old, new, needle in [
                ("take 3.6 MiB", "take 9.9 MiB", "ML-DSA-44 registry"),
                ("Falcon 2.5 MiB", "Falcon 9.9 MiB", "Falcon registry"),
                ("SLH-DSA 90 KiB", "SLH-DSA 999 KiB", "SLH-DSA registry"),
                ("public keys for 2,880 pools", "public keys for 9,999 pools",
                 "registry pools"),
                ("2,880 registered pools", "9,999 registered pools",
                 "registered pools"),
                ("75% quorum", "10% quorum", "quorum"),
                ("2-byte voter index", "9-byte voter index", "voter index"),
                ("depth-6 sum-composition", "depth-9 sum-composition", "KES depth"),
                ("verify time on 4 x86 cores", "verify time on 64 x86 cores",
                 "verify cores"),
                ("depth-6 sum-composition KES, no aggregation",
                 "depth-6 sum-composition KES, aggregation", "no aggregation")]:
            with self.subTest(needle=needle):
                self.assertFails(edited("docs/signature-choice.md", old, new), needle)
        self.assertFails(edited("docs/signature-choice.md", "**Key registry**:",
                                "**Registry**:"), "key registry line found 0")
        self.assertFails(edited("docs/signature-choice.md", "Falcon 2.5 MiB",
                                "Falcon 2.5 MB"), "Falcon registry claim found 0")
        for invented in ("Invented 1 KiB.", "Ed25519 999 MB.",
                         "Ed25519 9 GiB / 999 bytes.", "Invented 999MB.",
                         "Ed25519 1,024 KiB.", "Ed25519 999,000 bytes.",
                         "Ed25519 1,024,000 B.", "Ed25519 999 kibibytes.",
                         "Ed25519 999  MB.", "Ed25519 -999 MB.",
                         "Foo 999 octets.", "Foo 1_024 KiB."):
            with self.subTest(invented=invented):
                self.assertFails(edited("docs/signature-choice.md",
                                        "Manageable for all.",
                                        invented + " Manageable for all."),
                                 "exactly the pinned claims")
        # A malformed number must not be read as its valid-looking suffix.
        for old, new, needle in [
                ("2,880 registered pools", "2,88 registered pools",
                 "registered pools claim found 0"),
                ("75% quorum", "1,75% quorum", "quorum claim found 0"),
                ("2-byte voter index", "1,2-byte voter index",
                 "voter index claim found 0")]:
            with self.subTest(new=new):
                self.assertFails(edited("docs/signature-choice.md", old, new), needle)

    def test_raw_model_and_formula_drift_fail_without_printed_model(self):
        def raw(field, value):
            def mutate(root):
                p = root / "bench/results/xeon-4core.json"
                rows = json.loads(p.read_text())
                next(r for r in rows if r["scheme"] == "ML-DSA-44")[field] = value
                p.write_text(json.dumps(rows))
            return mutate
        self.assertFails(raw("sig_bytes", 2520), "ML-DSA-44 N=2880")
        self.assertFails(raw("pk_bytes", 2312), "ML-DSA-44 registry")
        self.assertFails(raw("par_verify_per_s", 1000), "ML-DSA-44 N=2880")
        for old, new, needle in [
                ('"quorum": 0.75', '"quorum": 0.5', "quorum"),
                ('"voter_id_bytes": 2', '"voter_id_bytes": 200', "voter index"),
                ('"FN-DSA-512 (Falcon)": 666', '"FN-DSA-512 (Falcon)": 766',
                 "FN-DSA-512 N=2880"),
                ("math.ceil(committee / 8)", "committee", "Ed25519")]:
            with self.subTest(needle=needle):
                self.assertFails(edited("bench/model/cert_size.py", old, new), needle)

    def test_malformed_model_and_raw_inputs_are_named(self):
        self.assertFails(edited("bench/model/cert_size.py",
                                '"committees": [500, 1000, 2880]',
                                '"committees": [500, 500, 2880]'),
                         "ASSUME or unrounded model functions are malformed")

        def missing(root):
            p = root / "bench/results/xeon-4core.json"
            rows = [r for r in json.loads(p.read_text())
                    if r["scheme"] != "ML-DSA-44"]
            p.write_text(json.dumps(rows))
        self.assertFails(missing, "ML-DSA-44: mapped vote-certificate scheme missing")

        def zero_rate(root):
            p = root / "bench/results/xeon-4core.json"
            rows = json.loads(p.read_text())
            next(r for r in rows if r["scheme"] == "ML-DSA-44")["par_verify_per_s"] = 0
            p.write_text(json.dumps(rows))
        self.assertFails(zero_rate, "malformed size or verify rate")

        def huge(root):
            p = root / "bench/results/xeon-4core.json"
            rows = json.loads(p.read_text())
            next(r for r in rows if r["scheme"] == "ML-DSA-44")["sig_bytes"] = 10 ** 400
            p.write_text(json.dumps(rows))
        self.assertFails(huge, "malformed size or verify rate")

    def test_model_system_exit_fails_closed(self):
        # In-process model execution must not let sys.exit(0) turn a wrong
        # published cell into silent CI success (independent review).
        for old, new, needle in [
                ("ASSUME = {", "sys.exit(0)\n\nASSUME = {",
                 "cannot load the unrounded model"),
                ('    return size, 1000 * quorum / row["par_verify_per_s"]',
                 "    raise SystemExit(0)", "unrounded vote certificate failed"),
                ('    return ASSUME["registered_pools"] * row["pk_bytes"]',
                 "    raise SystemExit(0)", "unrounded registry failed")]:
            with self.subTest(needle=needle):
                self.assertFails(edited("bench/model/cert_size.py", old, new), needle)

    def test_main_wiring_refuses_a_wrong_vote_cell(self):
        files = DERIVED_FILES + HEADER_FILES + [
            "scripts/check_evidence.py", "bench/results/cert-model.md",
            "bench/results/xeon-4core.md"]
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            for f in set(files):
                (root / f).parent.mkdir(parents=True, exist_ok=True)
                shutil.copy(ROOT / f, root / f)
            edited("docs/signature-choice.md", MLDSA_VOTE,
                   MLDSA_VOTE.replace("5.0 MiB", "1.0 MiB"))(root)
            run = subprocess.run([sys.executable, str(root / "scripts/check_evidence.py")],
                                 capture_output=True, text=True)
        self.assertEqual(run.returncode, 1, run.stdout + run.stderr)
        self.assertIn("recomputed '5.0 MiB, 22 ms'", run.stdout)


class ModelSubprocessFailure(unittest.TestCase):
    """Issue #469: a model that cannot run is a named failure, not a
    CalledProcessError traceback that loses its stderr and every
    other check."""

    def model_root(self, code):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        root = Path(d.name)
        (root / "bench/model").mkdir(parents=True)
        (root / "bench/results").mkdir(parents=True)
        (root / "bench/results/xeon-4core.json").write_text("[]")
        if code is not None:
            (root / "bench/model/cert_size.py").write_text(code)
        ce.FAILS.clear()
        return root

    def test_nonzero_model_is_named_with_bounded_stderr(self):
        root = self.model_root(
            "import sys; print('x' * 2000 + 'boom-detail', file=sys.stderr);"
            " sys.exit(3)\n")
        self.assertIsNone(ce.cert_model_output(root))
        self.assertEqual(len(ce.FAILS), 1, ce.FAILS)
        self.assertIn("model exited 3", ce.FAILS[0])
        self.assertIn("boom-detail", ce.FAILS[0])
        self.assertLess(len(ce.FAILS[0]), 600, ce.FAILS)

    def test_missing_and_undecodable_model_are_named(self):
        self.assertIsNone(ce.cert_model_output(self.model_root(None)))
        self.assertTrue(any("model exited" in f for f in ce.FAILS), ce.FAILS)
        root = self.model_root("import sys; sys.stdout.buffer.write(b'\\xff\\xfe')\n")
        self.assertIsNone(ce.cert_model_output(root))
        self.assertTrue(any("cannot decode model output" in f for f in ce.FAILS),
                        ce.FAILS)

    def test_hanging_model_is_named_promptly(self):
        # Issue #471: no timeout meant a hanging model hung the gate
        # until an outer CI timeout, with no named failure.
        root = self.model_root("import time; time.sleep(30); print('late')\n")
        start = time.monotonic()
        self.assertIsNone(ce.cert_model_output(root, timeout=0.2))
        self.assertLess(time.monotonic() - start, 10)
        self.assertEqual(len(ce.FAILS), 1, ce.FAILS)
        self.assertIn("model timed out after 0.2s", ce.FAILS[0])

    def test_derived_check_skips_a_failed_model_once(self):
        checked, fails = check_derived(
            lambda r: (r / "bench/model/cert_size.py").write_text(
                "import sys; sys.exit(3)\n"))
        self.assertEqual(checked, 0)
        self.assertEqual(len(fails), 1, fails)

    def test_main_still_runs_the_other_checks(self):
        files = DERIVED_FILES + HEADER_FILES + [
            "scripts/check_evidence.py", "bench/results/cert-model.md",
            "bench/results/xeon-4core.md"]
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            for f in set(files):
                (root / f).parent.mkdir(parents=True, exist_ok=True)
                shutil.copy(ROOT / f, root / f)
            (root / "bench/model/cert_size.py").write_text(
                "import sys; print('boom-detail', file=sys.stderr); sys.exit(3)\n")
            edited("bench/results/xeon-4core.md", "| 2420 |", "| 2421 |")(root)
            run = subprocess.run([sys.executable, str(root / "scripts/check_evidence.py")],
                                 capture_output=True, text=True)
        self.assertEqual(run.returncode, 1, run.stdout + run.stderr)
        self.assertNotIn("Traceback", run.stdout + run.stderr)
        self.assertIn("model exited 3", run.stdout)
        self.assertIn("boom-detail", run.stdout)
        self.assertEqual(run.stdout.count("model exited 3"), 1, run.stdout)
        self.assertNotIn("is stale", run.stdout)
        self.assertIn("ML-DSA-44 sig_bytes: doc '2421', raw 2420", run.stdout)


    def test_main_does_not_reload_a_hanging_model(self):
        # Issue #471: the vote check loads cert_size.py in-process, so
        # main() must skip it after a subprocess timeout or the gate
        # hangs on the same model and never prints the named failure.
        files = DERIVED_FILES + HEADER_FILES + [
            "scripts/check_evidence.py", "bench/results/cert-model.md",
            "bench/results/xeon-4core.md"]
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            for f in set(files):
                (root / f).parent.mkdir(parents=True, exist_ok=True)
                shutil.copy(ROOT / f, root / f)
            gate = root / "scripts/check_evidence.py"
            gate.write_text(gate.read_text().replace("timeout=60", "timeout=0.2", 1))
            (root / "bench/model/cert_size.py").write_text(
                "import time; time.sleep(30); print('late')\n")
            edited("bench/results/xeon-4core.md", "| 2420 |", "| 2421 |")(root)
            start = time.monotonic()
            run = subprocess.run([sys.executable, str(gate)],
                                 capture_output=True, text=True, timeout=20)
            self.assertLess(time.monotonic() - start, 10)
        self.assertEqual(run.returncode, 1, run.stdout + run.stderr)
        self.assertNotIn("Traceback", run.stdout + run.stderr)
        self.assertIn("model timed out after 0.2s", run.stdout)
        self.assertIn("ML-DSA-44 sig_bytes: doc '2421', raw 2420", run.stdout)


CERT_MODEL_FILES = ["bench/model/cert_size.py", "bench/results/xeon-4core.json",
                    "bench/results/cert-model.md"]


class CertModelCommittedRead(unittest.TestCase):
    """Issue #495: check_cert_model read cert-model.md bare, so a
    missing or undecodable committed file tracebacked out of main()
    and lost every other check's failures. The fresh model must still
    be returned: the derived and vote checks recompute from the raw
    JSON and the model, never from the printed file (#415)."""

    def cert_root(self, mutate=None):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        root = Path(d.name)
        for f in CERT_MODEL_FILES:
            (root / f).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / f, root / f)
        if mutate is not None:
            mutate(root)
        ce.FAILS.clear()
        return root

    def assertNamedOnceAndModelReturned(self, mutate):
        out = ce.check_cert_model(self.cert_root(mutate))
        self.assertIsNotNone(out)
        self.assertEqual(out, (ROOT / "bench/results/cert-model.md").read_text())
        self.assertEqual(len(ce.FAILS), 1, ce.FAILS)
        self.assertIn("bench/results/cert-model.md", ce.FAILS[0])
        self.assertIn("cannot read committed model output", ce.FAILS[0])

    def test_missing_committed_file_is_named_once(self):
        self.assertNamedOnceAndModelReturned(
            lambda r: (r / "bench/results/cert-model.md").unlink())

    def test_undecodable_committed_file_is_named_once(self):
        self.assertNamedOnceAndModelReturned(
            lambda r: (r / "bench/results/cert-model.md").write_bytes(
                b"\xff\xfe\x00bad"))

    def test_unmutated_committed_file_passes(self):
        out = ce.check_cert_model(self.cert_root())
        self.assertIsNotNone(out)
        self.assertEqual(ce.FAILS, [])

    def test_stale_committed_file_keeps_its_own_failure(self):
        out = ce.check_cert_model(self.cert_root(
            lambda r: (r / "bench/results/cert-model.md").write_text("stale\n")))
        self.assertIsNotNone(out)
        self.assertEqual(len(ce.FAILS), 1, ce.FAILS)
        self.assertIn("is stale", ce.FAILS[0])

    def test_main_still_reports_other_checks_on_a_missing_file(self):
        files = DERIVED_FILES + HEADER_FILES + [
            "scripts/check_evidence.py", "bench/results/cert-model.md",
            "bench/results/xeon-4core.md"]
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            for f in set(files):
                (root / f).parent.mkdir(parents=True, exist_ok=True)
                shutil.copy(ROOT / f, root / f)
            (root / "bench/results/cert-model.md").unlink()
            edited("bench/results/xeon-4core.md", "| 2420 |", "| 2421 |")(root)
            edited("docs/signature-choice.md", MLDSA_HEADER,
                   MLDSA_HEADER.replace("4,564", "4,565"))(root)
            run = subprocess.run(
                [sys.executable, str(root / "scripts/check_evidence.py")],
                capture_output=True, text=True)
        self.assertEqual(run.returncode, 1, run.stdout + run.stderr)
        self.assertNotIn("Traceback", run.stdout + run.stderr)
        needle = "bench/results/cert-model.md: cannot read committed model output"
        self.assertEqual(run.stdout.count(needle), 1, run.stdout)
        self.assertNotIn("is stale", run.stdout)
        # The independent measured-table failure still reports, and the
        # model-dependent derived check still ran on the fresh model.
        self.assertIn("ML-DSA-44 sig_bytes: doc '2421', raw 2420", run.stdout)
        self.assertIn("recomputed 4564", run.stdout)


class RawBenchJson(unittest.TestCase):
    """Issue #489: malformed raw bench JSON tracebacked in main() /
    check_table before the independent checks could report."""

    def load(self, text):
        ce.FAILS.clear()
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            (root / "bench/results").mkdir(parents=True)
            if text is not None:
                (root / "bench/results/xeon-4core.json").write_text(text)
            rows = ce.load_raw_rows(root)
        return rows, list(ce.FAILS)

    def test_unmutated_raw_loads(self):
        rows, fails = self.load((ROOT / "bench/results/xeon-4core.json").read_text())
        self.assertEqual(len(rows), 10)
        self.assertEqual(fails, [])

    def test_unreadable_and_non_list_raw_are_named_once(self):
        for text, needle in [("{", "cannot read raw results"),
                             (None, "cannot read raw results"),
                             ("{}", "raw results are not scheme rows"),
                             ('"just a string"', "raw results are not scheme rows")]:
            with self.subTest(text=text):
                rows, fails = self.load(text)
                self.assertIsNone(rows)
                self.assertEqual(len(fails), 1, fails)
                self.assertIn(needle, fails[0])

    def test_malformed_rows_and_fields_are_named_not_crashes(self):
        def mutated(fn):
            rows = json.loads(json.dumps(ROWS))
            fn(rows)
            return rows

        cases = [
            (lambda rows: rows[1].pop("sig_bytes"),
             "ML-DSA-44 sig_bytes: malformed raw value None"),
            (lambda rows: rows[1].update(sig_bytes="x"),
             "ML-DSA-44 sig_bytes: malformed raw value 'x'"),
            (lambda rows: rows[1].update(sig_bytes=True),
             "ML-DSA-44 sig_bytes: malformed raw value True"),
            (lambda rows: rows[1].update(sig_bytes=10 ** 400),
             "ML-DSA-44 sig_bytes: malformed raw value"),
            (lambda rows: rows[1].update(keygen_us=float("nan")),
             "ML-DSA-44 keygen_us: malformed raw value nan"),
            (lambda rows: rows.append("junk"),
             "malformed scheme row 'junk'"),
            (lambda rows: rows.append({"scheme": 7}),
             "malformed scheme row {'scheme': 7}"),
        ]
        for fn, needle in cases:
            with self.subTest(needle=needle):
                fails = check(TABLE, rows=mutated(fn))
                self.assertTrue(any(needle in f for f in fails), fails)

    def run_gate(self, mutate_raw):
        files = DERIVED_FILES + HEADER_FILES + [
            "scripts/check_evidence.py", "bench/results/cert-model.md",
            "bench/results/xeon-4core.md"]
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            for f in set(files):
                (root / f).parent.mkdir(parents=True, exist_ok=True)
                shutil.copy(ROOT / f, root / f)
            mutate_raw(root / "bench/results/xeon-4core.json")
            edited("docs/SPEC.md", SPEC_HASH,
                   SPEC_HASH.replace("2,280", "2,281"))(root)
            return subprocess.run(
                [sys.executable, str(root / "scripts/check_evidence.py")],
                capture_output=True, text=True)

    def test_main_reports_independent_checks_on_malformed_raw(self):
        for text, needle in [("{", "cannot read raw results"),
                             (None, "cannot read raw results"),
                             ("{}", "raw results are not scheme rows")]:
            with self.subTest(text=text):

                def mutate(raw, text=text):
                    if text is None:
                        raw.unlink()
                    else:
                        raw.write_text(text)

                run = self.run_gate(mutate)
                self.assertEqual(run.returncode, 1, run.stdout + run.stderr)
                self.assertNotIn("Traceback", run.stderr)
                self.assertIn(needle, run.stdout)
                self.assertEqual(run.stdout.count(needle), 1, run.stdout)
                # The independent header-size check still reports.
                self.assertIn("raw 2280", run.stdout)

    def test_main_names_deeply_nested_raw_instead_of_crashing(self):
        # How deep the C JSON parser gets before RecursionError depends
        # on the host stack (observed: this container's Python raises,
        # the CI runner's parses and the nested list is then refused as
        # a malformed scheme row). Either naming is the contract; a gate
        # traceback or a lost independent check is not.
        run = self.run_gate(lambda raw: raw.write_text("[" * 10000 + "]" * 10000))
        self.assertEqual(run.returncode, 1, run.stdout + run.stderr)
        self.assertNotIn("Traceback", run.stderr)
        named = [n for n in ("cannot read raw results", "malformed scheme row")
                 if n in run.stdout]
        self.assertEqual(len(named), 1, run.stdout)
        self.assertEqual(run.stdout.count(named[0]), 1, run.stdout)
        fails = [l for l in run.stdout.splitlines() if l.startswith("  ")]
        self.assertEqual(len(fails), 2, run.stdout)  # malformation + header
        self.assertIn("raw 2280", run.stdout)

    def test_main_names_a_malformed_row_or_field_exactly_once(self):
        # Independent review of #489: a malformed list still ran the
        # cert model on the same bad data (a second naming, or spurious
        # cascades for a bool) and check_table named it once per table.
        def as_json(fn):
            def mutate(raw):
                rows = json.loads(raw.read_text())
                fn(rows)
                raw.write_text(json.dumps(rows))
            return mutate

        for mutate, needle in [
                (as_json(lambda rows: rows.append("junk")),
                 "malformed scheme row 'junk'"),
                (as_json(lambda rows: rows[1].update(sig_bytes="x")),
                 "ML-DSA-44 sig_bytes: malformed raw value 'x'"),
                (as_json(lambda rows: rows[1].update(sig_bytes=True)),
                 "ML-DSA-44 sig_bytes: malformed raw value True"),
                (as_json(lambda rows: rows[1].pop("pk_bytes")),
                 "ML-DSA-44 pk_bytes: malformed raw value None")]:
            with self.subTest(needle=needle):
                run = self.run_gate(mutate)
                self.assertEqual(run.returncode, 1, run.stdout + run.stderr)
                self.assertNotIn("Traceback", run.stderr)
                self.assertEqual(run.stdout.count(needle), 1, run.stdout)
                self.assertNotIn("model exited", run.stdout)
                self.assertNotIn("is stale", run.stdout)
                self.assertIn("raw 2280", run.stdout)


class Num(unittest.TestCase):
    def test_bare_commas_are_none_not_a_traceback(self):
        # Issue #278 minor: [\d,]+ matched bare commas, float('') crashed.
        self.assertIsNone(ce.num(","))
        self.assertIsNone(ce.num(" ,,, "))
        self.assertEqual(ce.num("1,312"), 1312.0)
        self.assertEqual(ce.num("666 typ. (752 max)"), 666.0)


if __name__ == "__main__":
    unittest.main()
