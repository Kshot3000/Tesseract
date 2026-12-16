#!/usr/bin/env python3
"""Issue #134 step-3 table generator.

Usage: python scripts/combined_cuts_134_tables.py [jsonl]
       (default: bench/results/combined-134-post137.jsonl)
Prints markdown tables + structural checks to stdout. Exit 2 (issues
#282/#403) when the input is incomplete, a record is not the run
its tag names, or a structural check differs --
the tables still print, but they do not pass.
"""
import json, os, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
if len(sys.argv) > 2 or (len(sys.argv) == 2 and sys.argv[1].startswith("-")):
    # Issue #266: refuse extra/flag arguments instead of ignoring them.
    _bad = sys.argv[2] if len(sys.argv) > 2 else sys.argv[1]
    print(f"combined_cuts_134_tables.py: unexpected argument {_bad!r} (usage: python scripts/combined_cuts_134_tables.py [jsonl])", file=sys.stderr)
    sys.exit(2)
path = (
    sys.argv[1]
    if len(sys.argv) > 1
    else os.path.join(ROOT, "bench", "results", "combined-134-post137.jsonl")
)

sys.path.insert(0, HERE)
import combined_cuts_134 as _runner  # noqa: E402 -- the expected tag set, not a copy

EXPECTED = list(_runner.CONFIGS)
FAILURES = []

recs = {}
# Issue #403: a record is the run its tag names, not the tag alone.
# Expected tags only, and the latest record per tag (#282) must carry
# the config's exact scenario and args list with rc=0 and a real
# duration; the checks are the runner module's, shared by all four
# scripts. Unknown, wrong-identity and malformed-secs records are
# failures below -- the tables still print, but they do not pass.
_latest, _unknown = _runner.latest_records(
    _runner.read_records(path, "combined_cuts_134_tables.py"), EXPECTED)
if _unknown:
    FAILURES.append(f"unknown tags, not in the runner's configs: "
                    f"{', '.join(_unknown)}")
_wrong, _bad_secs = [], []
for _t in EXPECTED:
    _r = _latest.get(_t)
    if _r is None:
        continue
    if not _runner.exact_identity(_r, _runner.CONFIGS[_t]):
        _wrong.append(_t)
    elif _r["rc"] == 0 and not _runner.valid_secs(_r):
        _bad_secs.append(_t)
    elif _r["rc"] == 0:
        recs[_t] = _r["metrics"]
if _wrong:
    FAILURES.append(f"records whose scen/args are not the run their tag "
                    f"names: {', '.join(_wrong)}")
if _bad_secs:
    FAILURES.append(f"records with a missing or malformed secs: "
                    f"{', '.join(_bad_secs)}")
# A record stripped of metrics is incomplete too: None == None would
# otherwise read as IDENTICAL. Lengths are the runner extractor's group
# counts; watch is absent only from the fanoutadv-only late invocation
# (no watch=1), equiv/fanout only where the config carries them.
_GROUPS = {"watch": 9, "resub": 1, "ownrec": 1, "chain": 1, "rollbacks": 2,
           "prefix": 2, "prefix_slots": 1, "forged": 2, "equiv": 4,
           "fanout": 3, "late_land": 15}
for _t in EXPECTED:
    if _t not in recs:
        continue
    _need = ["resub", "ownrec", "chain", "rollbacks", "prefix",
             "prefix_slots", "forged"]
    if not _t.startswith("a-late-"):
        _need.append("watch")
    if "equiv" in _t:
        _need.append("equiv")
    if _t.startswith(("x-", "a-")):
        _need.append("fanout")
    _bad = [k for k in _need + [k for k in ("late_land",) if k in recs[_t]]
            if not isinstance(recs[_t].get(k), list)
            or len(recs[_t][k]) != _GROUPS[k]]
    if _bad:
        print(f"combined_cuts_134_tables.py: {path}: record {_t} has missing/malformed "
              f"metrics: {', '.join(_bad)}", file=sys.stderr)
        sys.exit(2)
_missing = [t for t in EXPECTED if t not in recs
            and t not in _wrong and t not in _bad_secs]
if _missing:
    FAILURES.append(f"missing or rc!=0 records ({len(_missing)} of "
                    f"{len(EXPECTED)}): {', '.join(_missing)}")

def M(tag):
    return recs.get(tag)

def w(m, i):
    return m["watch"][i] if m and "watch" in m else None

def fan(m, i):
    return m["fanout"][i] if m and "fanout" in m else None

def g(m, key, i=0):
    if not m or key not in m:
        return None
    v = m[key]
    return v[i] if isinstance(v, list) and i < len(v) else v

# fields that must be identical between ring:1 f=2/f=3 and topo-only
CORE = ["deliveries", "resub", "ownrec", "requeue_own", "requeue_peer", "invalid",
        "perepoch", "chain", "rollbacks", "rollmax", "prefix"]

def core_fields(m):
    return {
        "deliveries": w(m, 1), "resub": g(m, "resub"), "ownrec": g(m, "ownrec"),
        "requeue_own": w(m, 3), "requeue_peer": w(m, 4), "invalid": w(m, 6),
        "perepoch": w(m, 8), "chain": g(m, "chain"),
        "rollbacks": g(m, "rollbacks", 0), "rollmax": g(m, "rollbacks", 1),
        "prefix": g(m, "prefix", 1),
    }

def fmt(m, kind):
    if m is None:
        return None
    d = {"deliv": w(m, 1), "sched": fan(m, 2), "resub": g(m, "resub"),
         "ownrec": g(m, "ownrec"), "rq": f'{w(m,3)}/{w(m,4)}', "inv": w(m, 6),
         "epoch": w(m, 8), "chain": f'{g(m,"chain")}/{g(m,"rollbacks",0)} (d{g(m,"rollbacks",1)})',
         "prefix": g(m, "prefix", 1)}
    if kind == "equiv":
        e = m.get("equiv")
        d["equiv"] = f'{e[0]} / {e[1]} of {e[2]} ({e[3]}%)' if e else None
    if kind == "late":
        ll = m.get("late_land")
        d["late"] = (f'slot {ll[2]} (pool {ll[3]}), rolled {ll[4]}, '
                     f'resub {ll[6]}, rebroadcast {ll[7]}, epoch-2 {ll[13]}/{ll[14]}') if ll else None
    return d

def row(label, d, kind):
    if d is None:
        return f'| {label} | (missing) |' * 1
    cells = [label, d["deliv"], d["sched"], d["resub"]]
    if kind == "equiv":
        cells += [d["ownrec"], d["rq"], d["equiv"], d["epoch"], d["chain"], d["prefix"]]
    elif kind == "late":
        cells += [d["ownrec"], d["rq"], d["inv"], d["late"], d["epoch"], d["chain"], d["prefix"]]
    else:
        cells += [d["ownrec"], d["rq"], d["inv"], d["epoch"], d["chain"], d["prefix"]]
    return "| " + " | ".join(str(c) if c is not None else "—" for c in cells) + " |"

HDR = {
    "honest": "| config | deliveries p1 | scheduled | re-sub | own-rec | re-queues own/peer | invalid | pool-1 blocks/epoch | chain/rollbacks | prefix |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |",
    "equiv": "| config | deliveries p1 | scheduled | re-sub | own-rec | re-queues own/peer | equiv/adversary | pool-1 blocks/epoch | chain/rollbacks | prefix |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |",
    "late": "| config | deliveries p1 | scheduled | re-sub | own-rec | re-queues own/peer | invalid | scripted late path | pool-1 blocks/epoch | chain/rollbacks | prefix |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |",
}

def table(kind):
    print(f"\n### {kind}\n")
    print(HDR[kind])
    if kind == "honest":
        for topo, fs in (("ring1", ("1", "2", "3")), ("rand3", ("2", "3"))):
            for s in (0, 1, 2):
                if topo == "ring1":
                    ctag = "c-honest-ring1" if s == 0 else f"c-honest-ring1-s{s}"
                else:
                    ctag = f"c-honest-rand3-s{s}"
                print(row(f"{topo} s{s} — topo only", fmt(M(ctag), "honest"), "honest"))
                for f in fs:
                    print(row(f"{topo} s{s} — f={f}", fmt(M(f"x-honest-{topo}-f{f}-s{s}"), "honest"), "honest"))
    elif kind == "equiv":
        for topo, fs in (("ring1", ("1", "2", "3")), ("rand3", ("2", "3"))):
            for s in (0, 1, 2):
                ctag = f"c-equiv-{topo}-s{s}" if topo == "ring1" else f"c-equiv-rand3-s{s}"
                if topo == "ring1" and s == 1:
                    ctag = "c-equiv-ring1"
                if topo == "rand3" and s == 1:
                    ctag = "c-equiv-rand3"
                print(row(f"{topo} s{s} — topo only", fmt(M(ctag), "equiv"), "equiv"))
                for f in fs:
                    print(row(f"{topo} s{s} — f={f}", fmt(M(f"x-equiv-{topo}-f{f}-s{s}"), "equiv"), "equiv"))
    else:
        for topo in ("ring1", "rand1"):
            for s in (0, 1, 2):
                ctag = {"ring1": "c-late-ring1", "rand1": "c-late-rand1"}[topo] if s == 0 else None
                if ctag:
                    print(row(f"{topo} s{s} — topo only", fmt(M(ctag), "late"), "late"))
                for f in ("2", "3"):
                    print(row(f"{topo} s{s} — f={f}", fmt(M(f"x-late-{topo}-f{f}-s{s}"), "late"), "late"))

def checks():
    print("\n### structural checks\n")
    # ring:1 — f=2/f=3 must equal topo-only on every core field (bound cannot bite)
    for kind, scen in (("honest", "honest"), ("equiv", "equiv")):
        for s in (0, 1, 2):
            ctag = f"c-{scen}-ring1-s{s}" if s != (1 if scen == "equiv" else 0) else f"c-{scen}-ring1"
            c = M(ctag)
            if c is None:
                print(f"- ring1 {scen} s{s}: topo-only control MISSING ({ctag})")
                continue
            base = core_fields(c)
            for f in ("2", "3"):
                m = M(f"x-{scen}-ring1-f{f}-s{s}")
                if m is None:
                    print(f"- ring1 {scen} s{s} f={f}: MISSING")
                    continue
                cur = core_fields(m)
                diff = {k: (base[k], cur[k]) for k in CORE if base[k] != cur[k]}
                print(f"- ring1 {scen} s{s} f={f} vs topo-only: {'IDENTICAL on all core fields' if not diff else 'DIFFERS: ' + json.dumps(diff)}")
                if diff:
                    FAILURES.append(f"ring1 {scen} s{s} f={f} DIFFERS from topo-only on {', '.join(diff)}")
            m1 = M(f"x-{scen}-ring1-f1-s{s}")
            if m1:
                cur = core_fields(m1)
                diff = {k: (base[k], cur[k]) for k in CORE if base[k] != cur[k]}
                print(f"- ring1 {scen} s{s} f=1 vs topo-only: {'IDENTICAL (bound did not bite?!)' if not diff else 'differs (bound bites): ' + json.dumps({k: v for k, v in diff.items() if k in ('deliveries','resub','requeue_own','requeue_peer')})}")
                if not diff:
                    FAILURES.append(f"ring1 {scen} s{s} f=1 identical to topo-only (bound did not bite)")
    # late — the published scripted path is seed=0 only; s1/s2 are new baselines
    for topo in ("ring1", "rand1"):
        for s in (0, 1, 2):
            for f in ("2", "3"):
                m = M(f"x-late-{topo}-f{f}-s{s}")
                if m is None:
                    print(f"- late {topo} s{s} f={f}: MISSING")
                    continue
                ll = m.get("late_land")
                if s == 0:
                    ok = ll and ll[2] == "1192" and ll[3] == "0" and ll[4] == "1398" and ll[6] == "true" and ll[7] == "[0]" and ll[10] == "50" and ll[13] == "0" and ll[14] == "37"
                    print(f"- late {topo} s0 f={f}: scripted path {'matches published (1192/1398/resub/[0]/50/0-37)' if ok else 'DIFFERS: ' + json.dumps(ll)}")
                    if not ok:
                        FAILURES.append(f"late {topo} s0 f={f} scripted path DIFFERS from published")
                else:
                    inv = w(m, 6)
                    pe = w(m, 8)
                    print(f"- late {topo} s{s} f={f}: new baseline (no published control): invalid={inv}, per-epoch={pe}, late_land={'none' if ll is None else json.dumps(ll)}")

table("honest")
table("equiv")
table("late")
checks()

if FAILURES:
    # Issue #282: the tables above still print, but an incomplete or
    # contradicting input is a failed invocation (exit 2, as in #266),
    # not a clean one a caller or CI could mistake for verified evidence.
    print(f"combined_cuts_134_tables.py: {len(FAILURES)} problem(s) in {path}:", file=sys.stderr)
    for _f in FAILURES:
        print(f"  - {_f}", file=sys.stderr)
    sys.exit(2)
