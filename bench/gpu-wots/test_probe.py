#!/usr/bin/env python3
"""CPU-path regression tests for the research-only WOTS+ batch probe.

The CUDA path is compiled in CI (the cuda-compile job) but never run there:
no device. These tests pin the shared host code against Tesseract's own
Rust `wots::pk_from_sig`, the refusal paths, and run.py's oracle gate.
"""
import os
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
ORACLE = ROOT / "target" / "release" / "examples" / "gpu_wots"


class ProbeCpuPath(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cxx = shutil.which("g++")
        if cxx is None or not ORACLE.exists():
            if os.environ.get("REQUIRE_CXX"):
                raise RuntimeError("REQUIRE_CXX set but g++ or the gpu_wots example is missing")
            raise unittest.SkipTest("needs g++ and cargo build --release --example gpu_wots")
        cls.tmp = tempfile.TemporaryDirectory()
        cls.dir = Path(cls.tmp.name)
        cls.probe = cls.dir / "probe-cpu"
        subprocess.run([cxx, "-O3", "-std=c++17", "-Wall", "-Wextra", "-Werror", "-x", "c++",
                        str(HERE / "probe.cu"), "-o", str(cls.probe)], check=True, capture_output=True, text=True)
        # 200 records: tampered ones and every edge case (5, 6, 7 and 102, 103, 104 mod 97).
        subprocess.run([str(ORACLE), "gen", "200", str(cls.dir / "fx")], check=True, capture_output=True, text=True)

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def probe_run(self, *args):
        return subprocess.run([str(self.probe), *map(str, args)], capture_output=True, text=True)

    def test_cpu_path_matches_rust_and_rejects_exactly_the_tampered(self):
        fx = self.dir / "fx"
        out = self.dir / "out.bin"
        r = self.probe_run("cpu", fx / "in.bin", out)
        self.assertEqual(r.returncode, 0, r.stderr)
        want, keys = (fx / "want.bin").read_bytes(), (fx / "keys.bin").read_bytes()
        self.assertEqual(out.read_bytes(), want)
        rejected = [i for i in range(200) if want[16 * i:16 * i + 16] != keys[16 * i:16 * i + 16]]
        self.assertEqual(rejected, [i for i in range(200) if i % 7 == 3])

    def test_sha256_cpu_path_matches_rust_and_rejects_exactly_the_tampered(self):
        # Issue #546: SHA-256 fixture against the CPU probe --sha256 path.
        fx = self.dir / "fx-sha256"
        subprocess.run([str(ORACLE), "gen", "200", str(fx), "sha256"], check=True,
                       capture_output=True, text=True)
        out = self.dir / "out-sha256.bin"
        r = self.probe_run("cpu", "--sha256", fx / "in.bin", out)
        self.assertEqual(r.returncode, 0, r.stderr)
        want, keys = (fx / "want.bin").read_bytes(), (fx / "keys.bin").read_bytes()
        self.assertEqual(out.read_bytes(), want)
        rejected = [i for i in range(200) if want[16 * i:16 * i + 16] != keys[16 * i:16 * i + 16]]
        self.assertEqual(rejected, [i for i in range(200) if i % 7 == 3])
        # The sha256 fixture must not be the blake2b one.
        self.assertNotEqual(want, (self.dir / "fx" / "want.bin").read_bytes())

    def test_sha256_cpu_path_matches_rust_and_rejects_exactly_the_tampered(self):
        # Issue #546: the SHA-256 WOTS+ instance (src/wots.rs Sha256)
        # through the probe's --sha256 flag, byte for byte against the
        # Rust oracle generated with the sha256 hash selector.
        fx = self.dir / "fx-sha256"
        subprocess.run([str(ORACLE), "gen", "200", str(fx), "sha256"],
                       check=True, capture_output=True, text=True)
        out = self.dir / "out-sha256.bin"
        r = self.probe_run("cpu", "--sha256", fx / "in.bin", out)
        self.assertEqual(r.returncode, 0, r.stderr)
        want, keys = (fx / "want.bin").read_bytes(), (fx / "keys.bin").read_bytes()
        self.assertEqual(out.read_bytes(), want)
        rejected = [i for i in range(200) if want[16 * i:16 * i + 16] != keys[16 * i:16 * i + 16]]
        self.assertEqual(rejected, [i for i in range(200) if i % 7 == 3])

    def test_fixture_is_deterministic(self):
        # A second generation with the same seed is byte-identical, so a
        # number measured on one machine is over the same records elsewhere.
        again = self.dir / "fx2"
        subprocess.run([str(ORACLE), "gen", "200", str(again)], check=True, capture_output=True)
        for f in ("in.bin", "want.bin", "keys.bin"):
            self.assertEqual((again / f).read_bytes(), (self.dir / "fx" / f).read_bytes(), f)

    def test_gen_refuses_bad_output_before_touching_previous_fixture(self):
        # Issue #449: gen used to generate everything, then write the
        # three files one at a time, so a want.bin that cannot be
        # written was discovered only after the previous in.bin had
        # already been overwritten. All outputs are pre-opened now.
        d = self.dir / "blocked"
        d.mkdir()
        (d / "in.bin").write_bytes(b"SENTINEL-PREVIOUS-FIXTURE")
        (d / "keys.bin").write_bytes(b"SENTINEL-KEYS")
        (d / "want.bin").mkdir()
        r = subprocess.run([str(ORACLE), "gen", "200", str(d)], capture_output=True, text=True)
        self.assertEqual(r.returncode, 2, r.stderr)
        self.assertEqual(r.stdout, "")
        self.assertIn("want.bin", r.stderr)
        self.assertEqual((d / "in.bin").read_bytes(), b"SENTINEL-PREVIOUS-FIXTURE")
        self.assertEqual((d / "keys.bin").read_bytes(), b"SENTINEL-KEYS")
        # A target that is a plain file is refused the same way.
        f = self.dir / "a-file"
        f.write_text("x")
        r = subprocess.run([str(ORACLE), "gen", "200", str(f)], capture_output=True, text=True)
        self.assertEqual(r.returncode, 2, r.stderr)
        self.assertEqual(r.stdout, "")
        self.assertEqual(f.read_text(), "x")

    def test_gen_shorter_over_longer_leaves_no_tail(self):
        # Control for #449's pre-opened handles: regenerating fewer
        # records over a longer fixture is byte-identical to a fresh
        # generation, with no tail of the previous files.
        d, fresh = self.dir / "shrink", self.dir / "shrink-fresh"
        subprocess.run([str(ORACLE), "gen", "200", str(d)], check=True, capture_output=True)
        subprocess.run([str(ORACLE), "gen", "4", str(d)], check=True, capture_output=True)
        subprocess.run([str(ORACLE), "gen", "4", str(fresh)], check=True, capture_output=True)
        for name in ("in.bin", "want.bin", "keys.bin"):
            self.assertEqual((d / name).read_bytes(), (fresh / name).read_bytes(), name)

    def test_refusals(self):
        fx = self.dir / "fx" / "in.bin"
        out = self.dir / "o.bin"
        bad = self.dir / "bad.bin"
        bad.write_bytes(fx.read_bytes()[:615])
        for args, msg in [
            (("gpu", fx, out), "CUDA not compiled"),
            (("cpu", bad, out), "616 bytes"),
            (("cpu", fx, out, "3"), "reps is for gpu mode"),
            (("gpu", fx, out, "3x"), "reps must be"),
            (("fast", fx, out), "unknown mode"),
        ]:
            r = self.probe_run(*args)
            self.assertEqual(r.returncode, 2, args)
            self.assertIn(msg, r.stderr, args)

    def test_run_py_end_to_end_and_refuses_wrong_output(self):
        ok = subprocess.run([sys.executable, str(HERE / "run.py"), str(self.probe), "--sizes", "1", "97", "--reps", "2"],
                            capture_output=True, text=True)
        self.assertEqual(ok.returncode, 0, ok.stderr)
        self.assertIn("matched tesseract::wots::pk_from_sig", ok.stdout)
        ok256 = subprocess.run([sys.executable, str(HERE / "run.py"), str(self.probe),
                                "--hash", "sha256", "--sizes", "1", "97", "--reps", "2"],
                               capture_output=True, text=True)
        self.assertEqual(ok256.returncode, 0, ok256.stderr)
        self.assertIn("matched tesseract::wots::pk_from_sig", ok256.stdout)
        # A probe that answers fast and wrong must get no timing table.
        liar = self.dir / "liar.sh"
        liar.write_text(f'#!/bin/sh\n"{self.probe}" "$@" >/dev/null || exit 2\n'
                        'n=$(stat -c%s "$3"); head -c "$n" /dev/zero > "$3"\necho 0.000001\n')
        liar.chmod(liar.stat().st_mode | stat.S_IEXEC)
        bad = subprocess.run([sys.executable, str(HERE / "run.py"), str(liar), "--sizes", "4", "--reps", "2"],
                             capture_output=True, text=True)
        self.assertNotEqual(bad.returncode, 0)
        self.assertIn("differs from the Rust oracle", bad.stderr)
        self.assertNotIn("median_ms", bad.stdout)
        # Correct output but two times for one checked execution: refused,
        # or a probe could shift the CPU median with unrun samples.
        extra = self.dir / "extra.sh"
        extra.write_text(f'#!/bin/sh\n"{self.probe}" "$@" >/dev/null || exit 2\necho "0.001 0.001"\n')
        extra.chmod(extra.stat().st_mode | stat.S_IEXEC)
        bad = subprocess.run([sys.executable, str(HERE / "run.py"), str(extra), "--sizes", "4", "--reps", "2"],
                             capture_output=True, text=True)
        self.assertNotEqual(bad.returncode, 0)
        self.assertIn("expected 1 time", bad.stderr)
        self.assertNotIn("median_ms", bad.stdout)

    def test_bad_flags_refused(self):
        r = subprocess.run([sys.executable, str(HERE / "run.py"), str(self.probe), "--sizes", "0"],
                           capture_output=True, text=True)
        self.assertEqual(r.returncode, 2)


if __name__ == "__main__":
    unittest.main()
