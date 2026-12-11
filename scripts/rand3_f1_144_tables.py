#!/usr/bin/env python3
"""Issue #144 table generator: the fanoutadv=1 rand:3 cell beside its
same-seed controls, plus the chain-field comparisons.

Usage: python scripts/rand3_f1_144_tables.py [jsonl]
       (default: bench/results/combined-144-rand3-f1.jsonl)
Prints honest/equivocate tables and structural checks to stdout. No figure
is transcribed by hand — everything comes from the JSONL records.
"""
import json, os, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
if len(sys.argv) > 2 or (len(sys.argv) == 2 and sys.argv[1].startswith("-")):
    # Issue #266: refuse extra/flag arguments instead of ignoring them.
    _bad = sys.argv[2] if len(sys.argv) > 2 else sys.argv[1]
    print(f"rand3_f1_144_tables.py: unexpected argument {_bad!r} (usage: python scripts/rand3_f1_144_tables.py [jsonl])", file=sys.stderr)
    sys.exit(2)
path = (
    sys.argv[1]
    if len(sys.argv) > 1
    else os.path.join(ROOT, "bench", "results", "combined-144-rand3-f1.jsonl")
)

recs = {}
for line in open(path, encoding="utf-8"):
    r = json.loads(line)
    if r.get("rc") == 0:
        recs[r["tag"]] = r["metrics"]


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


def fmt(m, kind):
    if m is None:
        return None
    d = {
        "deliv": w(m, 1),
        "sched": fan(m, 2),
        "resub": g(m, "resub"),
        "ownrec": g(m, "ownrec"),
        "rq": f"{w(m, 3)}/{w(m, 4)}",
        "inv": w(m, 6),
        "epoch": w(m, 8),
        "chain": f'{g(m, "chain")}/{g(m, "rollbacks", 0)} (d{g(m, "rollbacks", 1)})',
        "prefix": g(m, "prefix", 1),
    }
    if kind == "equiv":
        e = m.get("equiv")
        d["equiv"] = f"{e[0]} / {e[1]} of {e[2]} ({e[3]}%)" if e else None
    return d


def row(label, d, kind):
    if d is None:
        return f"| {label} | (missing) |"
    cells = [label, d["deliv"], d["sched"], d["resub"]]
    if kind == "equiv":
        cells += [d["ownrec"], d["rq"], d["inv"], d["equiv"], d["epoch"], d["chain"], d["prefix"]]
    else:
        cells += [d["ownrec"], d["rq"], d["inv"], d["epoch"], d["chain"], d["prefix"]]
    return (
        "| " + " | ".join(str(c) if c is not None else "—" for c in cells) + " |"
    )


HDR = {
    "honest": "| config | deliveries p1 | scheduled | re-sub | own-rec | re-queues own/peer | invalid p1 | pool-1 blocks/epoch | chain/rollbacks | prefix |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |",
    "equiv": "| config | deliveries p1 | scheduled | re-sub | own-rec | re-queues own/peer | invalid p1 | equiv/adversary | pool-1 blocks/epoch | chain/rollbacks | prefix |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |",
}

# chain-level fields that must not move if the PR #141 invariance holds
CHAIN_FIELDS = ["chain", "rollbacks", "rollmax", "perepoch", "prefix",
                "prefix_slots", "forged", "invalid_p1"]


def chain_fields(m):
    return {
        "chain": g(m, "chain"),
        "rollbacks": g(m, "rollbacks", 0),
        "rollmax": g(m, "rollbacks", 1),
        "perepoch": w(m, 8),
        "prefix": m.get("prefix"),
        "prefix_slots": m.get("prefix_slots"),
        "forged": m.get("forged"),
        "invalid_p1": w(m, 6),
    }


def equiv_fields(m):
    # Full tuple: equivocations, adversary blocks, denominator, share.
    return {"equiv": m.get("equiv")}


def table(kind):
    print(f"\n### {kind}\n")
    print(HDR[kind])
    for s in (0, 1, 2):
        if kind == "honest":
            ctag = f"c-honest-rand3-s{s}"
            ftag = lambda f: f"x-honest-rand3-f{f}-s{s}"
        else:
            ctag = "c-equiv-rand3" if s == 1 else f"c-equiv-rand3-s{s}"
            ftag = lambda f: f"x-equiv-rand3-f{f}-s{s}"
        print(row(f"rand3 s{s} — topo only", fmt(M(ctag), kind), kind))
        for f in (1, 2, 3):
            print(row(f"rand3 s{s} — f={f}", fmt(M(ftag(f)), kind), kind))


def checks():
    print("\n### structural checks (f=1 vs same-seed controls)\n")
    for kind, scen in (("honest", "honest"), ("equiv", "equiv")):
        for s in (0, 1, 2):
            if kind == "honest":
                ctag = f"c-honest-rand3-s{s}"
                ftag = lambda f: f"x-honest-rand3-f{f}-s{s}"
            else:
                ctag = "c-equiv-rand3" if s == 1 else f"c-equiv-rand3-s{s}"
                ftag = lambda f: f"x-equiv-rand3-f{f}-s{s}"
            c = M(ctag)
            if c is None:
                print(f"- rand3 {scen} s{s}: topo-only control MISSING ({ctag})")
                continue
            base_chain = chain_fields(c)
            base_eq = equiv_fields(c) if kind == "equiv" else {}
            for f in (1, 2, 3):
                m = M(ftag(f))
                if m is None:
                    print(f"- rand3 {scen} s{s} f={f}: MISSING")
                    continue
                diff = {k: (base_chain[k], v) for k, v in chain_fields(m).items() if base_chain[k] != v}
                if kind == "equiv":
                    diff_eq = {k: (base_eq[k], v) for k, v in equiv_fields(m).items() if base_eq[k] != v}
                    if diff_eq:
                        diff.update(diff_eq)
                status = "chain fields IDENTICAL vs topo-only" if not diff else "chain fields DIFFER: " + json.dumps(diff)
                print(f"- rand3 {scen} s{s} f={f}: {status}")


table("honest")
table("equiv")
checks()
