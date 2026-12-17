#!/usr/bin/env python3
"""Issue #134 runner: run netsim configs, extract report figures, append JSONL.

Usage: python scripts/combined_cuts_134.py [--force] TAG [TAG ...]
       (no TAGs = all)
Results: bench/results/combined-134.jsonl by default. Build the release
netsim binary first; RUN134_OUT, NETSIM_BIN and NETSIM_CWD override the
repository-relative defaults.
"""
import json, math, os, re, subprocess, sys, time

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

# Issue #403: a record is the run its tag names, not the tag alone.
# The runners write scen/args/secs beside every tag; until now nothing
# read them back, so the wrong invocation under a tag, an invented tag,
# or identity fields deleted outright passed both tables and both
# runners. These checks are shared by all four scripts (the #144 runner
# and both table generators already import this module) so the four
# cannot drift apart again.

def _refuse(prog, msg):
    print(f"{prog}: {msg}", file=sys.stderr)
    sys.exit(2)

def read_records(path, prog, missing_ok=False):
    """Every JSONL record in path, or a named exit 2 (#266/#282).

    A missing file is an empty resume file only for a runner that says
    so; a table generator with no input has nothing to verify. Blank
    lines carry no record. Anything that is not a runner record --
    invalid JSON, not an object, a non-string tag, an rc that is not an
    int (False == 0 in Python, so a bool rc is not a success), or no
    metrics object -- refuses by file and line, never a traceback.
    scen/args/secs are judged by the identity checks below, not here:
    a runner re-runs a tag whose identity is wrong instead of dying.
    """
    try:
        # Bytes decoded once, not text readlines: an incremental
        # decoder reports a bad byte relative to its current chunk,
        # so the named offset was wrong on every real evidence file.
        with open(path, "rb") as f:
            lines = f.read().decode("utf-8").split("\n")
    except FileNotFoundError as e:
        if missing_ok:
            return []
        _refuse(prog, f"cannot read {path}: {e.strerror or e}")
    except OSError as e:
        _refuse(prog, f"cannot read {path}: {e.strerror or e}")
    except UnicodeDecodeError as e:
        # A corrupt evidence file is malformed input, not a crash.
        _refuse(prog, f"cannot read {path}: invalid UTF-8 at byte {e.start}")
    records = []
    for n, line in enumerate(lines, 1):
        if not line.strip():
            continue
        try:
            r = json.loads(line)
        except json.JSONDecodeError as e:
            _refuse(prog, f"{path}:{n}: invalid JSON ({e.msg})")
        except (ValueError, RecursionError):
            # The parser's other refusals -- an integer past the digit
            # limit, nesting past the recursion limit -- are the same
            # malformed line, named the same way.
            _refuse(prog, f"{path}:{n}: invalid JSON (unparseable record)")
        if not isinstance(r, dict) or type(r.get("tag")) is not str \
                or type(r.get("rc")) is not int \
                or not isinstance(r.get("metrics"), dict):
            _refuse(prog, f"{path}:{n}: not a runner record (tag/rc/metrics)")
        records.append(r)
    return records

def exact_identity(r, cfg):
    """The record names cfg's exact invocation: scenario, and the args
    list itself -- order and types included, so a reordered, extended,
    stringified or deleted args field is a different run."""
    args = r.get("args")
    return type(r.get("scen")) is str and r["scen"] == cfg["scen"] \
        and type(args) is list and all(type(a) is str for a in args) \
        and args == cfg["args"]

def valid_secs(r):
    secs = r.get("secs")
    if type(secs) not in (int, float):
        return False
    try:
        # math.isfinite converts an int to float, and an int too large
        # for that (10**400 in review) raised OverflowError instead of
        # simply not being a duration a runner could have written.
        return math.isfinite(secs) and secs >= 0
    except OverflowError:
        return False

def metric_problems(cfg, metrics):
    """Metric keys that keep a record from being this config's evidence
    (issue #437), in required-then-file order.

    The key set is exact, derived from the config's args the way
    netsim emits the report: the core figures always, watch only
    under watch=, topo only under topo=, fanout only under a fanout
    bound, equiv only for an equivocating/coordinating adversary,
    and under late= exactly one of the scripted path's two lines.
    A key the config cannot produce is a problem, not decoration.
    Every capture is the extractor's: its exact group count, every
    capture a string. Fresh records carry tuples, JSONL records
    lists; both are the same capture. Values themselves are not
    judged here: a complete record of wrong numbers is the table
    checks' job, not this one.
    """
    if not isinstance(metrics, dict):
        return ["metrics"]
    args = dict(a.split("=", 1) for a in cfg["args"])
    need = ["resub", "ownrec", "chain", "rollbacks", "prefix",
            "prefix_slots", "forged"]
    if "watch" in args:
        need.append("watch")
    if float(args.get("adv", 0)) > 0 \
            and args.get("mode") in ("equivocate", "coordinate"):
        need.append("equiv")
    if "topo" in args:
        need.append("topo")
    if any(k in args for k in ("fanout", "fanoutadv", "fanoutknow")):
        need.append("fanout")
    late = [k for k in ("late_land", "late_fail") if k in metrics] \
        if "late" in args else []
    problems = []
    if "late" in args and len(late) != 1:
        problems.append("late_land/late_fail")
    for k in need + late + [k for k in metrics
                            if k not in need and k not in late]:
        v = metrics.get(k)
        if k not in need and k not in late \
                or type(v) not in (list, tuple) \
                or len(v) != re.compile(RE[k]).groups \
                or not all(type(c) is str for c in v):
            problems.append(k)
    return problems

def done_record(r, cfg):
    """The only record a runner may skip and a table may print: the
    latest record for the tag, exact identity, rc=0, a real duration,
    and the complete metrics the record exists to carry (#437 -- a
    stripped record used to skip forever instead of re-running)."""
    return r is not None and r["rc"] == 0 and exact_identity(r, cfg) \
        and valid_secs(r) and not metric_problems(cfg, r["metrics"])

def latest_records(records, expected):
    """(latest record per expected tag, unknown tags in file order).

    Latest wins (#282): a corrected re-run appended after a wrong or
    failed one is the record, and a wrong or failed re-run cannot hide
    behind the stale success before it. A tag outside the expected set
    is unknown however many times it appears.
    """
    wanted = set(expected)
    latest, unknown = {}, []
    for r in records:
        if r["tag"] in wanted:
            latest[r["tag"]] = r
        elif r["tag"] not in unknown:
            unknown.append(r["tag"])
    return latest, unknown

def refuse_unknown(unknown, path, prog):
    # A runner never silently discards an invented tag (the #144 rewrite
    # used to drop it) and never runs beside one: the file is not this
    # runner's output until a person says what the extra record is.
    if unknown:
        _refuse(prog, f"{path}: unknown tag(s), not in this runner's "
                      f"configs: {', '.join(unknown)}")

def open_output(path, prog, append=False):
    """The output handle, opened before simulation work (issue #445).

    Creating a missing file is fine; truncating an existing one is
    not -- the #144 runner rewrites only after its matrix finishes,
    so its previous evidence must survive the runs, and the #134
    runner appends. A path that cannot be written (a missing parent,
    a read-only file) is the same named exit 2 as every other runner
    refusal, before netsim is called at all.

    An appended file that does not end in a newline gets the missing
    separator here (issue #477): read_records accepts a last record
    without one, so without this the next record landed on the same
    line and the whole evidence file stopped parsing.
    """
    flags = os.O_CREAT | os.O_RDWR | (os.O_APPEND if append else 0)
    try:
        fd = os.open(path, flags, 0o666)
        size = os.fstat(fd).st_size if append else 0
        separator = False
        if size > 0:
            os.lseek(fd, size - 1, os.SEEK_SET)
            separator = os.read(fd, 1) != b"\n"
    except OSError as e:
        _refuse(prog, f"cannot write {path}: {e.strerror or e}")
    f = os.fdopen(fd, "a" if append else "r+", encoding="utf-8")
    if separator:
        write_output(f, path, prog, "\n")
    return f

def write_output(f, path, prog, text, rewrite=False):
    try:
        if rewrite:
            f.seek(0)
            f.truncate()
        f.write(text)
        f.flush()
    except OSError as e:
        _refuse(prog, f"cannot write {path}: {e.strerror or e}")


def run_netsim(args, timeout):
    """(rc, stdout, stderr) for one netsim invocation, shared by both
    runners so they cannot drift (issue #467).

    A run that never produced a report is a failed record, never a
    traceback that loses the rest of the matrix: a timeout (#266), a
    spawn failure -- a missing or non-executable NETSIM_BIN, a
    missing NETSIM_CWD -- and output that does not decode alike are
    rc=-1 with the reason where the record's stderr_tail goes, so
    resume, the tables and the exit-2 judgment need no new cases.
    Undecodable output is refused, never errors="replace": metrics
    extracted from corrupt bytes are not evidence.
    """
    try:
        p = subprocess.run([BIN] + args, capture_output=True, text=True,
                           timeout=timeout, cwd=CWD)
        return p.returncode, p.stdout, p.stderr
    except subprocess.TimeoutExpired:
        return -1, "", f"timeout after {timeout}s"
    except OSError as e:
        return -1, "", f"cannot run netsim: {e}"
    except UnicodeDecodeError as e:
        return -1, "", f"cannot decode netsim output: {e}"


def run_one(tag, out_f):
    cfg = CONFIGS[tag]
    t0 = time.time()
    rc, out, err = run_netsim(cfg["args"], 600)
    dt = time.time() - t0
    rec = {"tag": tag, "scen": cfg["scen"], "args": cfg["args"],
           "rc": rc, "secs": round(dt, 1), "metrics": extract(out)}
    if rc != 0:
        rec["stderr_tail"] = err[-500:]
    write_output(out_f, OUT, "combined_cuts_134.py", json.dumps(rec) + "\n")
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
    # Issue #403: skip only an exact-identity latest rc=0 record. The
    # old any-rc=0-ever tag set skipped the wrong invocation under a
    # tag, and a later failed re-run behind a stale success.
    latest, unknown = latest_records(
        read_records(OUT, "combined_cuts_134.py", missing_ok=True), CONFIGS)
    refuse_unknown(unknown, OUT, "combined_cuts_134.py")
    done = {t for t, r in latest.items() if done_record(r, CONFIGS[t])}
    # Issue #445: an output that cannot be appended to refuses before
    # the first simulation, not after it. A skip-only invocation
    # writes nothing, so it needs no writable output.
    todo = [t for t in tags if force or t not in done]
    out_f = open_output(OUT, "combined_cuts_134.py", append=True) \
        if todo else None
    bad = []
    try:
        for tag in tags:
            if tag in done and not force:
                print(f"{tag}: skip (already done)")
                continue
            rec = run_one(tag, out_f)
            # Issue #437: rc=0 whose output does not extract completely
            # (report drift, an empty stub) is a failed run too -- the
            # record stays in the file for inspection, and resume re-runs
            # it because it is not a done record.
            problems = metric_problems(CONFIGS[tag], rec["metrics"]) \
                if rec["rc"] == 0 else []
            if problems:
                print(f"{tag}: missing/malformed metrics: "
                      f"{', '.join(problems)}", file=sys.stderr)
            if rec["rc"] != 0 or problems:
                bad.append(tag)
    finally:
        if out_f is not None:
            out_f.close()
    if bad:
        # Issue #266: failed runs are a failed invocation, as in the
        # #144 runner -- not exit 0 over a file of rc!=0 records.
        print(f"failed runs: {bad}", file=sys.stderr)
        sys.exit(2)

if __name__ == "__main__":
    main()