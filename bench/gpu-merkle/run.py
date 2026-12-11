#!/usr/bin/env python3
"""Public synthetic Merkle-parent workload, independent hashlib oracle."""
import argparse
import hashlib
import math
import random
import statistics
import struct
import subprocess
import tempfile
from pathlib import Path

TAG = b"tesseract/merkle/node"
PREFIX = struct.pack("<I", len(TAG)) + TAG
LENGTH = struct.pack("<Q", 32)


def oracle(pair):
    return hashlib.blake2b(PREFIX + LENGTH + pair[:32] + LENGTH + pair[32:],
                           digest_size=32).digest()


def run(executable, mode, source, target, expected):
    target.unlink(missing_ok=True)
    result = subprocess.run([str(executable), mode, str(source), str(target)],
                            capture_output=True, text=True, timeout=120)
    if result.returncode:
        raise RuntimeError(f"{mode}: probe failed ({result.returncode}): {result.stderr.strip()}")
    actual = target.read_bytes()
    if actual != expected:
        raise RuntimeError(f"{mode}: byte-for-byte oracle mismatch; refusing timing")
    elapsed = float(result.stdout.strip())
    if not math.isfinite(elapsed) or elapsed <= 0:
        raise RuntimeError(f"{mode}: invalid elapsed time")
    return elapsed


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("probe", type=Path)
    p.add_argument("--gpu", action="store_true", help="require CUDA, never silently fall back")
    p.add_argument("--sizes", nargs="+", type=int, default=[1, 1024, 65536, 524288])
    p.add_argument("--reps", type=int, default=3)
    a = p.parse_args()
    if not 1 <= a.reps <= 20 or any(not 1 <= n <= 1048576 for n in a.sizes):
        p.error("reps must be 1..20 and sizes 1..1048576")
    rng = random.Random(20261211)
    executable = a.probe.resolve(strict=True)
    modes = ["cpu", "gpu"] if a.gpu else ["cpu"]
    with tempfile.TemporaryDirectory() as tmp:
        source, target = Path(tmp)/"in.bin", Path(tmp)/"out.bin"
        results = []
        for size in a.sizes:
            data = rng.randbytes(size * 64)
            # Include zero, all-ones and order-sensitive pairs where possible.
            cases = [bytes(64), bytes([255])*64, bytes(range(64)), bytes(range(32,64))+bytes(range(32))]
            data = b"".join(cases[:size]) + data[min(size,len(cases))*64:]
            source.write_bytes(data)
            expected = b"".join(oracle(data[i:i+64]) for i in range(0,len(data),64))
            row = [size]
            for mode in modes:
                times = [run(executable, mode, source, target, expected) for _ in range(a.reps)]
                row.append(statistics.median(times))
            results.append(row)
        print("All outputs matched hashlib BLAKE2b-256; public synthetic inputs only.")
        print("pairs mode median_ms parents/s")
        for size, *times in results:
            for mode, elapsed in zip(modes, times):
                print(f"{size} {mode} {elapsed*1000:.3f} {size/elapsed:.0f}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as exc:
        raise SystemExit(f"Benchmark refused: {exc}") from None
