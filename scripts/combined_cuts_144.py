#!/usr/bin/env python3
"""Issue #144 runner: the one combined-gossip cell PR #141 left unmeasured —
fanoutadv=1 at topo=rand:3 — plus its 18 same-seed rand:3 controls.

Extends scripts/combined_cuts_134.py's CONFIGS with the six f=1 rand:3 tags
(honest and equivocate, seeds 0/1/2), re-runs the rand:3 controls of the #134
matrix on the current tree, and runs everything in parallel worker threads.

Usage: python scripts/combined_cuts_144.py [--jobs N] [--force]
Results: bench/results/combined-144-rand3-f1.jsonl by default
(RUN144_OUT / NETSIM_BIN / NETSIM_CWD override the defaults, same as the
#134 runner). Every record carries rc, secs and the parsed metrics.
"""
import json, os, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import combined_cuts_134 as base  # CONFIGS, extract, BIN, CWD, ROOT, scenario bases

ROOT = base.ROOT
OUT = os.environ.get(
    "RUN144_OUT", os.path.join(ROOT, "bench", "results", "combined-144-rand3-f1.jsonl")
)

# The six new cells: fanoutadv=1 at topo=rand:3, both scenarios, seeds 0/1/2.
for s in (0, 1, 2):
    base.CONFIGS[f"x-honest-rand3-f1-s{s}"] = {
        "scen": "honest",
        "args": base.H_BASE + [f"seed={s}", "topo=rand:3", "fanoutadv=1"],
    }
    base.CONFIGS[f"x-equiv-rand3-f1-s{s}"] = {
        "scen": "equiv",
        "args": base.E_BASE + [f"seed={s}", "topo=rand:3", "fanoutadv=1"],
    }

# The 18 controls re-run on the current tree (same tags/invocations as #134).
CONTROLS = (
    [f"c-honest-rand3-s{s}" for s in (0, 1, 2)]
    + [f"x-honest-rand3-f{f}-s{s}" for f in (2, 3) for s in (0, 1, 2)]
    + ["c-equiv-rand3-s0", "c-equiv-rand3", "c-equiv-rand3-s2"]
    + [f"x-equiv-rand3-f{f}-s{s}" for f in (2, 3) for s in (0, 1, 2)]
)
NEW = (
    [f"x-honest-rand3-f1-s{s}" for s in (0, 1, 2)]
    + [f"x-equiv-rand3-f1-s{s}" for s in (0, 1, 2)]
)
TAGS = CONTROLS + NEW


def run_one(tag):
    cfg = base.CONFIGS[tag]
    t0 = time.time()
    try:
        p = subprocess.run(
            [base.BIN] + cfg["args"],
            capture_output=True,
            text=True,
            timeout=900,
            cwd=base.CWD,
        )
        rc, out, err = p.returncode, p.stdout, p.stderr
    except subprocess.TimeoutExpired:
        rc, out, err = -1, "", "timeout after 900s"
    dt = time.time() - t0
    rec = {
        "tag": tag,
        "scen": cfg["scen"],
        "args": cfg["args"],
        "rc": rc,
        "secs": round(dt, 1),
        "metrics": base.extract(out),
    }
    if rc != 0:
        rec["stderr_tail"] = err[-500:]
    print(f"{tag}: rc={rc} {dt:.1f}s", flush=True)
    return tag, rec


def parse_args(argv):
    """Strict CLI (issue #266): [--jobs N] [--force], nothing else.

    --jobs=1 used to be silently ignored (6 workers ran), extra
    arguments were dropped, and a missing/zero jobs value crashed with
    a traceback. Anything else exits 2 naming the argument, before any
    run or output file is touched.
    """
    force = False
    jobs = None
    i = 0
    while i < len(argv):
        a = argv[i]
        if a == "--force" and not force:
            force = True
            i += 1
        elif a == "--jobs" and jobs is None and i + 1 < len(argv) \
                and argv[i + 1].isascii() and argv[i + 1].isdigit() and int(argv[i + 1]) > 0:
            jobs = int(argv[i + 1])
            i += 2
        else:
            print(f"combined_cuts_144.py: unexpected argument {a!r} "
                  "(usage: python scripts/combined_cuts_144.py [--jobs N] [--force])",
                  file=sys.stderr)
            sys.exit(2)
    return force, 6 if jobs is None else jobs


def main():
    force, jobs = parse_args(sys.argv[1:])
    # Issue #403: read the existing file even under --force, so an
    # invented tag fails closed instead of being silently dropped by
    # the rewrite, and skip only an exact-identity latest rc=0 record
    # -- a wrong-identity or later-failed tag re-runs.
    latest, unknown = base.latest_records(
        base.read_records(OUT, "combined_cuts_144.py", missing_ok=True), TAGS)
    base.refuse_unknown(unknown, OUT, "combined_cuts_144.py")
    done = set() if force else {
        t for t, r in latest.items() if base.done_record(r, base.CONFIGS[t])}
    todo = [t for t in TAGS if t not in done]
    missing = [t for t in todo if t not in base.CONFIGS]
    if missing:
        print(f"missing configs: {missing}")
        sys.exit(1)
    # Issue #445: open without truncating before any simulation. An
    # unwritable output used to be discovered only after the whole
    # in-memory matrix had run, and the previous evidence must stay
    # in place until the rewrite below.
    out_f = base.open_output(OUT, "combined_cuts_144.py")
    try:
        print(f"{len(todo)} runs, {jobs} workers -> {OUT}", flush=True)
        recs = {}
        with ThreadPoolExecutor(max_workers=jobs) as ex:
            for tag, rec in ex.map(run_one, todo):
                recs[tag] = rec
        # Merge with the checked records already in OUT (latest per tag,
        # unknowns refused above), rewrite in TAGS order. The snapshot
        # read at the start is the one judged; re-reading here would let
        # an unchecked record into the rewrite.
        all_recs = dict(latest)
        all_recs.update(recs)
        base.write_output(
            out_f, OUT, "combined_cuts_144.py",
            "".join(json.dumps(all_recs[tag]) + "\n"
                    for tag in TAGS if tag in all_recs),
            rewrite=True)
    finally:
        out_f.close()
    # Issue #437: rc=0 whose output does not extract completely
    # (report drift, an empty stub) is a failed run too -- the record
    # stays in the file for inspection, and resume re-runs it because
    # it is not a done record.
    for tag in todo:
        rec = recs[tag]
        problems = base.metric_problems(base.CONFIGS[tag], rec["metrics"]) \
            if rec["rc"] == 0 else []
        if problems:
            print(f"{tag}: missing/malformed metrics: "
                  f"{', '.join(problems)}", file=sys.stderr)
    # Judge the merged file, not only this pass: on a resumed run the
    # previously-done tags are absent from `recs` and are not failures.
    # Done is the shared check, so a fresh record with incomplete
    # metrics fails here exactly as resume would re-run it (#437).
    bad = [t for t in TAGS
           if not base.done_record(all_recs.get(t), base.CONFIGS[t])]
    print(f"done: {sum(t in all_recs for t in TAGS)} tags in {OUT}; failed/missing/incomplete: {bad or 'none'}")
    if bad:
        sys.exit(2)


if __name__ == "__main__":
    main()
