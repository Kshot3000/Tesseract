#!/usr/bin/env python3
"""Issues #266/#403: the Python evidence scripts refuse arguments
they do not understand, a runner whose runs failed does not exit 0,
and a resume record is the run its tag names, not the tag alone.

Refusals must be fast, exit 2, name the argument, and touch no output
file. Valid paths use a stub netsim and temp outputs only -- no real
simulation and no repository file is written.
"""
import copy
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



def committed(path):
    return [json.loads(l) for l in (ROOT / path).read_text().splitlines() if l]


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


    def write(self, name, recs):
        p = self.tmp / name
        p.write_text("".join(json.dumps(r) + "\n" for r in recs))
        return p

    def test_134_resume_skips_only_exact_latest_success(self):
        # Issue #403: any rc=0 tag ever used to skip. A failing stub
        # proves a skip; the stub succeeding proves a re-run happened.
        failing = self.tmp / "netsim-fail"
        failing.write_text("#!/bin/sh\nexit 1\n")
        failing.chmod(0o755)
        ok = committed("bench/results/combined-134-post137.jsonl")[0]
        name = ok["tag"]
        out = self.write("exact.jsonl", [ok])
        p = run(["scripts/combined_cuts_134.py", name],
                {"RUN134_OUT": str(out), "NETSIM_BIN": str(failing)})
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("skip (already done)", p.stdout)
        wrong = copy.deepcopy(ok)
        wrong["scen"] = "late"
        wrong["args"] = ["pools=99", "seed=424242"]
        stripped = copy.deepcopy(ok)
        for k in ("args", "scen", "secs"):
            stripped.pop(k)
        failed_later = copy.deepcopy(ok)
        failed_later["rc"] = 1
        for i, seed in enumerate(([wrong], [stripped], [ok, failed_later],
                                  [ok, wrong])):
            out = self.write(f"rerun{i}.jsonl", seed)
            p = run(["scripts/combined_cuts_134.py", name],
                    {"RUN134_OUT": str(out), "NETSIM_BIN": str(self.stub)})
            self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
            self.assertNotIn("skip", p.stdout)
            latest = json.loads(out.read_text().splitlines()[-1])
            self.assertEqual((latest["scen"], latest["args"], latest["rc"]),
                             (ok["scen"], ok["args"], 0))
        # An invented tag or malformed line fails closed: exit 2, the
        # file byte-unchanged, nothing run.
        invented = copy.deepcopy(ok)
        invented["tag"] = "invented-tag-never-ran"
        out = self.write("invented.jsonl", [ok, invented])
        before = out.read_bytes()
        p = run(["scripts/combined_cuts_134.py", name],
                {"RUN134_OUT": str(out), "NETSIM_BIN": str(self.stub)})
        self.refused(p, "invented-tag-never-ran")
        self.assertEqual(out.read_bytes(), before)
        # Review: huge-int secs re-runs (it crashed math.isfinite, even
        # under --force), and corrupt bytes are a named exit 2.
        huge = copy.deepcopy(ok)
        huge["secs"] = 10 ** 400
        for extra in ([], ["--force"]):
            out = self.write("huge.jsonl", [huge])
            p = run(["scripts/combined_cuts_134.py"] + extra + [name],
                    {"RUN134_OUT": str(out), "NETSIM_BIN": str(self.stub)})
            self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
            self.assertNotIn("Traceback", p.stderr)
        out.write_bytes(b"\xff\n")
        p = run(["scripts/combined_cuts_134.py", name],
                {"RUN134_OUT": str(out), "NETSIM_BIN": str(self.stub)})
        self.refused(p, "invalid UTF-8")
        self.assertEqual(out.read_bytes(), b"\xff\n")
        out.write_text("{not json\n")
        p = run(["scripts/combined_cuts_134.py", name],
                {"RUN134_OUT": str(out), "NETSIM_BIN": str(self.stub)})
        self.refused(p, "invalid JSON")
        self.assertEqual(out.read_text(), "{not json\n")

    def test_144_resume_identity_and_invented_tag(self):
        failing = self.tmp / "netsim-fail"
        failing.write_text("#!/bin/sh\nexit 1\n")
        failing.chmod(0o755)
        recs = committed("bench/results/combined-144-rand3-f1.jsonl")
        out = self.write("144-exact.jsonl", recs)
        p = run(["scripts/combined_cuts_144.py", "--jobs", "1"],
                {"RUN144_OUT": str(out), "NETSIM_BIN": str(failing)})
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("0 runs", p.stdout)
        # One wrong-identity tag re-runs alone and is corrected; a
        # later failed record re-runs instead of only failing.
        for i, seed in enumerate((None, "later")):
            c = copy.deepcopy(recs)
            if seed is None:
                c[0]["scen"] = "late"
                c[0]["args"] = ["pools=99", "seed=424242"]
            else:
                again = copy.deepcopy(c[0])
                again["rc"] = 1
                c.append(again)
            out = self.write(f"144-rerun{i}.jsonl", c)
            p = run(["scripts/combined_cuts_144.py", "--jobs", "1"],
                    {"RUN144_OUT": str(out), "NETSIM_BIN": str(self.stub)})
            self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
            self.assertIn("1 runs", p.stdout)
            after = [json.loads(l) for l in out.read_text().splitlines()]
            self.assertEqual(len(after), 24)
            self.assertEqual((after[0]["scen"], after[0]["args"], after[0]["rc"]),
                             (recs[0]["scen"], recs[0]["args"], 0))
            self.assertEqual(after[1:], recs[1:])
        c = copy.deepcopy(recs)
        c[0]["secs"] = 10 ** 400
        out = self.write("144-huge.jsonl", c)
        p = run(["scripts/combined_cuts_144.py", "--jobs", "1"],
                {"RUN144_OUT": str(out), "NETSIM_BIN": str(self.stub)})
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("1 runs", p.stdout)
        # All 24 wrong plus an invented tag used to exit 0, keep the
        # wrong args and silently drop the invented record. Now the
        # invented tag fails closed, --force included, file unchanged.
        c = copy.deepcopy(recs)
        for r in c:
            r["args"] = ["pools=99", "seed=424242"]
        invented = copy.deepcopy(c[0])
        invented["tag"] = "invented-tag-never-ran"
        out = self.write("144-invented.jsonl", c + [invented])
        before = out.read_bytes()
        for extra in ([], ["--force"]):
            p = run(["scripts/combined_cuts_144.py", "--jobs", "1"] + extra,
                    {"RUN144_OUT": str(out), "NETSIM_BIN": str(self.stub)})
            self.refused(p, "invented-tag-never-ran")
            self.assertEqual(out.read_bytes(), before)


if __name__ == "__main__":
    unittest.main()
