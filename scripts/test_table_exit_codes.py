#!/usr/bin/env python3
"""Issue #282: the table generators exit 2 on incomplete or
contradicting JSONL instead of printing MISSING/DIFFERS and exiting 0.

Every case mutates a temp copy of the committed records; no repository
file is written and no simulation runs.
"""
import copy
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
S134 = "scripts/combined_cuts_134_tables.py"
S144 = "scripts/rand3_f1_144_tables.py"
F134 = "bench/results/combined-134-post137.jsonl"
F144 = "bench/results/combined-144-rand3-f1.jsonl"


def run(script, arg=None):
    return subprocess.run([sys.executable, script] + ([str(arg)] if arg else []),
                          capture_output=True, text=True, cwd=ROOT, timeout=120)


def records(path):
    return [json.loads(l) for l in (ROOT / path).read_text().splitlines() if l]


def tag(recs, name):
    return next(r for r in recs if r["tag"] == name)


class TableExitCodes(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.n = 0

    def write(self, recs):
        self.n += 1
        p = self.tmp / f"{self.n}.jsonl"
        p.write_text("".join(json.dumps(r) + "\n" for r in recs))
        return p

    def failed(self, p, *needles):
        self.assertEqual(p.returncode, 2, p.stdout + p.stderr)
        self.assertNotIn("Traceback", p.stderr)
        for needle in needles:
            self.assertIn(needle, p.stderr)

    def test_committed_files_exit_0(self):
        for script, arg in ((S134, None), (S144, None),
                            (S134, "bench/results/combined-134-post131.jsonl")):
            p = run(script, arg)
            self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
            self.assertIn("structural checks", p.stdout)

    def test_empty_still_prints_tables_but_fails(self):
        for script, total in ((S134, "69 of 69"), (S144, "24 of 24")):
            p = run(script, self.write([]))
            self.failed(p, total)
            self.assertIn("(missing)", p.stdout)
            self.assertIn("structural checks", p.stdout)

    def test_missing_displayed_undisplayed_and_failed_records(self):
        a = records(F134)
        # A row no structural check covers, and a tag no row shows.
        for name in ("x-honest-rand3-f2-s0", "a-honest-f2"):
            self.failed(run(S134, self.write([r for r in a if r["tag"] != name])),
                        "1 of 69", name)
        c = copy.deepcopy(a)
        tag(c, "c-honest-mesh")["rc"] = 1
        self.failed(run(S134, self.write(c)), "c-honest-mesh")
        # The #134 runner appends on --force: a later failed re-run must
        # not hide behind the stale rc=0 record before it.
        c = copy.deepcopy(a)
        again = copy.deepcopy(tag(c, "c-honest-mesh"))
        again["rc"] = 1
        self.failed(run(S134, self.write(c + [again])), "c-honest-mesh")
        b = records(F144)
        p = run(S144, self.write(b[:-1]))
        self.failed(p, "1 of 24", b[-1]["tag"])
        self.assertIn("MISSING", p.stdout)

    def test_structural_differences_fail(self):
        a = records(F134)
        c = copy.deepcopy(a)
        tag(c, "x-honest-ring1-f2-s0")["metrics"]["chain"] = ["999"]
        p = run(S134, self.write(c))
        self.failed(p, "DIFFERS from topo-only on chain")
        self.assertIn("DIFFERS", p.stdout)
        c = copy.deepcopy(a)
        tag(c, "x-late-ring1-f2-s0")["metrics"]["late_land"][2] = "1193"
        self.failed(run(S134, self.write(c)), "scripted path DIFFERS")
        c = copy.deepcopy(a)
        f1 = tag(c, "x-honest-ring1-f1-s0")
        fanout = f1["metrics"]["fanout"]
        f1["metrics"] = copy.deepcopy(tag(c, "c-honest-ring1")["metrics"])
        f1["metrics"]["fanout"] = fanout
        self.failed(run(S134, self.write(c)), "bound did not bite")
        c = records(F144)
        tag(c, "x-honest-rand3-f1-s0")["metrics"]["chain"] = ["999"]
        p = run(S144, self.write(c))
        self.failed(p, "chain fields DIFFER")
        self.assertIn("DIFFER", p.stdout)

    def test_truncated_stripped_and_absent_input(self):
        p = self.tmp / "trunc.jsonl"
        p.write_text((ROOT / F144).read_text()[:-40])
        self.failed(run(S144, p), ":24: invalid JSON")
        # Present but stripped of metrics: None == None is not IDENTICAL.
        c = records(F144)
        for r in c:
            r["metrics"] = {}
        self.failed(run(S144, self.write(c)), "missing/malformed metrics")
        c = records(F134)
        del tag(c, "x-honest-rand3-f2-s0")["metrics"]["watch"]
        self.failed(run(S134, self.write(c)), "x-honest-rand3-f2-s0", "watch")
        self.failed(run(S134, self.tmp / "nope.jsonl"), "cannot read")


if __name__ == "__main__":
    unittest.main()
