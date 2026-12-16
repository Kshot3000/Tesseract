#!/usr/bin/env python3
"""Issues #282/#403/#437: the table generators exit 2 on incomplete,
contradicting, or wrong-identity JSONL instead of printing
MISSING/DIFFERS -- or clean tables for the wrong run -- and exiting 0.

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
        # Issue #437: the shared runner check, not a table copy -- an
        # invented metric key, a non-string capture, a malformed or
        # deleted config-mandated topo, and a deleted late path the
        # old copies never looked at all refuse.
        for script, path in ((S134, F134), (S144, F144)):
            for key, value in (("invented", ["1"]), ("chain", [None])):
                c = records(path)
                c[0]["metrics"][key] = value
                self.failed(run(script, self.write(c)),
                            "missing/malformed metrics", key)
            for fn in (lambda m: m.update(topo=[1]),
                       lambda m: m.pop("topo")):
                c = records(path)
                fn(next(r for r in c if "topo" in r["metrics"])["metrics"])
                self.failed(run(script, self.write(c)),
                            "missing/malformed metrics", "topo")
        c = records(F134)
        late = tag(c, "a-late-f2")["metrics"]
        late.pop("late_land", None)
        late.pop("late_fail", None)
        self.failed(run(S134, self.write(c)),
                    "missing/malformed metrics", "late_land/late_fail")
        # A mesh record cannot borrow keys its config never emits.
        c = records(F134)
        tag(c, "c-honest-mesh")["metrics"]["topo"] = ["mesh"]
        self.failed(run(S134, self.write(c)),
                    "missing/malformed metrics", "topo")


    def test_wrong_identity_and_invented_tags_fail(self):
        # Issue #403: the tag alone used to be the identity. The wrong
        # invocation under a displayed tag, plus an invented tag,
        # printed byte-identical tables and exited 0.
        for script, path, name in ((S134, F134, "x-honest-rand3-f2-s0"),
                                   (S144, F144, "x-honest-rand3-f1-s0")):
            c = records(path)
            r = tag(c, name)
            r["scen"] = "equiv"
            r["args"] = ["pools=99", "epochs=99", "adv=0.99", "seed=424242",
                         "topo=ring:9", "fanoutadv=9"]
            invented = copy.deepcopy(c[0])
            invented["tag"] = "invented-tag-never-ran"
            p = run(script, self.write(c + [invented]))
            self.failed(p, "unknown tags", "invented-tag-never-ran",
                        "not the run their tag names", name)
            self.assertIn("structural checks", p.stdout)
            # Identity fields deleted from every record.
            c = records(path)
            for r in c:
                for k in ("args", "scen", "secs"):
                    r.pop(k, None)
            self.failed(run(script, self.write(c)),
                        "not the run their tag names")
        # A tag no row shows is checked too, and a #134 tag is unknown
        # in the #144 file even though its config exists.
        c = records(F134)
        tag(c, "a-honest-f2")["args"] = ["pools=99"]
        self.failed(run(S134, self.write(c)), "a-honest-f2")
        self.failed(run(S144, self.write(records(F144)
                                         + [tag(records(F134), "c-honest-mesh")])),
                    "unknown tags", "c-honest-mesh")

    def test_identity_is_exact_list_types_and_latest(self):
        a = records(F134)
        name = "x-honest-rand3-f2-s0"
        def mutated(fn):
            c = copy.deepcopy(a)
            fn(tag(c, name))
            return run(S134, self.write(c))
        # Order, length, container and element types, scenario alone.
        self.failed(mutated(lambda r: r.update(args=r["args"][::-1])), name)
        self.failed(mutated(lambda r: r.update(args=r["args"] + ["seed=9"])), name)
        self.failed(mutated(lambda r: r.update(args=" ".join(r["args"]))), name)
        self.failed(mutated(lambda r: r.update(args=r["args"][:-1] + [2])), name)
        self.failed(mutated(lambda r: r.update(scen="equiv")), name)
        self.failed(mutated(lambda r: r.pop("secs")), "secs", name)
        self.failed(mutated(lambda r: r.update(secs=float("nan"))), "secs", name)
        self.failed(mutated(lambda r: r.update(secs=-1.0)), "secs", name)
        # False == 0 in Python; a bool or string rc is not a success.
        self.failed(mutated(lambda r: r.update(rc=False)), "not a runner record")
        self.failed(mutated(lambda r: r.update(rc="0")), "not a runner record")
        self.failed(mutated(lambda r: r.pop("metrics")), "not a runner record")
        # Review: an int too large to convert to float crashed
        # math.isfinite, and corrupt bytes / parser-limit lines crashed
        # the reader -- malformed input is a named exit 2, no traceback.
        self.failed(mutated(lambda r: r.update(secs=10 ** 400)), "secs", name)
        # The deep line may hit the parser limit or parse and fail the
        # record shape, by interpreter; either is a named exit 2 at :1:.
        for label, data in (("invalid UTF-8", b"\xff\fe\n"),
                            (":1:", b"[" * 10000 + b"]" * 10000 + b"\n"),
                            ("invalid JSON", b'{"tag": "x", "rc": '
                             + b"1" * 5000 + b', "metrics": {}}\n')):
            q = self.tmp / f"corrupt{len(data)}.jsonl"
            q.write_bytes(data)
            self.failed(run(S134, q), label)
        # The named byte is file-absolute, not decoder-chunk-relative:
        # an invalid byte after a whole committed file names its place.
        data = (ROOT / F134).read_bytes()
        q = self.tmp / "corrupt-end.jsonl"
        q.write_bytes(data + b"\xff")
        self.failed(run(S134, q), f"invalid UTF-8 at byte {len(data)}")
        # Latest wins both ways: a corrected re-run appended after a
        # wrong record passes with the committed tables; a wrong
        # re-run cannot hide behind the stale success before it.
        wrong = copy.deepcopy(tag(a, name))
        wrong["args"] = ["pools=99", "seed=424242"]
        c = [wrong if r["tag"] == name else r for r in copy.deepcopy(a)]
        p = run(S134, self.write(c + [tag(a, name)]))
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertEqual(p.stdout, run(S134).stdout)
        self.failed(run(S134, self.write(copy.deepcopy(a) + [wrong])), name)


if __name__ == "__main__":
    unittest.main()
