#!/usr/bin/env python3
"""CPU-path regression tests for the research-only Merkle-parent probe.

CUDA compilation/execution is NOT covered here (no nvcc or device in CI);
these tests pin the shared host code, the hashlib oracle gate, and the
refusal paths so the probe cannot rot silently before a real GPU run.
The two digest vectors are pinned again in src/merkle.rs against the Rust
`node()` itself, so a framing or domain-tag change on either side fails.
"""
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
# node(0^32, 0^32) and node(0..32, 32..64), as pinned in src/merkle.rs.
VECTORS = [
    (bytes(64),
     "611ee5be362419a19ec0e05dadef54ba01368ead376d9f03993d2a8359354f0e"),
    (bytes(range(64)),
     "4ec382e46b71a39741e813bec6efa17095dcac1e6b24dad94c4cc592b8ecdd05"),
]


class ProbeCpuPath(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cxx = shutil.which("g++")
        if cxx is None:
            if os.environ.get("REQUIRE_CXX"):
                raise RuntimeError("REQUIRE_CXX set but g++ is not available")
            raise unittest.SkipTest("g++ not available")
        cls.tmp = tempfile.TemporaryDirectory()
        cls.probe = Path(cls.tmp.name) / "probe-cpu"
        subprocess.run(
            [cxx, "-O3", "-std=c++17", "-Wall", "-Wextra", "-Werror",
             "-x", "c++", str(HERE / "probe.cu"), "-o", str(cls.probe)],
            check=True, capture_output=True, text=True)

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def run_probe(self, mode, data):
        source = Path(self.tmp.name) / "in.bin"
        target = Path(self.tmp.name) / "out.bin"
        source.write_bytes(data)
        target.unlink(missing_ok=True)
        result = subprocess.run(
            [str(self.probe), mode, str(source), str(target)],
            capture_output=True, text=True)
        return result, target

    def run_bench(self, *args):
        return subprocess.run(
            [sys.executable, str(HERE / "run.py"), *args],
            capture_output=True, text=True)

    def test_pinned_rust_node_vectors(self):
        for pair, expected in VECTORS:
            result, target = self.run_probe("cpu", pair)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(target.read_bytes().hex(), expected)

    def test_oracle_gate_small_batches(self):
        result = self.run_bench(str(self.probe), "--sizes", "1", "4", "1024",
                                "--reps", "2")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("All outputs matched hashlib", result.stdout)

    def test_wrong_output_refuses_timing(self):
        stub = Path(self.tmp.name) / "stub.py"
        stub.write_text(
            "import sys\n"
            "open(sys.argv[3], 'wb').write(bytes(32))\n"
            "print(0.001)\n")
        wrapper = Path(self.tmp.name) / "stub"
        wrapper.write_text(f'#!/bin/sh\nexec {sys.executable} {stub} "$@"\n')
        wrapper.chmod(0o755)
        result = self.run_bench(str(wrapper), "--sizes", "1", "--reps", "1")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("oracle mismatch", result.stderr)
        self.assertNotIn("parents/s", result.stdout)

    def test_gpu_mode_refused_by_cpu_binary(self):
        result, _ = self.run_probe("gpu", bytes(64))
        self.assertEqual(result.returncode, 2)
        self.assertIn("CUDA not compiled", result.stderr)
        bench = self.run_bench(str(self.probe), "--gpu", "--sizes", "4",
                               "--reps", "1")
        self.assertNotEqual(bench.returncode, 0)
        self.assertNotIn("parents/s", bench.stdout)

    def test_malformed_inputs_and_flags_refused(self):
        for data in (b"", bytes(63), bytes(65)):
            result, _ = self.run_probe("cpu", data)
            self.assertEqual(result.returncode, 2, data[:8])
        result, _ = self.run_probe("bogus", bytes(64))
        self.assertEqual(result.returncode, 2)
        for args in (("--quik",), ("--sizes", "0"), ("--sizes", "1048577"),
                     ("--reps", "0")):
            bench = self.run_bench(str(self.probe), *args)
            self.assertEqual(bench.returncode, 2, args)


if __name__ == "__main__":
    unittest.main()
