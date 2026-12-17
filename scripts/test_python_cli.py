#!/usr/bin/env python3
"""Issues #266/#403/#437/#445/#467/#477: the Python evidence scripts
refuse arguments they do not understand, a runner whose runs failed
does not exit 0, a resume record is the run its tag names, not the
tag alone, a record without the complete metrics it exists to carry
is not done, an unwritable output refuses before simulation work, a
netsim that cannot be spawned is a failed record, not a traceback,
and an appended resume file missing its final newline is separated,
not corrupted.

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
        # Issue #437: a valid stub run must extract exactly the
        # metrics its config can produce, so the stub is arg-aware
        # the way netsim's report is (values are the tables'
        # business, completeness is this one).
        self.stub = self.tmp / "netsim-stub"
        self.stub.write_text(f"#!{sys.executable}\n" + """
import sys
a = dict(x.split("=", 1) for x in sys.argv[1:] if "=" in x)
print("blocks forged: 10; slots with more than one leader: 0")
print("registrations re-submitted after rollbacks: 0")
print("re-submissions recovered by the submitting pool's own node: 0")
print("honest chain length: 10 blocks")
print("honest rollbacks: 0 total, deepest 0 blocks")
print("common prefix at depth 5: held "
      "(slots with honest chains disagreeing: 0)")
if "watch" in a:
    print("gossip deliveries of pool 1 registrations to peers: 2; "
          "re-queues of pool 1 registrations after rollbacks: 0 by "
          "its own node, 0 by peers; pool 1 blocks forged on a "
          "branch missing a registration (invalid, never "
          "published): 0; pool 1 blocks on the honest chain by "
          "epoch: [1, 2]")
if "topo" in a:
    print("gossip topology: " + a["topo"])
if any(k in a for k in ("fanout", "fanoutadv", "fanoutknow")):
    print("gossip fanout: at most 2 peers per registration-gossip "
          "send (stub); registration gossip deliveries scheduled: 3")
if float(a.get("adv", 0)) > 0 and a.get("mode") in ("equivocate", "coordinate"):
    print("equivocations: 0; adversary blocks in the honest chain: "
          "0 of 10 (0.0%)")
if "late" in a:
    print("late re-submission: pool 1 commitment for epoch 2 did "
          "not complete the scripted path")
""")
        self.stub.chmod(0o755)
        self.blank = self.tmp / "netsim-blank"
        self.blank.write_text("#!/bin/sh\nexit 0\n")
        self.blank.chmod(0o755)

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

    def test_runners_require_complete_metrics(self):
        # Issue #437: done checked rc/identity/secs only, so a record
        # stripped of the metrics it exists to carry skipped forever,
        # and a fresh rc=0 run whose output extracted nothing exited 0.
        ok = committed("bench/results/combined-134-post137.jsonl")[0]
        name = ok["tag"]
        mutations = []
        for fn in (lambda m: m.clear(),
                   lambda m: m.update(chain=[None]),
                   lambda m: m.update(chain=["1", "2"]),
                   lambda m: m.update(invented=["1"]),
                   lambda m: m.update(topo=["mesh"])):
            c = copy.deepcopy(ok)
            fn(c["metrics"])
            mutations.append(c)
        for i, c in enumerate(mutations):
            out = self.write(f"437-134-{i}.jsonl", [c])
            p = run(["scripts/combined_cuts_134.py", name],
                    {"RUN134_OUT": str(out), "NETSIM_BIN": str(self.stub)})
            self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
            self.assertNotIn("skip", p.stdout)
            latest = json.loads(out.read_text().splitlines()[-1])
            self.assertEqual(latest["metrics"]["chain"], ["10"])
        # Review: topo and the late path are config-mandated, not
        # optional -- deleting either re-runs instead of skipping,
        # and the mesh record above carrying a well-formed topo it
        # cannot produce was already one of the mutations.
        all134 = committed("bench/results/combined-134-post137.jsonl")
        for i, (tagname, drop) in enumerate(
                (("x-honest-rand3-f2-s0", ("topo",)),
                 ("a-late-f2", ("late_land", "late_fail")))):
            c = copy.deepcopy(next(r for r in all134
                                   if r["tag"] == tagname))
            for k in drop:
                c["metrics"].pop(k, None)
            out = self.write(f"437-134-drop{i}.jsonl", [c])
            p = run(["scripts/combined_cuts_134.py", tagname],
                    {"RUN134_OUT": str(out), "NETSIM_BIN": str(self.stub)})
            self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
            self.assertNotIn("skip", p.stdout)
            latest = json.loads(out.read_text().splitlines()[-1])
            self.assertTrue(any(k in latest["metrics"] for k in drop))
        # Fresh empty output: exit 2 naming the metrics, the record
        # preserved for inspection, and resume re-runs it.
        out = self.tmp / "437-134-fresh.jsonl"
        p = run(["scripts/combined_cuts_134.py", name],
                {"RUN134_OUT": str(out), "NETSIM_BIN": str(self.blank)})
        self.refused(p, "missing/malformed metrics")
        rec = json.loads(out.read_text())
        self.assertEqual((rec["rc"], rec["metrics"]), (0, {}))
        p = run(["scripts/combined_cuts_134.py", name],
                {"RUN134_OUT": str(out), "NETSIM_BIN": str(self.stub)})
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertNotIn("skip", p.stdout)
        # #144: all 24 stripped records re-run, one invented metric
        # key re-runs alone, and a fresh empty matrix fails with its
        # records preserved instead of reporting done.
        recs = committed("bench/results/combined-144-rand3-f1.jsonl")
        c = copy.deepcopy(recs)
        for r in c:
            r["metrics"] = {}
        out = self.write("437-144-stripped.jsonl", c)
        p = run(["scripts/combined_cuts_144.py", "--jobs", "6"],
                {"RUN144_OUT": str(out), "NETSIM_BIN": str(self.stub)})
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("24 runs", p.stdout)
        c = copy.deepcopy(recs)
        c[0]["metrics"]["invented"] = ["1"]
        out = self.write("437-144-invented.jsonl", c)
        p = run(["scripts/combined_cuts_144.py", "--jobs", "1"],
                {"RUN144_OUT": str(out), "NETSIM_BIN": str(self.stub)})
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("1 runs", p.stdout)
        out = self.tmp / "437-144-fresh.jsonl"
        p = run(["scripts/combined_cuts_144.py", "--jobs", "6"],
                {"RUN144_OUT": str(out), "NETSIM_BIN": str(self.blank)})
        self.refused(p, "missing/malformed metrics")
        after = [json.loads(l) for l in out.read_text().splitlines()]
        self.assertEqual(len(after), 24)
        self.assertTrue(all(r["metrics"] == {} for r in after))

    def test_runners_open_output_before_simulation(self):
        # Issue #445: a missing parent used to cost one #134 run or
        # the whole 24-run in-memory #144 matrix, then traceback.
        # The counting wrapper proves netsim is not called at all,
        # and can snapshot the output it sees during the first run.
        counting = self.tmp / "netsim-counting"
        counting.write_text(f"#!{sys.executable}\n" + """
import os, subprocess, sys
with open(os.environ["STUB_COUNT"], "a") as f:
    f.write("x\\n")
snapshot = os.environ.get("STUB_SNAPSHOT")
if snapshot and not os.path.exists(snapshot):
    with open(os.environ["STUB_OUTPUT"], "rb") as f:
        data = f.read()
    with open(snapshot, "wb") as f:
        f.write(data)
sys.exit(subprocess.run(
    [os.environ["STUB_REAL"]] + sys.argv[1:]).returncode)
""")
        counting.chmod(0o755)

        def counted(name, out, outenv, snapshot=None):
            count = self.tmp / f"{name}.count"
            env = {outenv: str(out), "NETSIM_BIN": str(counting),
                   "STUB_COUNT": str(count), "STUB_REAL": str(self.stub),
                   "STUB_OUTPUT": str(out)}
            if snapshot is not None:
                env["STUB_SNAPSHOT"] = str(snapshot)
            return count, env

        for name, args, outenv in (
                ("445-134-missing",
                 ["scripts/combined_cuts_134.py", "c-honest-mesh"],
                 "RUN134_OUT"),
                ("445-144-missing",
                 ["scripts/combined_cuts_144.py", "--jobs", "6"],
                 "RUN144_OUT")):
            out = self.tmp / name / "out.jsonl"
            count, env = counted(name, out, outenv)
            self.refused(run(args, env), str(out))
            self.assertFalse(count.exists(), name)
            self.assertFalse(out.exists(), name)

        ok134 = committed("bench/results/combined-134-post137.jsonl")[0]
        recs144 = committed("bench/results/combined-144-rand3-f1.jsonl")
        if os.geteuid() != 0:
            # Root can write a 0o444 file, so only a normal user can
            # pin the read-only leg; CI is that user.
            for name, args, outenv, seed in (
                    ("445-134-readonly",
                     ["scripts/combined_cuts_134.py", "c-honest-mesh"],
                     "RUN134_OUT", []),
                    ("445-144-readonly",
                     ["scripts/combined_cuts_144.py", "--jobs", "1"],
                     "RUN144_OUT", recs144[:1])):
                out = self.write(f"{name}.jsonl", seed)
                before = out.read_bytes()
                out.chmod(0o444)
                count, env = counted(name, out, outenv)
                self.refused(run(args, env), str(out))
                self.assertFalse(count.exists(), name)
                self.assertEqual(out.read_bytes(), before)

        # A #134 skip-only invocation writes nothing, so a read-only
        # completed output is not refused.
        out = self.write("445-134-done.jsonl", [ok134])
        before = out.read_bytes()
        out.chmod(0o444)
        count, env = counted("445-134-done", out, "RUN134_OUT")
        p = run(["scripts/combined_cuts_134.py", ok134["tag"]], env)
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("skip (already done)", p.stdout)
        self.assertFalse(count.exists())
        self.assertEqual(out.read_bytes(), before)

        # Opening is not truncating: during the first run of each
        # runner the previous evidence is still exactly in place.
        out = self.write("445-134-append.jsonl", [ok134])
        before = out.read_bytes()
        snapshot = self.tmp / "445-134.snapshot"
        count, env = counted("445-134-append", out, "RUN134_OUT", snapshot)
        p = run(["scripts/combined_cuts_134.py", "c-honest-ring1"], env)
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertEqual(snapshot.read_bytes(), before)
        self.assertTrue(out.read_bytes().startswith(before))
        self.assertEqual(len(count.read_text().splitlines()), 1)

        out = self.write("445-144-rewrite.jsonl", recs144[:1])
        before = out.read_bytes()
        snapshot = self.tmp / "445-144.snapshot"
        count, env = counted("445-144-rewrite", out, "RUN144_OUT", snapshot)
        p = run(["scripts/combined_cuts_144.py", "--jobs", "1"], env)
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertEqual(snapshot.read_bytes(), before)
        self.assertEqual(len(out.read_text().splitlines()), 24)
        self.assertEqual(len(count.read_text().splitlines()), 23)

    def test_runners_record_a_netsim_that_cannot_spawn(self):
        # Issue #467: a timeout was a failed record, but a missing or
        # non-executable NETSIM_BIN (or a missing NETSIM_CWD) raised
        # OSError out of run_one -- traceback, exit 1, no record, and
        # in the #144 runner the rest of the matrix lost with it.
        nonexec = self.tmp / "netsim-nonexec"
        nonexec.write_text("not a binary\n")
        nonexec.chmod(0o644)
        missing = self.tmp / "no-such-netsim"
        badcwd = self.tmp / "no-such-dir"
        cases = (
            # Two tags: the matrix continues past the first failure.
            ("467-134-missing", ["c-honest-mesh", "c-honest-ring1"],
             {"NETSIM_BIN": str(missing)}, str(missing)),
            ("467-134-nonexec", ["c-honest-mesh"],
             {"NETSIM_BIN": str(nonexec)}, str(nonexec)),
            ("467-134-badcwd", ["c-honest-mesh"],
             {"NETSIM_BIN": str(self.stub), "NETSIM_CWD": str(badcwd)},
             str(badcwd)),
        )
        for name, tags, extra, needle in cases:
            out = self.tmp / f"{name}.jsonl"
            p = run(["scripts/combined_cuts_134.py"] + tags,
                    {"RUN134_OUT": str(out), **extra})
            self.assertEqual(p.returncode, 2, p.stdout + p.stderr)
            self.assertNotIn("Traceback", p.stderr)
            recs = [json.loads(l) for l in out.read_text().splitlines()]
            self.assertEqual([r["tag"] for r in recs], tags, name)
            for r in recs:
                self.assertEqual((r["rc"], r["metrics"]), (-1, {}), name)
                self.assertTrue(
                    r["stderr_tail"].startswith("cannot run netsim: "), r)
                self.assertIn(needle, r["stderr_tail"])
        # A spawn-failure record is not done: with a working netsim
        # the same tag re-runs and succeeds.
        out = self.tmp / "467-134-missing.jsonl"
        p = run(["scripts/combined_cuts_134.py", "c-honest-mesh"],
                {"RUN134_OUT": str(out), "NETSIM_BIN": str(self.stub)})
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertEqual(json.loads(out.read_text().splitlines()[-1])["rc"], 0)

        # A netsim that spawns but emits undecodable bytes is the
        # same failed record (review finding): UnicodeDecodeError is
        # a ValueError, not an OSError, and text=True decodes with
        # the locale encoding -- PYTHONUTF8 pins that here. Refused
        # outright, never decoded with replacement into metrics.
        bad = {}
        for name, body in (
                ("badstdout", "import sys; sys.stdout.buffer.write(b'\\xff\\xfe report\\n')"),
                ("badstderr", "import sys; sys.stderr.buffer.write(b'\\xff\\xfe\\n'); sys.exit(3)")):
            stub = self.tmp / f"netsim-{name}"
            stub.write_text(f"#!{sys.executable}\n{body}\n")
            stub.chmod(0o755)
            bad[name] = stub
            out = self.tmp / f"467-134-{name}.jsonl"
            p = run(["scripts/combined_cuts_134.py", "c-honest-mesh"],
                    {"RUN134_OUT": str(out), "NETSIM_BIN": str(stub),
                     "PYTHONUTF8": "1"})
            self.assertEqual(p.returncode, 2, p.stdout + p.stderr)
            self.assertNotIn("Traceback", p.stderr)
            rec = json.loads(out.read_text())
            self.assertEqual((rec["rc"], rec["metrics"]), (-1, {}), name)
            self.assertTrue(rec["stderr_tail"].startswith(
                "cannot decode netsim output: "), rec)

        # Parallel #144: every tag gets its failed record, none is
        # lost to an exception out of the thread pool.
        out = self.tmp / "467-144-missing.jsonl"
        p = run(["scripts/combined_cuts_144.py", "--jobs", "6"],
                {"RUN144_OUT": str(out), "NETSIM_BIN": str(missing)})
        self.assertEqual(p.returncode, 2, p.stdout + p.stderr)
        self.assertNotIn("Traceback", p.stderr)
        recs = [json.loads(l) for l in out.read_text().splitlines()]
        self.assertEqual(len({r["tag"] for r in recs}), 24)
        self.assertEqual(len(recs), 24)
        for r in recs:
            self.assertEqual((r["rc"], r["metrics"]), (-1, {}))
            self.assertIn(str(missing), r["stderr_tail"])
        out = self.tmp / "467-144-badstdout.jsonl"
        p = run(["scripts/combined_cuts_144.py", "--jobs", "6"],
                {"RUN144_OUT": str(out), "NETSIM_BIN": str(bad["badstdout"]),
                 "PYTHONUTF8": "1"})
        self.assertEqual(p.returncode, 2, p.stdout + p.stderr)
        self.assertNotIn("Traceback", p.stderr)
        recs = [json.loads(l) for l in out.read_text().splitlines()]
        self.assertEqual(len({r["tag"] for r in recs}), 24)
        for r in recs:
            self.assertEqual((r["rc"], r["metrics"]), (-1, {}))
            self.assertTrue(r["stderr_tail"].startswith(
                "cannot decode netsim output: "), r)

    def test_134_append_separates_a_record_without_final_newline(self):
        # Issue #477: a valid resume file whose last record has no
        # final newline used to be accepted, then corrupted: the
        # next record was
        # appended onto the same line, leaving two JSON objects where
        # read_records expects one.
        ok = committed("bench/results/combined-134-post137.jsonl")[0]
        out = self.tmp / "no-final-newline.jsonl"
        out.write_text(json.dumps(ok))
        p = run(["scripts/combined_cuts_134.py", "c-honest-ring1"],
                {"RUN134_OUT": str(out), "NETSIM_BIN": str(self.stub)})
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        lines = out.read_text().splitlines()
        self.assertEqual(len(lines), 2, out.read_text())
        self.assertEqual(json.loads(lines[0]), ok)
        self.assertEqual(json.loads(lines[1])["tag"], "c-honest-ring1")
        self.assertTrue(out.read_bytes().endswith(b"\n"))

        # A skip-only invocation still writes nothing, separator
        # included, and a file that already ends in a newline gains
        # no blank line.
        out.write_text(json.dumps(ok))
        before = out.read_bytes()
        p = run(["scripts/combined_cuts_134.py", ok["tag"]],
                {"RUN134_OUT": str(out), "NETSIM_BIN": str(self.stub)})
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("skip (already done)", p.stdout)
        self.assertEqual(out.read_bytes(), before)
        out = self.write("final-newline.jsonl", [ok])
        p = run(["scripts/combined_cuts_134.py", "c-honest-ring1"],
                {"RUN134_OUT": str(out), "NETSIM_BIN": str(self.stub)})
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertNotIn(b"\n\n", out.read_bytes())
        self.assertEqual(len(out.read_text().splitlines()), 2)


if __name__ == "__main__":
    unittest.main()
