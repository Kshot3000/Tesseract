#!/usr/bin/env python3
"""Check that published benchmark numbers match the raw results.

Every figure in the docs should be traceable to a raw file in bench/results/.
This script recomputes what it can and fails on any mismatch, so a stale
table or a hand-edited number cannot slip through review. The pattern comes
from UMBRA's scripts/verify_quantum_resistance.py.

Checks:
  1. bench/results/cert-model.md is exactly what bench/model/cert_size.py
     prints for bench/results/xeon-4core.json.
  2. Every row of bench/results/xeon-4core.md matches the JSON.
  3. Every row of the measured table in docs/signature-choice.md matches
     the JSON, including keygen and its hand-written NIST labels; Falcon
     typical sizes, which are not in the JSON, must at least agree with
     bench/model/cert_size.py's TYPICAL_SIG (consistency, not provenance).
  4. Header sizes in docs/SPEC.md §6, docs/whitepaper.md §8.1 and the
     site's bar chart match bench/results/header-sizes.md (forged headers).
  5. The derived Header crypto table in docs/signature-choice.md matches
     a fresh bench/model/cert_size.py recomputation from the raw JSON
     (issue #415), not the printed cert-model.md numbers.
  6. The vote-certificate table, key-registry sizes and model assumptions
     in docs/signature-choice.md match cert_size.py's unrounded bytes and
     milliseconds, rounded once at publication precision (issue #416).
     Qualitative comparisons around the tables and the external
     other-hardware table remain review material rather than brittle
     prose pins.
  7. The measured tables in (2) and (3) and the SPEC table in (4) pin
     their exact column headings and row widths (issue #423); the
     white-paper header table remains outside that slice.

Run from the repository root:  python3 scripts/check_evidence.py
"""
import ast
import importlib.util
import json
import math
import re
import subprocess
import sys
from decimal import Decimal
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FAILS = []
# Every measured-table column, so tests source the same list main() runs.
COLUMNS = [(1, "nist_level"), (2, "pk_bytes"), (3, "sig_bytes"),
           (4, "keygen_us"), (5, "sign_us"), (6, "verify_us"),
           (7, "par_verify_per_s")]
# Exact headings for the positional measured tables (issue #423). The two
# publications word the final Verify/s column differently, so each caller
# names its own heading instead of sharing a loose approximation.
XEON_MEASURED_HEADER = ["Scheme", "NIST level", "PK (B)", "Sig/proof (B)",
                        "Keygen (µs)", "Sign (µs)", "Verify (µs)",
                        "Verify/s, all 4 cores"]
SIGNATURE_CHOICE_MEASURED_HEADER = XEON_MEASURED_HEADER[:-1] + ["Verify/s, 4 cores"]
SPEC_HEADER_SIZE_HEADER = ["KES", "PQ-only", "Hybrid (+ Ed25519)"]


def fail(msg):
    FAILS.append(msg)


def num(cell):
    """First number in a table cell: '1,312' -> 1312.0, '666 typ. (752 max)' -> 666."""
    m = re.search(r"-?\d[\d,]*(?:\.\d+)?", cell)
    return float(m.group(0).replace(",", "")) if m else None


def close(doc, raw, cell):
    """A doc number matches if it equals the raw value at the precision shown."""
    if doc is None:
        return False
    decimals = len(cell.split(".")[1]) if re.search(r"\d\.\d", cell) else 0
    return abs(doc - raw) <= 0.5 * 10 ** -decimals + 1e-9


def table_rows(text, header_marker):
    """Body rows of every Markdown table whose header row contains header_marker."""
    in_table = False
    for line in text.splitlines():
        if not line.startswith("|"):
            in_table = False
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if line.startswith("|---"):
            continue
        if not in_table:
            in_table = True
            wanted = header_marker in line
            continue
        if wanted:
            yield cells


def marked_tables(text, header_marker):
    """(header, body rows) for every table whose header contains the marker.

    table_rows discards the header, so positional checks through it alone
    cannot see columns renamed or reordered without moving the cells
    (issue #415 review); callers that pin column meanings use this.
    """
    tables, current = [], None
    for line in text.splitlines() + [""]:
        if not line.startswith("|"):
            if current is not None and header_marker in current[0]:
                tables.append((current[1], current[2]))
            current = None
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if current is None:
            current = (line, cells, [])
        elif not line.startswith("|---"):
            current[2].append(cells)
    return tables


def pinned_rows(text, marker, header, where, kind):
    """Rows only from marked tables whose heading is exactly `header`.

    A renamed, reordered or extended heading is a named failure and its
    rows are not trusted positionally (issues #415, #423).
    """
    for found, rows in marked_tables(text, marker):
        if found != header:
            fail(f"{where}: {kind} columns {found!r}, expected {header!r}")
            continue
        yield from rows


def scheme_key(name):
    """Match doc scheme labels to JSON labels by their leading token."""
    return name.split(" (")[0].strip()


def cert_model_output(root=None, timeout=60):
    """Fresh cert_size.py recomputation from the raw JSON (issue #415).

    A model that cannot run is one named failure, never a traceback
    (issue #469): main() calls this first, so check=True lost the
    captured stderr explaining the failure and skipped every other
    check. Nonzero exit keeps a bounded stderr tail; undecodable
    output is refused, never errors="replace" -- numbers parsed from
    corrupt bytes are not evidence (#467). The run is bounded too
    (issue #471): the real model takes well under a second, so a
    hanging one is a named failure here, not a gate that waits for
    an outer CI timeout. Returns None on failure, and callers skip
    only the model-dependent checks.
    """
    root = ROOT if root is None else root
    try:
        run = subprocess.run(
            [sys.executable, "-I", str(root / "bench/model/cert_size.py"),
             str(root / "bench/results/xeon-4core.json")],
            capture_output=True, text=True, timeout=timeout,
        )
    except subprocess.TimeoutExpired:
        fail(f"bench/model/cert_size.py: model timed out after {timeout}s")
        return None
    except OSError as e:
        fail(f"bench/model/cert_size.py: cannot run the model ({e})")
        return None
    except UnicodeDecodeError as e:
        fail(f"bench/model/cert_size.py: cannot decode model output ({e})")
        return None
    if run.returncode:
        tail = run.stderr.strip()[-500:]
        fail(f"bench/model/cert_size.py: model exited {run.returncode}"
             + (f": {tail}" if tail else ""))
        return None
    return run.stdout


def check_cert_model(root=None):
    """Fresh model output vs the committed cert-model.md (issue #495).

    The committed file used to be read bare, so a missing file
    (FileNotFoundError) or undecodable bytes (UnicodeDecodeError)
    tracebacked out of main() and lost every check's failures, the
    #469/#489/#493 class one function over. An unreadable committed
    file is one named failure, and the fresh model is still returned:
    the derived header-crypto and vote-certificate checks recompute
    from the raw JSON and the model itself, never from the printed
    cert-model.md (issue #415), so they do not depend on this file --
    returning None would skip them and lose their failures instead.
    """
    root = ROOT if root is None else root
    out = cert_model_output(root)
    if out is None:
        return None  # already named; not also "stale"
    try:
        committed = (root / "bench/results/cert-model.md").read_text()
    except (OSError, ValueError) as e:
        fail(f"bench/results/cert-model.md: cannot read committed "
             f"model output ({e})")
        return out
    if out != committed:
        fail("bench/results/cert-model.md is stale: re-run bench/model/cert_size.py")
    return out


# docs/signature-choice.md quotes a deliberate 4-of-9 subset of the model,
# under shorter labels; identity-pin exactly that subset (issue #415), so
# an intentional row addition requires editing this map too.
HEADER_CRYPTO_ROWS = {
    "Ed25519 + ECVRF (today)": "Ed25519 (classical baseline)",
    "ML-DSA-44": "ML-DSA-44",
    "FN-DSA-512": "FN-DSA-512 (Falcon)",
    "SLH-DSA-128s": "SLH-DSA-SHA2-128s",
}
# Column meanings are pinned too: positional values under swapped or
# renamed headings are wrong published numbers, not a pass.
HEADER_CRYPTO_DOC_HEADER = ["Scheme for KES leaves", "KES sig (B)",
                            "+ VRF (B)", "Total (B)"]
HEADER_CRYPTO_MODEL_HEADER = ["Scheme", "Sig (B)", "KES sig (B)",
                              "+ VRF proof (B)", "Header crypto total (B)",
                              "Share of 88 KB block"]


def check_derived_header_crypto(root=None, model=None):
    """Derived Header crypto table vs a fresh model run (issue #415).

    Expected values come from re-running bench/model/cert_size.py on the
    raw JSON, never from the printed cert-model.md, so changing a model
    assumption or a raw size without updating the doc fails here even if
    cert-model.md was regenerated. Falcon typical size and the Ed25519
    448/80 constants still flow through cert_size.py: consistency with
    the model, not provenance. Rows are accounted for by identity and
    malformed input is a named failure, not a traceback (#240/#243/#278).
    An unreadable document is one named failure and returns 0 before
    the row accounting, so the missing-row loop cannot name the same
    cause four more times (issue #497); the vote-certificate check
    guards the same file the same way.
    """
    root = ROOT if root is None else root
    model = cert_model_output(root) if model is None else model
    if model is None:
        return 0  # already named by cert_model_output
    expected = {}
    for cells in pinned_rows(model, "Header crypto total (B)",
                             HEADER_CRYPTO_MODEL_HEADER, "cert_size.py output",
                             "header-crypto"):
        if cells[0] in expected:
            fail(f"cert_size.py output: duplicate scheme {cells[0]!r}")
            continue
        expected[cells[0]] = cells
    for scheme in sorted(set(HEADER_CRYPTO_ROWS.values()) - expected.keys()):
        fail(f"cert_size.py output: {scheme}: mapped scheme missing")
    try:
        doc = (root / "docs/signature-choice.md").read_text()
    except (OSError, ValueError) as e:
        fail(f"docs/signature-choice.md: cannot read document ({e})")
        return 0
    seen = set()
    for cells in pinned_rows(doc,
                             "Scheme for KES leaves", HEADER_CRYPTO_DOC_HEADER,
                             "docs/signature-choice.md", "header-crypto"):
        label = cells[0]
        scheme = HEADER_CRYPTO_ROWS.get(label)
        if scheme is None:
            fail(f"docs/signature-choice.md: {label}: header-crypto row "
                 "not in the pinned subset")
            continue
        if label in seen:
            fail(f"docs/signature-choice.md: {label}: duplicate header-crypto row")
            continue
        seen.add(label)
        if len(cells) != 4:
            fail(f"docs/signature-choice.md: {label}: row has {len(cells)} "
                 "cells, expected 4")
            continue
        source = expected.get(scheme)
        if source is None:
            continue  # already named above
        if len(source) != 6 or not all(re.fullmatch(r"[0-9]+", c) for c in source[2:5]):
            fail(f"cert_size.py output: {scheme}: malformed header-crypto "
                 f"row {source!r}")
            continue
        for name, cell, want in zip(("KES sig", "VRF", "Total"),
                                    cells[1:], source[2:5]):
            if not re.fullmatch(r"[0-9]{1,3}(?:,[0-9]{3})*|[0-9]+", cell):
                fail(f"docs/signature-choice.md: {label} {name}: "
                     f"malformed header-crypto cell {cell!r}")
            elif int(cell.replace(",", "")) != int(want):
                fail(f"docs/signature-choice.md: {label} {name}: doc "
                     f"{cell!r}, recomputed {want}")
    for label in sorted(HEADER_CRYPTO_ROWS.keys() - seen):
        fail(f"docs/signature-choice.md: {label}: header-crypto row missing")
    return len(seen)


VOTE_CERTIFICATE_ROWS = {
    "Ed25519 (today, not PQ)": "Ed25519 (classical baseline)",
    "ML-DSA-44": "ML-DSA-44",
    "FN-DSA-512": "FN-DSA-512 (Falcon)",
    "SLH-DSA-128s": "SLH-DSA-SHA2-128s",
}


def published_size(nbytes):
    """Issue #416's one-rounding publication format for model sizes.

    The input is unrounded bytes, never cert-model.md's already-rounded
    KiB. Below 1 MiB the doc shows nearest KiB; from 1 MiB it shows MiB
    to one decimal below 10 MiB and nearest MiB at or above 10 MiB.
    Python's format rounding (half-even at an exact tie) is the same
    rounding cert_size.py already uses for its printed KiB and ms.
    """
    if nbytes < 1024 ** 2:
        return f"{nbytes / 1024:.0f} KiB"
    mib = nbytes / 1024 ** 2
    return f"{mib:.1f} MiB" if mib < 10 else f"{mib:.0f} MiB"


def _load_cert_size(root):
    path = root / "bench/model/cert_size.py"
    spec = importlib.util.spec_from_file_location("tesseract_cert_size_gate", path)
    if spec is None or spec.loader is None:
        fail("bench/model/cert_size.py: cannot load the unrounded model")
        return None
    module = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(module)
    except (Exception, SystemExit) as e:  # broken model: named failure
        fail(f"bench/model/cert_size.py: cannot load the unrounded model ({e})")
        return None
    return module


def check_vote_certificate_and_registry(root=None):
    """Vote table, registry and assumptions vs the unrounded model (#416).

    cert_size.py owns the formulas and ASSUME; this gate calls its
    vote_certificate()/registry_bytes() on the raw JSON and rounds each
    result once. It therefore follows a formula, typical-size, raw-data
    or assumption change instead of certifying a copied formula or
    converting cert-model.md's rounded KiB a second time. Falcon's
    typical size remains consistency with the model, not provenance.
    Rows and prose claims are accounted for by identity, and malformed
    model/raw/doc input reaching this gate is a named failure.
    """
    root = ROOT if root is None else root
    model = _load_cert_size(root)
    if model is None:
        return 0
    assumptions = getattr(model, "ASSUME", None)

    def positive_int(value):
        return (isinstance(value, int) and not isinstance(value, bool)
                and 0 < value <= 2 ** 63 - 1)

    if not isinstance(assumptions, dict):
        fail("bench/model/cert_size.py: ASSUME is not a dict")
        return 0
    committees = assumptions.get("committees")
    quorum = assumptions.get("quorum")
    valid = (
        positive_int(assumptions.get("registered_pools"))
        and isinstance(committees, list) and bool(committees)
        and all(positive_int(n) for n in committees)
        and len(set(committees)) == len(committees)
        and isinstance(quorum, (int, float)) and not isinstance(quorum, bool)
        and math.isfinite(quorum) and 0 < quorum <= 1
        and positive_int(assumptions.get("voter_id_bytes"))
        and positive_int(assumptions.get("kes_depth"))
        and positive_int(assumptions.get("verify_cores"))
        and callable(getattr(model, "vote_certificate", None))
        and callable(getattr(model, "registry_bytes", None)))
    if not valid:
        fail("bench/model/cert_size.py: ASSUME or unrounded model functions "
             "are malformed for the vote-certificate gate")
        return 0

    try:
        raw_rows = json.loads((root / "bench/results/xeon-4core.json").read_text())
    except (OSError, ValueError) as e:
        fail(f"bench/results/xeon-4core.json: cannot read raw results ({e})")
        return 0
    if not isinstance(raw_rows, list) or not all(
            isinstance(r, dict) and isinstance(r.get("scheme"), str)
            for r in raw_rows):
        fail("bench/results/xeon-4core.json: raw results are not scheme rows")
        return 0
    rows = {}
    for row in raw_rows:
        if row["scheme"] in rows:
            fail(f"raw results: duplicate scheme {row['scheme']!r}")
            continue
        rows[row["scheme"]] = row
    for scheme in sorted(set(VOTE_CERTIFICATE_ROWS.values()) - rows.keys()):
        fail(f"raw results: {scheme}: mapped vote-certificate scheme missing")
    for scheme in sorted(set(VOTE_CERTIFICATE_ROWS.values()) & rows.keys()):
        row = rows[scheme]
        rate = row.get("par_verify_per_s")
        if not (positive_int(row.get("sig_bytes"))
                and positive_int(row.get("pk_bytes"))
                and isinstance(rate, (int, float))
                and not isinstance(rate, bool)
                and math.isfinite(rate) and rate > 0):
            fail(f"raw results: {scheme}: malformed size or verify rate")
            del rows[scheme]

    try:
        doc = (root / "docs/signature-choice.md").read_text()
    except (OSError, ValueError) as e:
        fail(f"docs/signature-choice.md: cannot read document ({e})")
        return 0
    expected_header = ["Scheme"] + [
        f"N = {n:,}" + (" (every pool)"
                         if n == assumptions["registered_pools"] else "")
        for n in committees]
    seen = set()
    for found, table in marked_tables(doc, "N = "):
        if found != expected_header:
            fail(f"docs/signature-choice.md: vote-certificate columns "
                 f"{found!r}, expected {expected_header!r}")
            continue
        for cells in table:
            label = cells[0]
            scheme = VOTE_CERTIFICATE_ROWS.get(label)
            if scheme is None:
                fail(f"docs/signature-choice.md: {label}: vote-certificate "
                     "row not in the pinned subset")
                continue
            if label in seen:
                fail(f"docs/signature-choice.md: {label}: duplicate "
                     "vote-certificate row")
                continue
            seen.add(label)
            if len(cells) != len(expected_header):
                fail(f"docs/signature-choice.md: {label}: row has "
                     f"{len(cells)} cells, expected {len(expected_header)}")
                continue
            row = rows.get(scheme)
            if row is None:
                continue  # already named above
            for committee, cell in zip(committees, cells[1:]):
                try:
                    nbytes, ms = model.vote_certificate(row, committee)
                except (Exception, SystemExit) as e:
                    fail(f"bench/model/cert_size.py: {scheme} N={committee}: "
                         f"unrounded vote certificate failed ({e})")
                    continue
                if not (positive_int(nbytes)
                        and isinstance(ms, (int, float))
                        and not isinstance(ms, bool)
                        and math.isfinite(ms) and ms >= 0):
                    fail(f"bench/model/cert_size.py: {scheme} N={committee}: "
                         f"malformed unrounded vote certificate {(nbytes, ms)!r}")
                    continue
                want = f"{published_size(nbytes)}, {ms:.0f} ms"
                if cell != want:
                    fail(f"docs/signature-choice.md: {label} N={committee}: "
                         f"doc {cell!r}, recomputed {want!r} "
                         f"(unrounded {nbytes} B, {ms!r} ms)")
    for label in sorted(VOTE_CERTIFICATE_ROWS.keys() - seen):
        fail(f"docs/signature-choice.md: {label}: vote-certificate row missing")

    def one_line(prefix, name):
        lines = [line for line in doc.splitlines() if line.startswith(prefix)]
        if len(lines) != 1:
            fail(f"docs/signature-choice.md: {name} line found "
                 f"{len(lines)} times, expected 1")
            return None
        return lines[0]

    def one_claim(line, pattern, name):
        if line is None:
            return None
        matches = re.findall(pattern, line)
        if len(matches) != 1:
            fail(f"docs/signature-choice.md: {name} claim found "
                 f"{len(matches)} times, expected 1")
            return None
        return matches[0]

    integer = r"[0-9]{1,3}(?:,[0-9]{3})*|[0-9]+"
    size = r"[0-9]+(?:\.[0-9]+)? (?:KiB|MiB)"
    intro = one_line("From `bench/model/cert_size.py` (assumptions", "assumptions")
    # The lookbehinds keep a malformed 1,75% or 2,88 from being read as
    # its valid-looking suffix.
    claims = [
        ("registered pools", rf"(?<![0-9,.-])({integer}) registered pools\b",
         assumptions["registered_pools"]),
        ("voter index", r"(?<![0-9,.-])([0-9]+)-byte voter index\b",
         assumptions["voter_id_bytes"]),
        ("KES depth", r"depth-([0-9]+) sum-composition KES\b",
         assumptions["kes_depth"]),
    ]
    for name, pattern, want in claims:
        got = one_claim(intro, pattern, name)
        if got is not None and int(got.replace(",", "")) != want:
            fail(f"docs/signature-choice.md: {name}: doc {got!r}, "
                 f"cert_size.py ASSUME {want}")
    got = one_claim(intro, r"(?<![0-9,.-])([0-9]+(?:\.[0-9]+)?)% quorum\b",
                    "quorum")
    if got is not None and Decimal(got) != Decimal(str(quorum)) * 100:
        fail(f"docs/signature-choice.md: quorum: doc {got!r}%, "
             f"cert_size.py ASSUME {quorum!r}")
    if intro is not None and "no aggregation" not in intro:
        fail("docs/signature-choice.md: assumptions do not say no aggregation")

    vote_intro = one_line("**Vote certificate without aggregation**",
                          "vote-certificate introduction")
    got = one_claim(vote_intro, r"verify time on ([0-9]+) x86 cores\b",
                    "verify cores")
    if got is not None and int(got) != assumptions["verify_cores"]:
        fail(f"docs/signature-choice.md: verify cores: doc {got!r}, "
             f"cert_size.py ASSUME {assumptions['verify_cores']}")

    registry = one_line("**Key registry**:", "key registry")
    # ML-DSA-44, the pool count, and the three sizes are the line's only
    # numeric tokens; counting tokens, not units, keeps an invented claim
    # from escaping by spelling its unit or grouping differently.
    numeric = r"-?\d+(?:[,_]\d+)*(?:\.\d+)?"
    if registry is not None and len(re.findall(numeric, registry)) != 5:
        fail("docs/signature-choice.md: key registry must contain exactly "
             "the pinned claims")
    mldsa = one_claim(
        registry,
        rf"ML-DSA-44 public keys for ({integer}) pools take ({size})\b",
        "ML-DSA-44 registry")
    if (mldsa is not None
            and int(mldsa[0].replace(",", "")) != assumptions["registered_pools"]):
        fail(f"docs/signature-choice.md: registry pools: doc {mldsa[0]!r}, "
             f"cert_size.py ASSUME {assumptions['registered_pools']}")
    registry_claims = [
        ("ML-DSA-44", "ML-DSA-44", None if mldsa is None else mldsa[1]),
        ("Falcon", "FN-DSA-512 (Falcon)",
         one_claim(registry, rf"\bFalcon ({size})\b", "Falcon registry")),
        ("SLH-DSA", "SLH-DSA-SHA2-128s",
         one_claim(registry, rf"\bSLH-DSA ({size})\b", "SLH-DSA registry")),
    ]
    for label, scheme, got in registry_claims:
        row = rows.get(scheme)
        if got is None or row is None:
            continue  # already named above
        try:
            nbytes = model.registry_bytes(row)
        except (Exception, SystemExit) as e:
            fail(f"bench/model/cert_size.py: {scheme}: unrounded registry "
                 f"failed ({e})")
            continue
        if not positive_int(nbytes):
            fail(f"bench/model/cert_size.py: {scheme}: malformed unrounded "
                 f"registry {nbytes!r}")
        elif got != published_size(nbytes):
            fail(f"docs/signature-choice.md: {label} registry: doc {got!r}, "
                 f"recomputed {published_size(nbytes)!r} "
                 f"(unrounded {nbytes} B)")
    return len(seen)


def where(path):
    try:
        return path.relative_to(ROOT)
    except ValueError:
        return path


def typical_sig(source=None):
    """TYPICAL_SIG from bench/model/cert_size.py, read without running it.

    These Falcon typical sizes are not in the raw JSON, so checking the
    doc against them is a consistency gate, not provenance (issue #407).
    The literal is only the value cert_size.py runs with if nothing else
    binds or mutates the name, so exactly one top-level assignment is
    required and any other binding, augmented or subscript mutation,
    or method use beyond .get fails closed, as does a missing or
    malformed constant: the
    annotated Falcon cells then have nothing to agree with and are refused.
    """
    source = ROOT / "bench/model/cert_size.py" if source is None else source
    # An unreadable source is named once, never a traceback (issue
    # #501): the decode failure is a ValueError (UnicodeDecodeError),
    # which the old (OSError, SyntaxError) guard let through; every
    # other read in this gate already catches (OSError, ValueError).
    try:
        tree = ast.parse(source.read_text())
    except (OSError, ValueError, SyntaxError) as e:
        fail(f"bench/model/cert_size.py: cannot read TYPICAL_SIG ({e})")
        return {}
    assigns = [node for node in tree.body
               if isinstance(node, ast.Assign) and len(node.targets) == 1
               and isinstance(node.targets[0], ast.Name)
               and node.targets[0].id == "TYPICAL_SIG"]
    allowed = assigns[0].targets[0] if len(assigns) == 1 else None
    mutated = any(
        (isinstance(n, ast.Name) and n.id == "TYPICAL_SIG"
         and isinstance(n.ctx, (ast.Store, ast.Del)) and n is not allowed)
        or (isinstance(n, ast.Subscript) and isinstance(n.ctx, (ast.Store, ast.Del))
            and isinstance(n.value, ast.Name) and n.value.id == "TYPICAL_SIG")
        or (isinstance(n, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef))
            and n.name == "TYPICAL_SIG")
        or (isinstance(n, ast.alias) and (n.asname or n.name) == "TYPICAL_SIG")
        or (isinstance(n, ast.Attribute) and isinstance(n.value, ast.Name)
            and n.value.id == "TYPICAL_SIG" and n.attr != "get")
        for n in ast.walk(tree))
    if len(assigns) == 1 and not mutated:
        try:
            value = ast.literal_eval(assigns[0].value)
        except ValueError:
            value = None
        if (isinstance(value, dict) and value and all(
                isinstance(k, str) and isinstance(v, int) and not isinstance(v, bool)
                for k, v in value.items())):
            return value
    fail("bench/model/cert_size.py: TYPICAL_SIG is not one unmutated "
         "top-level {scheme: int} dict")
    return {}


def load_raw_rows(root=None):
    """Raw bench rows from bench/results/xeon-4core.json (issue #489).

    main() used to json.loads the raw file unguarded, so a missing,
    undecodable or non-list raw file tracebacked before any check --
    including the independent header-size check -- could report. A
    read/parse failure or a non-list top level is one named failure
    and returns None; main() then skips the measured-table and
    model-dependent checks (cert_size.py cannot run on unreadable
    raw data either, so naming it too would double-count one cause,
    the #469 lesson) and still runs the independent checks. Row and
    field shapes are validated below, once, for the same reason.
    """
    root = ROOT if root is None else root
    try:
        rows = json.loads((root / "bench/results/xeon-4core.json").read_text())
    except (OSError, ValueError, RecursionError) as e:
        # RecursionError: deeply nested JSON exhausts the parser stack
        # instead of raising ValueError (independent review, #489).
        fail(f"bench/results/xeon-4core.json: cannot read raw results ({e})")
        return None
    if not isinstance(rows, list):
        fail("bench/results/xeon-4core.json: raw results are not scheme rows")
        return None
    # Validate row/field shapes here, once (independent review, #489):
    # a list with malformed rows still ran the cert model on the same
    # bad data, which named the same cause a second time (or, for a
    # bool the model reads as 1, cascaded spurious stale/recomputed
    # failures), and check_table then named it twice more, once per
    # measured table. Any malformation is named exactly once here and
    # returns None, so main() skips every raw/model-dependent check;
    # check_table keeps its own per-cell guards for direct callers.
    valid = True
    for r in rows:
        if not isinstance(r, dict) or not isinstance(r.get("scheme"), str):
            fail(f"raw results: malformed scheme row {r!r}")
            valid = False
            continue
        key = scheme_key(r["scheme"])
        for _idx, field in COLUMNS:
            raw = r.get(field)
            if field == "nist_level":
                ok = isinstance(raw, int) and not isinstance(raw, bool)
            else:
                try:
                    ok = (isinstance(raw, (int, float))
                          and not isinstance(raw, bool) and math.isfinite(raw))
                except OverflowError:
                    ok = False
            if not ok:
                fail(f"raw results: {key} {field}: malformed raw value {raw!r}")
                valid = False
    return rows if valid else None


def check_table(path, rows, columns, header, annotated=False):
    """columns: list of (column index, JSON field) pairs to compare.

    Rows are accounted for by scheme identity, never by count (issue
    #240): with a counter, deleting one scheme and duplicating another
    verbatim kept the total and passed, and a row naming a scheme the
    raw results do not contain was skipped, so invented numbers in a
    published measured table were never examined.

    annotated=True is docs/signature-choice.md, whose hand labels are
    pinned exactly instead of skipped (issue #407): a dash for raw NIST
    level 0, the footnoted asterisk on Hash-VRF only, and Falcon cells
    quoting cert_size.py's typical size beside the raw maximum. Every
    other cell quotes a plain number, and a stray typical/maximum
    annotation in any of them is refused rather than having one of
    its numbers ignored.

    `header` is required, not optional (issue #423): positional cells are
    only checked numbers if the exact headings and row width above them
    are pinned too.
    """
    typical = typical_sig() if annotated else {}
    # Malformed raw rows are named and skipped, never a KeyError on
    # r["scheme"] before the doc rows are even read (issue #489).
    valid_rows = []
    for r in rows:
        if not isinstance(r, dict) or not isinstance(r.get("scheme"), str):
            fail(f"raw results: malformed scheme row {r!r}")
            continue
        valid_rows.append(r)
    by_key = {}
    for r in valid_rows:
        key = scheme_key(r["scheme"])
        if key in by_key:
            fail(f"raw results: duplicate scheme {key!r}")
        by_key[key] = r
    for scheme in sorted(typical.keys() - {r["scheme"] for r in valid_rows}):
        fail(f"bench/model/cert_size.py: TYPICAL_SIG scheme {scheme!r} "
             "not in the raw results")
    seen = set()
    # An unreadable table is named once, never a traceback (issue
    # #499): return before the row loop and before the trailing
    # missing-scheme accounting, which would otherwise re-name the
    # same cause once per raw scheme (the #497 lesson).
    try:
        text = path.read_text()
    except (OSError, ValueError) as e:
        fail(f"{where(path)}: cannot read document ({e})")
        return
    for cells in pinned_rows(text, "NIST level", header,
                             where(path), "measured-table"):
        key = scheme_key(cells[0])
        r = by_key.get(key)
        if r is None:
            fail(f"{where(path)}: {cells[0]}: scheme not in the raw results")
            continue
        if key in seen:
            fail(f"{where(path)}: {cells[0]}: duplicate row")
            continue
        seen.add(key)
        if len(cells) != len(header):
            fail(f"{where(path)}: {cells[0]}: row has {len(cells)} cells, "
                 f"expected {len(header)}")
            continue
        for idx, field in columns:
            cell = cells[idx]
            raw = r.get(field)
            if field == "nist_level":
                if not isinstance(raw, int) or isinstance(raw, bool):
                    fail(f"{where(path)}: {cells[0]} {field}: raw level {raw!r} is not an int")
                    continue
                expected = str(raw)
                if annotated and raw == 0:
                    expected = "–"
                elif annotated and key == "Hash-VRF":
                    expected = f"{raw}*"
                if cell != expected:
                    fail(f"{where(path)}: {cells[0]} {field}: doc {cell!r}, raw {raw}")
                continue
            # A missing, non-numeric, boolean, non-finite or overflowing
            # raw value is a named failure for this cell, not a KeyError,
            # TypeError or OverflowError in the comparison (issue #489).
            # math.isfinite itself raises OverflowError on a huge int.
            try:
                finite = (isinstance(raw, (int, float))
                          and not isinstance(raw, bool) and math.isfinite(raw))
            except OverflowError:
                finite = False
            if not finite:
                fail(f"raw results: {key} {field}: malformed raw value {raw!r}")
                continue
            if field == "sig_bytes" and annotated and r["scheme"] in typical:
                m = re.fullmatch(r"(\d[\d,]*) typ\. \((\d[\d,]*) max\)", cell)
                if m is None:
                    fail(f"{where(path)}: {cells[0]} {field}: malformed typical/maximum {cell!r}")
                    continue
                if int(m.group(1).replace(",", "")) != typical[r["scheme"]]:
                    fail(f"{where(path)}: {cells[0]} {field}: doc {cell!r}, "
                         f"cert_size.py TYPICAL_SIG {typical[r['scheme']]}")
                if int(m.group(2).replace(",", "")) != raw:
                    fail(f"{where(path)}: {cells[0]} {field}: doc {cell!r}, raw {raw}")
                continue
            if "typ" in cell.lower() or "max" in cell.lower():
                fail(f"{where(path)}: {cells[0]} {field}: unexpected annotation {cell!r}")
                continue
            if not close(num(cell), raw, cell):
                fail(f"{where(path)}: {cells[0]} {field}: doc {cells[idx]!r}, raw {raw}")
    for key in sorted(by_key.keys() - seen):
        fail(f"{where(path)}: {key}: raw scheme missing from the table")


# Cited comparison rows in the header table/chart: accounted for by exact
# label so an unrecognized row cannot hide among them, but their estimates
# have no raw file and are not verified here (issue #243).
HEADER_REFERENCES = {
    "docs/whitepaper.md": {
        "Praos today (not PQ)",
        "Cardano CIPs PR #1341 draft (ML-DSA-44 KES leaf, opcert in header)",
    },
    "site/index.html": {"Praos today (classical)", "Cardano CIPs PR #1341 draft"},
}


def header_kind(label):
    """('anchored'|'hash'|'mldsa', 'PqOnly'|'Hybrid') from a doc or site row label."""
    low = label.lower()
    kes = "anchored" if "anchored" in low else "mldsa" if "ml-dsa" in low else "hash" if "hash" in low else None
    era = "Hybrid" if "hybrid" in low else "PqOnly" if "pq-only" in low else None
    return kes, era


def check_header_sizes(root=None):
    """Rows are accounted for by identity, never skipped or counted (#243).

    The old inner check returned silently for a kind not in the raw file,
    so invented numbers in a published header table or chart were never
    examined; duplicates vanished into a set, short rows crashed with
    IndexError, an unknown raw scheme with KeyError, and duplicate raw
    lines silently overwrote each other.
    """
    root = ROOT if root is None else root
    raw = {}
    names = {"HashAnchored": "anchored", "HashWots": "hash", "MlDsa44": "mldsa"}

    def read(rel):
        """One input's text, or None with the failure named once (#493).

        Every read here used to be bare, so a missing or undecodable
        file tracebacked out of main() -- which runs this check last
        and prints the accumulated FAILS only after it returns, losing
        every other check's failures with it (the #469/#489 class).
        """
        try:
            return (root / rel).read_text()
        except (OSError, ValueError) as e:
            fail(f"{rel}: cannot read header-size input ({e})")
            return None

    headers = read("bench/results/header-sizes.md")
    if headers is None:
        return 0
    for m in re.finditer(r"(\w+), (\w+)\s+scheme 0x[0-9a-f]{2}\s+(\d+) B", headers):
        name, era = m.group(1), m.group(2)
        if name not in names or era not in ("PqOnly", "Hybrid"):
            fail(f"bench/results/header-sizes.md: unknown forged header {name}, {era}")
            continue
        kind = (names[name], era)
        if kind in raw:
            fail(f"bench/results/header-sizes.md: duplicate forged header {name}, {era}")
            continue
        raw[kind] = int(m.group(3))
    if len(raw) != 6:
        fail(f"bench/results/header-sizes.md: expected 6 forged header sizes, found {len(raw)}")
        return 0
    checked = set()
    references = set()

    def is_reference(where, label):
        if label not in HEADER_REFERENCES.get(where, ()):
            return False
        if (where, label) in references:
            fail(f"{where}: {label}: duplicate reference row")
        references.add((where, label))
        return True

    def check(where, label, kind, cell):
        if kind not in raw:
            fail(f"{where}: {label}: header row not in the raw results")
            return
        if (where, kind) in checked:
            fail(f"{where}: {label}: duplicate {kind} header row")
            return
        checked.add((where, kind))
        if num(cell) is None:
            fail(f"{where}: {label}: malformed header size {cell!r}, raw {raw[kind]}")
        elif num(cell) != raw[kind]:
            fail(f"{where}: {kind} header: doc {cell!r}, raw {raw[kind]}")

    texts = {}
    texts["docs/SPEC.md"] = read("docs/SPEC.md")
    texts["docs/whitepaper.md"] = read("docs/whitepaper.md")
    texts["site/index.html"] = read("site/index.html")
    spec_rows = pinned_rows(texts["docs/SPEC.md"], "| KES | PQ-only |",
                            SPEC_HEADER_SIZE_HEADER, "docs/SPEC.md",
                            "header-size") if texts["docs/SPEC.md"] is not None else ()
    for cells in spec_rows:
        if len(cells) != len(SPEC_HEADER_SIZE_HEADER):
            fail(f"docs/SPEC.md: {cells[0]}: row has {len(cells)} cells, "
                 f"expected {len(SPEC_HEADER_SIZE_HEADER)}")
            continue
        kes, _ = header_kind(cells[0])
        if kes is None:
            fail(f"docs/SPEC.md: {cells[0]}: header row not in the raw results")
            continue
        if ("docs/SPEC.md", (kes, "PqOnly")) in checked:
            fail(f"docs/SPEC.md: {cells[0]}: duplicate header row")
            continue
        check("docs/SPEC.md", cells[0], (kes, "PqOnly"), cells[1])
        check("docs/SPEC.md", cells[0], (kes, "Hybrid"), cells[2])
    wp_rows = table_rows(texts["docs/whitepaper.md"], "Header bytes") \
        if texts["docs/whitepaper.md"] is not None else ()
    for cells in wp_rows:
        if len(cells) < 2:
            fail(f"docs/whitepaper.md: {cells[0]}: row has {len(cells)} cells, too few to check")
            continue
        if not is_reference("docs/whitepaper.md", cells[0]):
            check("docs/whitepaper.md", cells[0], header_kind(cells[0]), cells[1])
    site = texts["site/index.html"]
    chart = None if site is None else re.search(
        r'<figure[^>]*aria-label="Header size by configuration, in bytes"[^>]*>(.*?)</figure>',
        site, re.S)
    if site is not None and chart is None:
        fail("site/index.html: header size chart not found")
    elif chart is not None:
        for m in re.finditer(r'<span class="bar-name">([^<]*)</span>(.*?)</div>', chart.group(1), re.S):
            label = m.group(1).strip()
            if is_reference("site/index.html", label):
                continue
            val = re.search(r'<span class="bar-val">([^<]*)</span>', m.group(2))
            check("site/index.html", label, header_kind(label), val.group(1) if val else "")
    for where in ("docs/SPEC.md", "docs/whitepaper.md", "site/index.html"):
        if texts[where] is None:
            # Already named once by read(); "missing from its table"
            # for every kind would name the same cause six more times.
            continue
        for kind in sorted(raw):
            if (where, kind) not in checked:
                fail(f"{where}: {kind} forged header size missing from its table")
    return len(checked)


def main():
    rows = load_raw_rows()
    # None means the raw file already failed by name; the model cannot
    # run on unreadable raw data, so naming it too would double-count
    # one cause (issue #489, the #469 lesson). The measured tables are
    # skipped for the same reason; the header-size check below is
    # independent of the raw JSON and still runs.
    model = check_cert_model() if rows is not None else None
    # None means the model already failed by name; passing it on would
    # re-run the model and name the same failure twice (issue #469).
    # The vote check loads cert_size.py in-process, so it is
    # model-dependent too: running it after a subprocess timeout
    # would hang the gate itself on the same model (issue #471).
    derived = check_derived_header_crypto(model=model) if model is not None else 0
    votes = check_vote_certificate_and_registry() if model is not None else 0
    if rows is not None:
        check_table(ROOT / "bench/results/xeon-4core.md", rows, COLUMNS,
                    XEON_MEASURED_HEADER)
        # signature-choice.md rounds keygen for slow schemes (the precision-
        # aware comparison already covers that) and labels levels and Falcon
        # sizes by hand; annotated=True pins those labels exactly (#407).
        check_table(ROOT / "docs/signature-choice.md", rows, COLUMNS,
                    SIGNATURE_CHOICE_MEASURED_HEADER, annotated=True)
    headers = check_header_sizes()
    if FAILS:
        print("FAIL")
        for f in FAILS:
            print("  " + f)
        sys.exit(1)
    print(f"PASS: {len(rows)} schemes checked in 3 published tables; "
          f"{derived} derived header-crypto rows; {votes} vote-certificate "
          f"rows plus registry/assumptions; {headers} header sizes in 3 places")


if __name__ == "__main__":
    if sys.argv[1:]:
        # Issue #266: this gate takes no arguments; a typo'd flag must not
        # print PASS as if the intended invocation ran.
        print(f"check_evidence.py: unexpected argument {sys.argv[1]!r} "
              "(usage: python3 scripts/check_evidence.py)", file=sys.stderr)
        sys.exit(2)
    main()
