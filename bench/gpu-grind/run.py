#!/usr/bin/env python3
"""Grinding rate: Rust oracle, Rust CPU attacker, C++ CPU, CUDA GPU.

For each number of candidate nonces: the Rust example builds a synthetic
public pool and writes, for every candidate, the leader counts Tesseract's
own leader::is_leader_exact gives at 10%, 20% and 30% stake (want.bin).
Every probe output must equal want.bin byte for byte before any time is
printed. A mismatch or a refusal is the result: it is printed and the run
stops.
"""
import argparse
import math
import statistics
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ORACLE = ROOT / "target" / "release" / "examples" / "gpu_grind"
MAX_SLOTS, MAX_WORK = 1 << 20, 1 << 28


def call(args, what, timeout=3600):
    r = subprocess.run([str(a) for a in args], capture_output=True, text=True, timeout=timeout)
    if r.returncode:
        raise RuntimeError(f"{what} failed ({r.returncode}): {r.stderr.strip()}")
    return r.stdout.strip()


def positive(text, what):
    vals = [float(x) for x in text.split()]
    if not vals or not all(math.isfinite(v) and v > 0 for v in vals):
        raise RuntimeError(f"{what}: invalid time {text!r}")
    return vals


def checked(out, want, what):
    if out != want:
        raise RuntimeError(f"{what}: output differs from the Rust oracle; refusing timing")


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("probe", type=Path)
    p.add_argument("--gpu", action="store_true", help="require CUDA, never fall back")
    p.add_argument("--candidates", nargs="+", type=int, default=[1, 16, 256])
    p.add_argument("--slots", type=int, default=432000, help="slots per epoch (mainnet: 432000)")
    p.add_argument("--reps", type=int, default=3)
    p.add_argument("--oracle", type=Path, default=ORACLE,
                   help="the built Rust example (cargo build --release --example gpu_grind)")
    a = p.parse_args()
    if not 2 <= a.reps <= 20 or not 1 <= a.slots <= MAX_SLOTS or any(
            not 1 <= k <= MAX_WORK // a.slots for k in a.candidates):
        p.error("reps must be 2..20, slots 1..1048576 and candidates x slots 1..268435456")
    probe = a.probe.resolve(strict=True)
    oracle = a.oracle.resolve(strict=True)
    rows = []
    with tempfile.TemporaryDirectory() as tmp:
        for cands in a.candidates:
            d = Path(tmp) / str(cands)
            call([oracle, "gen", cands, a.slots, d], "fixture")
            want = (d / "want.bin").read_bytes()
            out = d / "out.bin"
            cpu = []
            for _ in range(a.reps):
                out.unlink(missing_ok=True)
                times = positive(call([probe, "cpu", d / "in.bin", out], "probe cpu"), "probe cpu")
                if len(times) != 1:
                    raise RuntimeError(f"probe cpu: expected 1 time, got {times}")
                cpu += times
                checked(out.read_bytes(), want, "probe cpu")
            gpu = None
            if a.gpu:
                out.unlink(missing_ok=True)
                gpu = positive(call([probe, "gpu", d / "in.bin", out, a.reps], "probe gpu"), "probe gpu")
                if len(gpu) != 3:
                    raise RuntimeError(f"probe gpu: expected 3 times, got {gpu}")
                checked(out.read_bytes(), want, "probe gpu")
            threads, one, alln = call([oracle, "bench", d, a.reps], "rust baseline").split()
            one, alln = positive(f"{one} {alln}", "rust baseline")
            rows.append((cands, int(threads), one, alln, statistics.median(cpu), gpu))
    print("All leader counts matched tesseract::leader::is_leader_exact for every candidate, "
          "at 10%, 20% and 30% stake. Synthetic public inputs only.")
    print(f"slots per candidate: {a.slots} (2 BLAKE2b compressions per slot)")
    print("candidates engine median_ms candidates_per_s")
    for cands, threads, one, alln, cpu, gpu in rows:
        # `scored` is how many candidates the timed run covered: the Rust
        # single-thread run scores one candidate, whatever the batch.
        line = lambda name, s, scored=cands: print(f"{cands} {name} {s * 1e3:.3f} {scored / s:.3f}")
        line("rust-1-thread", one, 1)
        line(f"rust-{threads}-threads", alln)
        line("cpp-1-thread", cpu)
        if gpu:
            init, e2e, kern = gpu
            line("gpu-end-to-end", e2e)
            line("gpu-kernel", kern)
            print(f"{cands} gpu-context-init {init * 1e3:.3f} -")
            print(f"{cands} gpu-kernel-hash-rate {2 * cands * a.slots / kern / 1e9:.3f} Gcompressions/s")


if __name__ == "__main__":
    try:
        main()
    except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as exc:
        raise SystemExit(f"Benchmark refused: {exc}") from None
