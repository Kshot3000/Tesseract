#!/usr/bin/env python3
"""Issue #562 during-kernel capture driver for bench/gpu-wots.

Generates one BLAKE2b batch-131072 fixture with the Rust oracle, runs the
probe's gpu-capture mode with the NVML poller on and off (60 timed reps,
same per-rep work as gpu mode), byte-checks the output against the oracle,
and prints during-kernel medians from the trace: a sample counts only if
it falls inside a rep host bracket around the kernel launches + sync.
Poller overhead is read off the no-poller control's medians, not assumed.
"""
import argparse
import os
import statistics
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ORACLE = ROOT / "target" / "release" / "examples" / "gpu_wots"


def call(args, env, what):
    r = subprocess.run([str(a) for a in args], capture_output=True, text=True, env=env, timeout=600)
    if r.returncode:
        raise RuntimeError(f"{what} failed ({r.returncode}): {r.stderr.strip()}")
    return r.stdout.strip()


def medians(rows, idx):
    vals = sorted(r[idx] for r in rows)
    return vals[len(vals) // 2] if len(vals) % 2 else (vals[len(vals) // 2 - 1] + vals[len(vals) // 2]) / 2


def reduce_trace(path):
    rows, intervals = [], []
    prev = None
    for line in Path(path).read_text().splitlines():
        if not line or line.startswith("#") or line.startswith("t\t"):
            continue
        f = line.split("\t")
        row = (float(f[0]), float(f[1]), float(f[2]), float(f[3]), float(f[4]), float(f[5]), int(f[6]))
        if prev is not None:
            intervals.append(row[0] - prev)
        prev = row[0]
        rows.append(row)
    inside = [r for r in rows if r[6] == 1]
    outside = [r for r in rows if r[6] == 0]
    def summ(rs):
        if not rs:
            return "no samples"
        return (f"n={len(rs)} sm={medians(rs,1):.0f}MHz mem={medians(rs,2):.0f}MHz "
                f"power={medians(rs,3):.1f}W temp={medians(rs,4):.1f}C util={medians(rs,5):.0f}%")
    print(f"trace {path}: total {summ(rows)}; interval_median={statistics.median(intervals)*1000:.2f}ms" if intervals else f"trace {path}: total {summ(rows)}")
    print(f"  during-kernel: {summ(inside)}")
    print(f"  outside-kernel: {summ(outside)}")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("probe", type=Path)
    p.add_argument("--gpu-index", type=int, required=True)
    p.add_argument("--reps", type=int, default=60)
    p.add_argument("--workdir", type=Path, required=True)
    p.add_argument("--oracle", type=Path, default=ORACLE)
    a = p.parse_args()
    if not 2 <= a.reps <= 200:
        p.error("reps must be 2..200")
    env = dict(os.environ)
    env["CUDA_VISIBLE_DEVICES"] = str(a.gpu_index)
    d = a.workdir / str(a.gpu_index)
    d.mkdir(parents=True, exist_ok=True)
    call([a.oracle, "gen", "131072", d, "blake2b"], env, "fixture")
    want = (d / "want.bin").read_bytes()
    for label, extra in (("poller", []), ("no-poller", ["--no-poller"])):
        trace = d / f"capture-{label}.tsv"
        out = d / f"out-{label}.bin"
        report = call([a.probe, "gpu-capture", d / "in.bin", out, a.reps, trace] + extra, env, f"gpu-capture {label}")
        if out.read_bytes() != want:
            raise RuntimeError(f"gpu-capture {label}: output differs from the Rust oracle")
        init, e2e, kern = (float(x) for x in report.split())
        print(f"gpu-{label} init={init*1e3:.3f}ms e2e={e2e*1e3:.3f}ms kernels={kern*1e3:.3f}ms sigs_per_s={131072/e2e:.0f}")
        if label == "poller":
            reduce_trace(trace)


if __name__ == "__main__":
    try:
        main()
    except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as exc:
        raise SystemExit(f"Capture refused: {exc}") from None
