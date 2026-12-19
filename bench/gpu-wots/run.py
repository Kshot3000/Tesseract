#!/usr/bin/env python3
"""Batch WOTS+ verification: Rust oracle, Rust baselines, C++ CPU, CUDA GPU.

For each batch size: the Rust example writes synthetic public records and
what Tesseract's own wots::pk_from_sig returns for each (want.bin); every
probe output must equal want.bin byte for byte, and the tampered records must
be exactly the rejected ones, before any time is printed. A mismatch or a
refusal is the result: it is printed and the run stops.
"""
import argparse
import math
import statistics
import subprocess
import tempfile
from pathlib import Path

REC, N = 616, 16
ROOT = Path(__file__).resolve().parents[2]
ORACLE = ROOT / "target" / "release" / "examples" / "gpu_wots"


def call(args, what, timeout=900):
    r = subprocess.run([str(a) for a in args], capture_output=True, text=True, timeout=timeout)
    if r.returncode:
        raise RuntimeError(f"{what} failed ({r.returncode}): {r.stderr.strip()}")
    return r.stdout.strip()


def positive(text, what):
    vals = [float(x) for x in text.split()]
    if not vals or not all(math.isfinite(v) and v > 0 for v in vals):
        raise RuntimeError(f"{what}: invalid time {text!r}")
    return vals


def hash_units(data, hash_name):
    """Hash work one verification of each record costs.

    BLAKE2b (original path): one compression per chain step, plus 6 blocks
    for the 650-byte public-key hash. SHA-256 (issue #546): each framed
    input is one 116-byte chain step (2 64-byte blocks) or the 650-byte
    public-key hash (11 blocks), so count blocks, not compressions.
    """
    total = 0
    for off in range(0, len(data), REC):
        msg = data[off + 40:off + 56]
        d = [x for b in msg for x in (b >> 4, b & 15)]
        cs = sum(15 - x for x in d)
        d += [(cs >> 8) & 15, (cs >> 4) & 15, cs & 15]
        steps = sum(15 - x for x in d)
        total += 2 * steps + 11 if hash_name == "sha256" else steps + 6
    return total


def checked(out, want, keys, what):
    if out != want:
        raise RuntimeError(f"{what}: output differs from the Rust oracle; refusing timing")
    n = len(want) // N
    rejected = [i for i in range(n) if want[i * N:(i + 1) * N] != keys[i * N:(i + 1) * N]]
    if rejected != [i for i in range(n) if i % 7 == 3]:
        raise RuntimeError(f"{what}: rejected records are not exactly the tampered ones")
    return len(rejected)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("probe", type=Path)
    p.add_argument("--gpu", action="store_true", help="require CUDA, never fall back")
    p.add_argument("--sizes", nargs="+", type=int, default=[1, 64, 1024, 16384, 131072])
    p.add_argument("--reps", type=int, default=3)
    p.add_argument("--hash", choices=["blake2b", "sha256"], default="blake2b",
                   help="WOTS+ hash instance (blake2b is the original path; sha256 is issue #546)")
    p.add_argument("--oracle", type=Path, default=ORACLE,
                   help="the built Rust example (cargo build --release --example gpu_wots)")
    a = p.parse_args()
    if not 2 <= a.reps <= 20 or any(not 1 <= n <= 262144 for n in a.sizes):
        p.error("reps must be 2..20 and sizes 1..262144")
    probe = a.probe.resolve(strict=True)
    oracle = a.oracle.resolve(strict=True)
    rows = []
    with tempfile.TemporaryDirectory() as tmp:
        for size in a.sizes:
            d = Path(tmp) / str(size)
            call([oracle, "gen", size, d, a.hash], "fixture")
            data, want, keys = ((d / f).read_bytes() for f in ("in.bin", "want.bin", "keys.bin"))
            out = d / "out.bin"
            cpu = []
            for _ in range(a.reps):
                out.unlink(missing_ok=True)
                probe_args = [probe, "cpu"] + (["--sha256"] if a.hash == "sha256" else []) + [d / "in.bin", out]
                times = positive(call(probe_args, "probe cpu"), "probe cpu")
                if len(times) != 1:
                    raise RuntimeError(f"probe cpu: expected 1 time, got {times}")
                cpu += times
                rejected = checked(out.read_bytes(), want, keys, "probe cpu")
            gpu = None
            if a.gpu:
                out.unlink(missing_ok=True)
                probe_args = [probe, "gpu"] + (["--sha256"] if a.hash == "sha256" else []) + [d / "in.bin", out, a.reps]
                gpu = positive(call(probe_args, "probe gpu"), "probe gpu")
                if len(gpu) != 3:
                    raise RuntimeError(f"probe gpu: expected 3 times, got {gpu}")
                checked(out.read_bytes(), want, keys, "probe gpu")
            threads, one, alln = call([oracle, "bench", d, a.reps, a.hash], "rust baseline").split()
            one, alln = positive(f"{one} {alln}", "rust baseline")
            rows.append((size, rejected, hash_units(data, a.hash), int(threads), one, alln,
                         statistics.median(cpu), gpu, a.hash))
    print("All outputs matched tesseract::wots::pk_from_sig byte for byte; "
          "tampered records were exactly the rejected ones. Synthetic public inputs only.")
    print("sigs rejected engine median_ms sigs_per_s")
    for size, rej, comp, threads, one, alln, cpu, gpu, hash_name in rows:
        line = lambda name, s: print(f"{size} {rej} {name} {s * 1e3:.3f} {size / s:.0f}")
        line("rust-1-thread", one)
        line(f"rust-{threads}-threads", alln)
        line("cpp-1-thread", cpu)
        if gpu:
            init, e2e, kern = gpu
            line("gpu-end-to-end", e2e)
            line("gpu-kernels", kern)
            print(f"{size} {rej} gpu-context-init {init * 1e3:.3f} -")
            unit = "Gblocks/s" if hash_name == "sha256" else "Gcompressions/s"
            print(f"{size} {rej} gpu-kernel-hash-rate {comp / kern / 1e9:.3f} {unit}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as exc:
        raise SystemExit(f"Benchmark refused: {exc}") from None
