#!/usr/bin/env python3
"""CPU-path regression tests for the research-only grinding-rate probe.

The CUDA path is compiled in CI (the cuda-compile job) but never run there:
no device. These tests pin the shared host code against two independent
oracles: Tesseract's own Rust leader check (the gpu_grind example), and
Python hashlib for the framing and the boundary compare.
"""
import hashlib
import os
import shutil
import stat
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
ORACLE = ROOT / "target" / "release" / "examples" / "gpu_grind"
SLOTS, CANDS = 20000, 8


def leader_output(commitment, v, nonce, i):
    """h("tesseract/ivrf/leader", [commitment, v, nonce, u64le(i)]) as src/hash.rs frames it."""
    tag = b"tesseract/ivrf/leader"
    msg = struct.pack("<I", len(tag)) + tag
    for part in (commitment, v, nonce, struct.pack("<Q", i)):
        msg += struct.pack("<Q", len(part)) + part
    assert len(msg) == 161
    return hashlib.blake2b(msg, digest_size=32).digest()


def fixture(slots, commitment, bounds, vs, nonces):
    return struct.pack("<QQ", slots, len(nonces)) + commitment + b"".join(bounds) + b"".join(vs) + b"".join(nonces)


class ProbeCpuPath(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cxx = shutil.which("g++")
        if cxx is None or not ORACLE.exists():
            if os.environ.get("REQUIRE_CXX"):
                raise RuntimeError("REQUIRE_CXX set but g++ or the gpu_grind example is missing")
            raise unittest.SkipTest("needs g++ and cargo build --release --example gpu_grind")
        cls.tmp = tempfile.TemporaryDirectory()
        cls.dir = Path(cls.tmp.name)
        cls.probe = cls.dir / "probe-cpu"
        subprocess.run([cxx, "-O3", "-std=c++17", "-Wall", "-Wextra", "-Werror", "-x", "c++",
                        str(HERE / "probe.cu"), "-o", str(cls.probe)], check=True, capture_output=True, text=True)
        subprocess.run([str(ORACLE), "gen", str(CANDS), str(SLOTS), str(cls.dir / "fx")],
                       check=True, capture_output=True, text=True)

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def probe_run(self, *args):
        return subprocess.run([str(self.probe), *map(str, args)], capture_output=True, text=True)

    def test_cpu_path_matches_the_exact_leader_check(self):
        fx = self.dir / "fx"
        out = self.dir / "out.bin"
        r = self.probe_run("cpu", fx / "in.bin", out)
        self.assertEqual(r.returncode, 0, r.stderr)
        want = (fx / "want.bin").read_bytes()
        self.assertEqual(out.read_bytes(), want)
        counts = struct.unpack(f"<{3 * CANDS}I", want)
        # Sanity on the oracle itself: more stake never leads fewer slots,
        # and the totals sit near slots x (1 - (1 - f)^stake), f = 1/20.
        for k in range(CANDS):
            self.assertLessEqual(counts[3 * k], counts[3 * k + 1])
            self.assertLessEqual(counts[3 * k + 1], counts[3 * k + 2])
        for level, stake in enumerate((0.1, 0.2, 0.3)):
            mean = CANDS * SLOTS * (1 - 0.95 ** stake)
            total = sum(counts[level::3])
            self.assertLess(abs(total - mean), 6 * mean ** 0.5, (level, total, mean))

    def test_fixture_boundaries_match_the_real_thresholds(self):
        # The 256-bit boundaries the Rust oracle derived from
        # is_leader_exact agree with 1 - (1 - f)^stake to float precision.
        head = (self.dir / "fx" / "in.bin").read_bytes()[:144]
        self.assertEqual(struct.unpack("<QQ", head[:16]), (SLOTS, CANDS))
        for level, stake in enumerate((0.1, 0.2, 0.3)):
            t = int.from_bytes(head[48 + 32 * level:80 + 32 * level], "big") / 2 ** 256
            self.assertAlmostEqual(t / (1 - 0.95 ** stake), 1.0, places=12)

    def test_framing_and_boundary_compare_against_hashlib(self):
        # A hand-built fixture, independent of the Rust example. The three
        # boundaries are one real output y, y + 1 and all-ones, so the
        # counts are exact ranks: the strict `<` is tested at the boundary.
        commitment = hashlib.sha256(b"commitment").digest()
        vs = [hashlib.sha256(b"v%d" % i).digest() for i in range(300)]
        nonces = [bytes(32), bytes([255]) * 32, hashlib.sha256(b"eta").digest()]
        ys = [[leader_output(commitment, v, n, i) for i, v in enumerate(vs)] for n in nonces]
        y = sorted(ys[2])[150]
        bounds = [y, (int.from_bytes(y, "big") + 1).to_bytes(32, "big"), bytes([255]) * 32]
        inp, out = self.dir / "hand.bin", self.dir / "hand-out.bin"
        inp.write_bytes(fixture(300, commitment, bounds, vs, nonces))
        r = self.probe_run("cpu", inp, out)
        self.assertEqual(r.returncode, 0, r.stderr)
        want = [sum(o < b for o in row) for row in ys for b in bounds]
        self.assertEqual(list(struct.unpack("<9I", out.read_bytes())), want)
        self.assertEqual(want[6:], [150, 151, 300])
        # An all-zero boundary leads nothing.
        inp.write_bytes(fixture(300, commitment, [bytes(32)] * 3, vs, nonces))
        self.assertEqual(self.probe_run("cpu", inp, out).returncode, 0)
        self.assertEqual(out.read_bytes(), bytes(36))

    def test_fixture_is_deterministic(self):
        again = self.dir / "fx2"
        subprocess.run([str(ORACLE), "gen", str(CANDS), str(SLOTS), str(again)], check=True, capture_output=True)
        for f in ("in.bin", "want.bin"):
            self.assertEqual((again / f).read_bytes(), (self.dir / "fx" / f).read_bytes(), f)

    def test_gen_refuses_bad_output_before_touching_previous_fixture(self):
        d = self.dir / "blocked"
        d.mkdir()
        (d / "in.bin").write_bytes(b"SENTINEL-PREVIOUS-FIXTURE")
        (d / "want.bin").mkdir()
        r = subprocess.run([str(ORACLE), "gen", "2", "100", str(d)], capture_output=True, text=True)
        self.assertEqual(r.returncode, 2, r.stderr)
        self.assertEqual(r.stdout, "")
        self.assertIn("want.bin", r.stderr)
        self.assertEqual((d / "in.bin").read_bytes(), b"SENTINEL-PREVIOUS-FIXTURE")

    def test_gen_shorter_over_longer_leaves_no_tail(self):
        d, fresh = self.dir / "shrink", self.dir / "shrink-fresh"
        subprocess.run([str(ORACLE), "gen", "4", "500", str(d)], check=True, capture_output=True)
        subprocess.run([str(ORACLE), "gen", "2", "100", str(d)], check=True, capture_output=True)
        subprocess.run([str(ORACLE), "gen", "2", "100", str(fresh)], check=True, capture_output=True)
        for name in ("in.bin", "want.bin"):
            self.assertEqual((d / name).read_bytes(), (fresh / name).read_bytes(), name)

    def test_refusals(self):
        fx = self.dir / "fx" / "in.bin"
        out = self.dir / "o.bin"
        data = fx.read_bytes()
        cases = {
            "short": (data[:143], "144-byte header"),
            "truncated": (data[:-1], "does not match its header"),
            "zero-slots": (struct.pack("<QQ", 0, 1) + data[16:], "slots must be"),
            "zero-cands": (struct.pack("<QQ", SLOTS, 0) + data[16:], "slots must be"),
            # candidates x slots would overflow u64 if multiplied first.
            "overflow": (struct.pack("<QQ", 1 << 20, 1 << 60) + data[16:], "slots must be"),
        }
        for name, (blob, msg) in cases.items():
            bad = self.dir / f"{name}.bin"
            bad.write_bytes(blob)
            r = self.probe_run("cpu", bad, out)
            self.assertEqual(r.returncode, 2, name)
            self.assertIn(msg, r.stderr, name)
            # The Rust side refuses the same files in bench.
            d = self.dir / f"bad-{name}"
            d.mkdir()
            (d / "in.bin").write_bytes(blob)
            (d / "want.bin").write_bytes(bytes(12))
            r = subprocess.run([str(ORACLE), "bench", str(d), "1"], capture_output=True, text=True)
            self.assertEqual(r.returncode, 2, name)
        for args, msg in [
            (("gpu", fx, out), "CUDA not compiled"),
            (("cpu", fx, out, "3"), "reps is for gpu mode"),
            (("gpu", fx, out, "3x"), "reps must be"),
            (("fast", fx, out), "unknown mode"),
        ]:
            r = self.probe_run(*args)
            self.assertEqual(r.returncode, 2, args)
            self.assertIn(msg, r.stderr, args)

    def test_bench_refuses_a_wrong_want(self):
        d = self.dir / "wrong-want"
        shutil.copytree(self.dir / "fx", d)
        want = bytearray((d / "want.bin").read_bytes())
        want[-12] ^= 1  # the last candidate: only the all-core pass can see it
        (d / "want.bin").write_bytes(want)
        r = subprocess.run([str(ORACLE), "bench", str(d), "1"], capture_output=True, text=True)
        self.assertEqual(r.returncode, 2)
        self.assertIn("differs from want.bin", r.stderr)
        self.assertEqual(r.stdout, "")

    def test_run_py_end_to_end_and_refuses_wrong_output(self):
        run = [sys.executable, str(HERE / "run.py")]
        size = ["--candidates", "1", "5", "--slots", "3000", "--reps", "2"]
        ok = subprocess.run([*run, str(self.probe), *size], capture_output=True, text=True)
        self.assertEqual(ok.returncode, 0, ok.stderr)
        self.assertIn("matched tesseract::leader::is_leader_exact", ok.stdout)
        self.assertIn("5 cpp-1-thread", ok.stdout)
        # A probe that answers fast and wrong must get no timing table.
        liar = self.dir / "liar.sh"
        liar.write_text(f'#!/bin/sh\n"{self.probe}" "$@" >/dev/null || exit 2\n'
                        'n=$(stat -c%s "$3"); head -c "$n" /dev/zero > "$3"\necho 0.000001\n')
        liar.chmod(liar.stat().st_mode | stat.S_IEXEC)
        bad = subprocess.run([*run, str(liar), *size], capture_output=True, text=True)
        self.assertNotEqual(bad.returncode, 0)
        self.assertIn("differs from the Rust oracle", bad.stderr)
        self.assertNotIn("median_ms", bad.stdout)
        # Correct output but two times for one checked execution: refused.
        extra = self.dir / "extra.sh"
        extra.write_text(f'#!/bin/sh\n"{self.probe}" "$@" >/dev/null || exit 2\necho "0.001 0.001"\n')
        extra.chmod(extra.stat().st_mode | stat.S_IEXEC)
        bad = subprocess.run([*run, str(extra), *size], capture_output=True, text=True)
        self.assertNotEqual(bad.returncode, 0)
        self.assertIn("expected 1 time", bad.stderr)
        self.assertNotIn("median_ms", bad.stdout)

    def test_bad_flags_refused(self):
        for flags in (["--candidates", "0"], ["--slots", "0"], ["--candidates", "1000", "--slots", "1000000"]):
            r = subprocess.run([sys.executable, str(HERE / "run.py"), str(self.probe), *flags],
                               capture_output=True, text=True)
            self.assertEqual(r.returncode, 2, flags)


if __name__ == "__main__":
    unittest.main()
