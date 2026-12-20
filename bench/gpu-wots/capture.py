#!/usr/bin/env python3
"""Issue #562 during-kernel capture driver for bench/gpu-wots.

Generates one BLAKE2b batch-131072 fixture with the Rust oracle, runs the
probe's gpu-capture mode with the NVML poller on and off (60 timed reps,
same per-rep work as gpu mode), byte-checks the output against the oracle,
and prints during-kernel medians from the trace: a sample counts only if
it falls inside a rep host bracket around the kernel launches + sync.
Poller overhead is read off the no-poller control's medians, not assumed.
Issue #569 adds per-rep trace lines, a '# pci' header, and a
--matched-with matched-clock subset analysis (<=50 MHz SM, rep-index paired).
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


def parse_trace(path):
    rows, reps, pci = [], {}, None
    for line in Path(path).read_text().splitlines():
        if line.startswith("# pci "):
            pci = line[2:]
        elif line.startswith("# rep "):
            fields = dict(kv.split("=", 1) for kv in line.split()[3:])
            reps[int(line.split()[2])] = {
                "kern_ms": float(fields["kern_ms"]),
                "e2e_s": float(fields["e2e_s"]),
                "win_start": float(fields["win_start"]),
                "win_end": float(fields["win_end"]),
            }
        elif not line or line.startswith("#") or line.startswith("t\t"):
            continue
        else:
            f = line.split("\t")
            rows.append((float(f[0]), float(f[1]), float(f[2]), float(f[3]), float(f[4]), float(f[5]), int(f[6])))
    return rows, reps, pci


def rep_sm_medians(rows, reps):
    out = {}
    for i, r in reps.items():
        inside = [row[1] for row in rows if r["win_start"] <= row[0] <= r["win_end"]]
        if inside:
            out[i] = statistics.median(inside)
    return out


def matched_analysis(self_path, self_gpu, other_path, other_gpu):
    _, self_reps, _ = parse_trace(self_path)
    _, other_reps, _ = parse_trace(other_path)
    self_sm = rep_sm_medians(parse_trace(self_path)[0], self_reps)
    other_sm = rep_sm_medians(parse_trace(other_path)[0], other_reps)
    common = sorted(set(self_sm) & set(other_sm))
    matched = [i for i in common if abs(self_sm[i] - other_sm[i]) <= 50]
    by_gpu = {self_gpu: (self_reps, self_sm), other_gpu: (other_reps, other_sm)}
    def kern_median(gpu, idxs):
        return statistics.median([by_gpu[gpu][0][i]["kern_ms"] for i in idxs if i in by_gpu[gpu][0]])
    all0, all1 = sorted(by_gpu[0][0]), sorted(by_gpu[1][0])
    print(f"matched (<=50 MHz SM, rep-index paired): n={len(matched)} reps {matched}")
    if matched:
        m0, m1 = kern_median(0, matched), kern_median(1, matched)
        print(f"  matched kern medians: GPU0={m0:.3f}ms GPU1={m1:.3f}ms ratio GPU0/GPU1={m0/m1:.4f}x")
        print(f"  matched SM medians (overall over matched reps): GPU0={statistics.median([by_gpu[0][1][i] for i in matched]):.0f}MHz GPU1={statistics.median([by_gpu[1][1][i] for i in matched]):.0f}MHz")
    print(f"  all-rep kern medians: GPU0={kern_median(0, all0):.3f}ms (n={len(all0)}) GPU1={kern_median(1, all1):.3f}ms (n={len(all1)}) ratio={kern_median(0, all0)/kern_median(1, all1):.4f}x")


def reduce_trace(path):
    rows, reps, pci = parse_trace(path)
    if pci:
        print(f"pci: {pci}")
    intervals = [rows[j][0] - rows[j - 1][0] for j in range(1, len(rows))]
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
    p.add_argument("--matched-with", type=Path, default=None,
                   help="other card's poller trace (issue #569 matched-subset analysis)")
    p.add_argument("--matched-gpu-index", type=int, default=None)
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
            if a.matched_with is not None:
                if a.matched_gpu_index is None:
                    raise RuntimeError("--matched-with requires --matched-gpu-index")
                matched_analysis(trace, a.gpu_index, a.matched_with, a.matched_gpu_index)


if __name__ == "__main__":
    try:
        main()
    except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as exc:
        raise SystemExit(f"Capture refused: {exc}") from None
