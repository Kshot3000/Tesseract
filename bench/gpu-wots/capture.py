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
            entry = {
                "kern_ms": float(fields["kern_ms"]),
                "e2e_s": float(fields["e2e_s"]),
                "win_start": float(fields["win_start"]),
                "win_end": float(fields["win_end"]),
                "start_sm_mhz": int(fields["start_sm_mhz"]) if "start_sm_mhz" in fields else None,
                "start_temp_c": int(fields["start_temp_c"]) if "start_temp_c" in fields else None,
                "cool_s": float(fields["cool_s"]) if "cool_s" in fields else 0.0,
            }
            reps[int(line.split()[2])] = entry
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


def run_one_poller(probe, gpu_index, reps, workdir, oracle, label, cooldown_temp=None):
    """One poller-only gpu-capture block; oracle byte-check; returns (trace, report)."""
    env = dict(os.environ)
    env["CUDA_VISIBLE_DEVICES"] = str(gpu_index)
    d = workdir / str(gpu_index) / label
    d.mkdir(parents=True, exist_ok=True)
    call([oracle, "gen", "131072", d, "blake2b"], env, "fixture")
    want = (d / "want.bin").read_bytes()
    trace = d / "capture-poller.tsv"
    out = d / "out-poller.bin"
    extra = ["--cooldown", str(cooldown_temp)] if cooldown_temp is not None else []
    report = call([probe, "gpu-capture", d / "in.bin", out, reps, trace] + extra, env, f"gpu-capture {label}")
    if out.read_bytes() != want:
        raise RuntimeError(f"gpu-capture {label}: output differs from the Rust oracle")
    return trace, report


def interleave_analysis(blocks):
    """blocks: list of (gpu_index, trace_path) in run order. Pairs the k-th
    block of each card by ordinal, then rep index; matched iff the
    during-kernel SM medians differ by <=50 MHz."""
    per_card = {0: [], 1: []}
    for gpu, trace in blocks:
        rows, reps, _ = parse_trace(trace)
        per_card[gpu].append((reps, rep_sm_medians(rows, reps)))
    pairs = min(len(per_card[0]), len(per_card[1]))
    matched = []  # (block ordinal, rep)
    for b in range(pairs):
        (r0, sm0), (r1, sm1) = per_card[0][b], per_card[1][b]
        for i in sorted(set(sm0) & set(sm1)):
            if abs(sm0[i] - sm1[i]) <= 50:
                matched.append((b, i))
    def kern_at(gpu, b, i):
        reps, _ = per_card[gpu][b]
        return reps[i]["kern_ms"]
    print(f"interleave matched (<=50 MHz SM, ordinal-block + rep paired): n={len(matched)} pairs {matched}")
    if matched:
        m0 = statistics.median([kern_at(0, b, i) for b, i in matched])
        m1 = statistics.median([kern_at(1, b, i) for b, i in matched])
        print(f"  matched kern medians: GPU0={m0:.3f}ms GPU1={m1:.3f}ms ratio GPU0/GPU1={m0/m1:.4f}x")
    for gpu in (0, 1):
        all_kern = [kern_at(gpu, b, i) for b, (reps, _) in enumerate(per_card[gpu]) for i in reps]
        cool = sum(r.get("cool_s", 0.0) for (reps, _) in per_card[gpu] for r in reps.values())
        print(f"  GPU{gpu} all-block kern median={statistics.median(all_kern):.3f}ms (blocks={len(per_card[gpu])}, reps={len(all_kern)}, total cool_s={cool:.1f})")
    # Rep-start state: temp range over which GPU0 starts reps at >=1650 MHz.
    starts = [(r["start_temp_c"], r["start_sm_mhz"]) for (reps, _) in per_card[0] for r in reps.values()
              if r.get("start_sm_mhz") is not None and r.get("start_temp_c") is not None]
    hot = [t for t, s in starts if s >= 1650]
    print(f"  GPU0 rep-start records: n={len(starts)}; start_sm>=1650MHz: n={len(hot)}"
          + (f", temp range {min(hot)}-{max(hot)} C" if hot else ", no rep started at >=1650 MHz"))
    if starts:
        print(f"  GPU0 rep-start temp range (all): {min(t for t, _ in starts)}-{max(t for t, _ in starts)} C; "
              f"start SM range: {min(s for _, s in starts)}-{max(s for _, s in starts)} MHz")
    return matched


def run_interleaved(a):
    blocks = []
    for b in range(a.blocks):
        gpu = a.start_gpu if b % 2 == 0 else 1 - a.start_gpu
        trace, report = run_one_poller(a.probe, gpu, a.reps, a.workdir, a.oracle, f"block{b}", cooldown_temp=a.cooldown_temp)
        init, e2e, kern = (float(x) for x in report.split())
        print(f"block {b} GPU{gpu} init={init*1e3:.3f}ms e2e={e2e*1e3:.3f}ms kernels={kern*1e3:.3f}ms sigs_per_s={131072/e2e:.0f}")
        reduce_trace(trace)
        blocks.append((gpu, trace))
        if b + 1 < a.blocks:
            print(f"cooldown {a.cooldown:.1f}s before block {b+1} (GPU{1 - a.start_gpu if b % 2 == 0 else a.start_gpu})")
            import time
            time.sleep(a.cooldown)
    return interleave_analysis(blocks)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("probe", type=Path)
    p.add_argument("--gpu-index", type=int, default=None,
                   help="physical card for single-card runs (required unless --interleave)")
    p.add_argument("--reps", type=int, default=60)
    p.add_argument("--workdir", type=Path, required=True)
    p.add_argument("--oracle", type=Path, default=ORACLE)
    p.add_argument("--matched-with", type=Path, default=None,
                   help="other card's poller trace (issue #569 matched-subset analysis)")
    p.add_argument("--matched-gpu-index", type=int, default=None)
    # Issue #576: alternating-order interleaved blocks with cooldown.
    p.add_argument("--interleave", action="store_true",
                   help="alternate GPU0/GPU1 blocks (poller only), then paired matched analysis")
    p.add_argument("--blocks", type=int, default=6, help="interleave blocks (even; 3 per card)")
    p.add_argument("--cooldown", type=float, default=30.0, help="idle seconds between interleave blocks")
    p.add_argument("--cooldown-temp", type=int, default=75, help="probe between-rep cooldown threshold in C (interleave blocks, poller only)")
    p.add_argument("--start-gpu", type=int, default=0, help="first card in interleave order (0 or 1)")
    a = p.parse_args()
    if not 2 <= a.reps <= 200:
        p.error("reps must be 2..200")
    if a.interleave:
        if a.blocks < 2 or a.blocks % 2:
            p.error("--blocks must be even and >= 2")
        if a.start_gpu not in (0, 1):
            p.error("--start-gpu must be 0 or 1")
        if a.cooldown < 0:
            p.error("--cooldown must be >= 0")
        if a.matched_with is not None:
            p.error("--matched-with is for single-card runs, not --interleave")
        run_interleaved(a)
        return
    if a.gpu_index is None:
        p.error("--gpu-index is required for single-card runs")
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
