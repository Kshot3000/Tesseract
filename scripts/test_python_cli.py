#!/usr/bin/env python3
"""Issue #266: the Python evidence scripts refuse arguments they do not
understand, and a runner whose runs failed does not exit 0.

Refusals must be fast, exit 2, name the argument, and touch no output
file. Valid paths use a stub netsim and temp outputs only -- no real
simulation and no repository file is written.
"""
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def run(args, env=None):
    e = dict(os.environ)
    e.update(env or {})
    return subprocess.run([sys.executable] + args, capture_output=True,
                          text=True, env=e, cwd=ROOT, timeout=120)


@unittest.skipIf(os.name == "nt", "stub netsim is a shell script")
class PythonCli(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.empty = self.tmp / "empty.jsonl"
        self.empty.write_text("")
        self.stub = self.tmp / "netsim-stub"
        self.stub.write_text("#!/bin/sh\nexit 0\n")
        self.stub.chmod(0o755)

    def refused(self, p, needle):
        self.assertEqual(p.returncode, 2, p.stdout + p.stderr)
        self.assertIn(needle, p.stderr)
        self.assertNotIn("Traceback", p.stderr)

    def test_check_evidence_takes_no_arguments(self):
        self.refused(run(["scripts/check_evidence.py", "--quik"]), "--quik")
        self.assertEqual(run(["scripts/check_evidence.py"]).returncode, 0)

    def test_single_path_scripts_refuse_extra_and_flags(self):
        cases = [
            ["bench/model/cert_size.py", "bench/results/xeon-4core.json"],
            # Committed records, not an empty file: incomplete JSONL is
            # exit 2 since issue #282 (test_table_exit_codes.py).
            ["scripts/combined_cuts_134_tables.py",
             "bench/results/combined-134-post137.jsonl"],
            ["scripts/rand3_f1_144_tables.py",
             "bench/results/combined-144-rand3-f1.jsonl"],
        ]
        for args in cases:
            self.refused(run(args + ["extra"]), "extra")
            self.refused(run([args[0], "--quik"]), "--quik")
            self.assertEqual(run(args).returncode, 0, args)

    def test_134_typo_does_not_run_the_matrix(self):
        out = self.tmp / "134.jsonl"
        env = {"RUN134_OUT": str(out), "NETSIM_BIN": str(self.stub)}
        for bad in (["--forc"], ["--force", "--force"], ["no-such-tag"],
                    ["c-honest-mesh", "c-honest-mesh"], ["-x"]):
            self.refused(run(["scripts/combined_cuts_134.py"] + bad, env), bad[-1])
            self.assertFalse(out.exists(), bad)

    def test_134_failed_run_exits_2_and_valid_run_exits_0(self):
        out = self.tmp / "134.jsonl"
        failing = self.tmp / "netsim-fail"
        failing.write_text("#!/bin/sh\nexit 1\n")
        failing.chmod(0o755)
        p = run(["scripts/combined_cuts_134.py", "c-honest-mesh"],
                {"RUN134_OUT": str(out), "NETSIM_BIN": str(failing)})
        self.assertEqual(p.returncode, 2, p.stdout + p.stderr)
        self.assertIn("c-honest-mesh", p.stderr)
        self.assertEqual(json.loads(out.read_text())["rc"], 1)
        ok = self.tmp / "134-ok.jsonl"
        p = run(["scripts/combined_cuts_134.py", "--force", "c-honest-mesh"],
                {"RUN134_OUT": str(ok), "NETSIM_BIN": str(self.stub)})
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertEqual(json.loads(ok.read_text())["rc"], 0)

    def test_144_strict_jobs_and_no_extras(self):
        out = self.tmp / "144.jsonl"
        env = {"RUN144_OUT": str(out), "NETSIM_BIN": str(self.stub)}
        for bad in (["--jobs=1"], ["extra"], ["--forc"], ["--jobs"],
                    ["--jobs", "0"], ["--jobs", "-1"], ["--jobs", "six"],
                    ["--jobs", "1", "--jobs", "2"], ["--force", "--force"]):
            self.refused(run(["scripts/combined_cuts_144.py"] + bad, env), bad[0] if bad[0].startswith("--jobs") else bad[-1])
            self.assertFalse(out.exists(), bad)
        p = run(["scripts/combined_cuts_144.py", "--jobs", "1"], env)
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("1 workers", p.stdout)
        self.assertEqual(len(out.read_text().splitlines()), 24)


if __name__ == "__main__":
    unittest.main()
