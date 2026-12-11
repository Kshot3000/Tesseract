#!/usr/bin/env python3
"""Issue #134 runner: run netsim configs, extract report figures, append JSONL.

Usage: python scripts/combined_cuts_134.py [--force] TAG [TAG ...]
       (no TAGs = all)
Results: bench/results/combined-134.jsonl by default. Build the release
netsim binary first; RUN134_OUT, NETSIM_BIN and NETSIM_CWD override the
repository-relative defaults.
"""
import json, os, re, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
OUT = os.environ.get(
    "RUN134_OUT", os.path.join(ROOT, "bench", "results", "combined-134.jsonl")
)
BIN = os.environ.get(
    "NETSIM_BIN",
    os.path.join(
        ROOT, "target", "release", "netsim.exe" if os.name == "nt" else "netsim"
    ),
)
CWD = os.environ.get("NETSIM_CWD", ROOT)

# scenario bases
H_BASE = ["pools=10", "epochs=3", "adv=0", "watch=1"]          # honest (delay 2 default)
E_BASE = ["epochs=3", "adv=0.3", "mode=equivocate", "delay=6", "watch=1"]
L_BASE = ["pools=3", "epochs=3", "late=1:2", "adv=0.3"]  # late (delay 2 default; no watch — adversarial-fanout.md's invocation)
L_WATCH = "watch=1"  # gossip-topology.md's late invocation carries watch=1 (pool-1 deliveries row)

CONFIGS = {}
def add(tag, scen, args):
    CONFIGS[tag] = {"scen": scen, "args": args}

# ---- Step 2 controls: topo-only (gossip-topology.md) ----
add("c-honest-mesh",      "honest", H_BASE + ["seed=0"])
add("c-honest-ring1",     "honest", H_BASE + ["seed=0", "topo=ring:1"])
add("c-honest-rand3-s0",  "honest", H_BASE + ["seed=0", "topo=rand:3"])
add("c-honest-rand3-s1",  "honest", H_BASE + ["seed=1", "topo=rand:3"])
add("c-late-mesh",        "late",   L_BASE + ["seed=0", L_WATCH])
add("c-late-ring1",       "late",   L_BASE + ["seed=0", "topo=ring:1", L_WATCH])
add("c-late-rand1",       "late",   L_BASE + ["seed=0", "topo=rand:1", L_WATCH])
add("c-equiv-mesh",       "equiv",  E_BASE + ["seed=1"])
add("c-equiv-ring1",      "equiv",  E_BASE + ["seed=1", "topo=ring:1"])
add("c-equiv-rand3",      "equiv",  E_BASE + ["seed=1", "topo=rand:3"])

# ---- Step 2 controls: fanoutadv-only (adversarial-fanout.md) ----
add("a-honest-f2", "honest", ["pools=10", "epochs=3", "watch=1", "fanoutadv=2"])
add("a-honest-f3", "honest", ["pools=10", "epochs=3", "watch=1", "fanoutadv=3"])
add("a-late-f2",   "late",   L_BASE + ["seed=0", "fanoutadv=2"])
add("a-late-f3",   "late",   L_BASE + ["seed=0", "fanoutadv=3"])
add("a-equiv-f2",  "equiv",  E_BASE + ["seed=1", "fanoutadv=2"])
add("a-equiv-f3",  "equiv",  E_BASE + ["seed=1", "fanoutadv=3"])

# ---- Step 3 support: same-seed topo-only controls for the combined tables ----
add("c-honest-ring1-s1", "honest", H_BASE + ["seed=1", "topo=ring:1"])
add("c-honest-ring1-s2", "honest", H_BASE + ["seed=2", "topo=ring:1"])
add("c-honest-rand3-s2", "honest", H_BASE + ["seed=2", "topo=rand:3"])
add("c-equiv-ring1-s0",  "equiv",  E_BASE + ["seed=0", "topo=ring:1"])
add("c-equiv-ring1-s2",  "equiv",  E_BASE + ["seed=2", "topo=ring:1"])
add("c-equiv-rand3-s0",  "equiv",  E_BASE + ["seed=0", "topo=rand:3"])
add("c-equiv-rand3-s2",  "equiv",  E_BASE + ["seed=2", "topo=rand:3"])

# ---- mesh seed baselines the published tables lack ----
add("m-honest-s1", "honest", H_BASE + ["seed=1"])
add("m-honest-s2", "honest", H_BASE + ["seed=2"])
add("m-equiv-s0",  "equiv",  E_BASE + ["seed=0"])
add("m-equiv-s2",  "equiv",  E_BASE + ["seed=2"])

# ---- Step 3 combined: honest, seeds 0/1/2 ----
for s in (0, 1, 2):
    add(f"x-honest-ring1-f1-s{s}", "honest", H_BASE + [f"seed={s}", "topo=ring:1", "fanoutadv=1"])
    add(f"x-honest-ring1-f2-s{s}", "honest", H_BASE + [f"seed={s}", "topo=ring:1", "fanoutadv=2"])
    add(f"x-honest-ring1-f3-s{s}", "honest", H_BASE + [f"seed={s}", "topo=ring:1", "fanoutadv=3"])
    add(f"x-honest-rand3-f2-s{s}", "honest", H_BASE + [f"seed={s}", "topo=rand:3", "fanoutadv=2"])
    add(f"x-honest-rand3-f3-s{s}", "honest", H_BASE + [f"seed={s}", "topo=rand:3", "fanoutadv=3"])

# ---- Step 3 combined: equivocate, seeds 0/1/2 ----
for s in (0, 1, 2):
    add(f"x-equiv-ring1-f1-s{s}", "equiv", E_BASE + [f"seed={s}", "topo=ring:1", "fanoutadv=1"])
    add(f"x-equiv-ring1-f2-s{s}", "equiv", E_BASE + [f"seed={s}", "topo=ring:1", "fanoutadv=2"])
    add(f"x-equiv-ring1-f3-s{s}", "equiv", E_BASE + [f"seed={s}", "topo=ring:1", "fanoutadv=3"])
    add(f"x-equiv-rand3-f2-s{s}", "equiv", E_BASE + [f"seed={s}", "topo=rand:3", "fanoutadv=2"])
    add(f"x-equiv-rand3-f3-s{s}", "equiv", E_BASE + [f"seed={s}", "topo=rand:3", "fanoutadv=3"])

# ---- Step 3 combined: late, seeds 0/1/2 (bounds cannot bite at n=3) ----
for s in (0, 1, 2):
    add(f"x-late-ring1-f2-s{s}", "late", L_BASE + [f"seed={s}", "topo=ring:1", "fanoutadv=2", L_WATCH])
    add(f"x-late-ring1-f3-s{s}", "late", L_BASE + [f"seed={s}", "topo=ring:1", "fanoutadv=3", L_WATCH])
    add(f"x-late-rand1-f2-s{s}", "late", L_BASE + [f"seed={s}", "topo=rand:1", "fanoutadv=2", L_WATCH])
    add(f"x-late-rand1-f3-s{s}", "late", L_BASE + [f"seed={s}", "topo=rand:1", "fanoutadv=3", L_WATCH])

RE = {
    "watch": r"gossip deliveries of pool (\d+) registrations to peers: (\d+); re-queues of pool (\d+) registrations after rollbacks: (\d+) by its own node, (\d+) by peers; pool (\d+) blocks forged on a branch missing a registration \(invalid, never published\): (\d+); pool (\d+) blocks on the honest chain by epoch: (\[[^\]]*\])",
    "resub": r"registrations re-submitted after rollbacks: (\d+)",
    "ownrec": r"re-submissions recovered by the submitting pool's own node: (\d+)",
    "chain": r"honest chain length: (\d+) blocks",
    "rollbacks": r"honest rollbacks: (\d+) total, deepest (\d+) blocks",
    "prefix": r"common prefix at depth (\d+): (\w+)",
    "prefix_slots": r"common prefix at depth \d+: \w+ \(slots with honest chains disagreeing: (\d+)\)",
    "equiv": r"equivocations: (\d+); adversary blocks in the honest chain: (\d+) of (\d+) \(([\d.]+)%",
    "forged": r"blocks forged: (\d+); slots with more than one leader: (\d+)",
    "topo": r"^gossip topology: (.*)$",
    "fanout": r"gossip fanout: at most (\d+) peers per registration-gossip send \((.*)\); registration gossip deliveries scheduled: (\d+)",
    "late_land": r"late re-submission: pool (\d+) commitment for epoch (\d+) landed at slot (\d+) in a block forged by pool (\d+); its carrying block rolled back at slot (\d+), after rule 7\.1's window closed \(last on-time landing slot (\d+)\); re-submitted by the mempool: (\w+); re-broadcast by nodes: (\[[^\]]*\]); pool (\d+) blocks in epoch (\d+) invalid for want of the commitment: (\d+); blocks in epoch (\d+) on the honest chain: pool (\d+) (\d+), all other pools (\d+)",
    "late_fail": r"late re-submission: pool (\d+) commitment for epoch (\d+) did not complete the scripted path",
}

def extract(out):
    m = {}
    for key, pat in RE.items():
        rx = re.search(pat, out, re.M)
        if rx:
            m[key] = rx.groups() if rx.groups() else rx.group(0)
    return m

def run_one(tag):
    cfg = CONFIGS[tag]
    t0 = time.time()
    try:
        p = subprocess.run([BIN] + cfg["args"], capture_output=True, text=True,
                           timeout=600, cwd=CWD)
        rc, out, err = p.returncode, p.stdout, p.stderr
    except subprocess.TimeoutExpired:
        # Issue #266: a timeout is a failed record (as in the #144
        # runner), not a traceback that loses the rest of the matrix.
        rc, out, err = -1, "", "timeout after 600s"
    dt = time.time() - t0
    rec = {"tag": tag, "scen": cfg["scen"], "args": cfg["args"],
           "rc": rc, "secs": round(dt, 1), "metrics": extract(out)}
    if rc != 0:
        rec["stderr_tail"] = err[-500:]
    with open(OUT, "a", encoding="utf-8") as f:
        f.write(json.dumps(rec) + "\n")
    print(f"{tag}: rc={rc} {dt:.1f}s watch={rec['metrics'].get('watch')}")
    return rec

def parse_args(argv):
    """Strict CLI (issue #266): [--force] [TAG ...], nothing else.

    Filtering unknown -- flags out turned a typo'd --forc into an empty
    tag list, and empty means every config. Unknown, duplicate or
    malformed arguments exit 2 naming the argument, before any run or
    output file is touched.
    """
    force = False
    tags = []
    for a in argv:
        if a == "--force" and not force:
            force = True
        elif a.startswith("-") or a in tags or a not in CONFIGS:
            print(f"combined_cuts_134.py: unexpected argument {a!r} "
                  "(usage: python scripts/combined_cuts_134.py [--force] [TAG ...])",
                  file=sys.stderr)
            sys.exit(2)
        else:
            tags.append(a)
    return force, tags or list(CONFIGS)

def main():
    force, tags = parse_args(sys.argv[1:])
    done = set()
    if os.path.exists(OUT):
        with open(OUT, encoding="utf-8") as f:
            for line in f:
                r = json.loads(line)
                if r["rc"] == 0:
                    done.add(r["tag"])
    bad = []
    for tag in tags:
        if tag in done and not force:
            print(f"{tag}: skip (already done)")
            continue
        if run_one(tag)["rc"] != 0:
            bad.append(tag)
    if bad:
        # Issue #266: failed runs are a failed invocation, as in the
        # #144 runner -- not exit 0 over a file of rc!=0 records.
        print(f"failed runs: {bad}", file=sys.stderr)
        sys.exit(2)

if __name__ == "__main__":
    main()