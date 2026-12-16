#!/usr/bin/env python3
"""Size and verification-cost model for Tesseract block headers and vote
certificates at Cardano scale.

Reads benchmark results (JSON from the Rust bench) for per-scheme sizes and
verify times, and prints Markdown tables. Assumptions are listed in ASSUME and
explained in docs/signature-choice.md; change them and re-run.

    python3 model/cert_size.py results/xeon-4core.json
"""
import json
import math
import sys

ASSUME = {
    # Cardano, Nov 2026: ~2,880 registered pools, ~1,230 minting blocks.
    "registered_pools": 2880,
    # Committee sizes to model. Leios/Peras leave N_c as a protocol parameter;
    # 500 and 1000 bracket the designs discussed, 2880 is "every pool votes".
    "committees": [500, 1000, 2880],
    "quorum": 0.75,          # CIP-164 example threshold
    "voter_id_bytes": 2,     # index into the epoch's committee table
    "kes_depth": 6,          # Cardano Sum6KES: 64 periods of 36 h = 90 days
    "hash_bytes": 32,
    "verify_cores": 4,       # a modest relay / phone big-core count
    "praos_block_budget": 90_112,  # current max block body size (bytes)
}

# Typical (not maximum) Falcon signature sizes; liboqs reports padded maxima.
TYPICAL_SIG = {"FN-DSA-512 (Falcon)": 666, "FN-DSA-1024 (Falcon)": 1280}


def kes_sig_bytes(sig, pk, depth, hb):
    """MMM sum-composition KES: leaf signature + leaf vk + one sibling vk hash
    per level (as in Cardano's compact Sum6KES)."""
    return sig + pk + depth * hb


def signature_bytes(row):
    """Model signature size: Falcon typical, otherwise the raw size."""
    return TYPICAL_SIG.get(row["scheme"], row["sig_bytes"])


def vote_certificate(row, committee):
    """Unrounded (bytes, verify ms) for one unaggregated certificate.

    scripts/check_evidence.py calls this directly (issue #416), so the
    published KiB/MiB and ms are rounded once from these values instead
    of being converted again from the KiB/ms printed below.
    """
    quorum = math.ceil(ASSUME["quorum"] * committee)
    size = (quorum * (signature_bytes(row) + ASSUME["voter_id_bytes"])
            + math.ceil(committee / 8))
    # par_verify_per_s is already all-core on the bench host.
    return size, 1000 * quorum / row["par_verify_per_s"]


def registry_bytes(row):
    """Unrounded key-registry bytes: one public key per registered pool."""
    return ASSUME["registered_pools"] * row["pk_bytes"]


def main(path):
    rows = json.load(open(path))
    a = ASSUME
    sigs = [r for r in rows if not r["scheme"].startswith("Hash-VRF")]
    vrf = next(r for r in rows if r["scheme"].startswith("Hash-VRF"))

    print("### Per-block header overhead (one signature + KES path + VRF proof)\n")
    print("| Scheme | Sig (B) | KES sig (B) | + VRF proof (B) | Header crypto total (B) | Share of 88 KB block |")
    print("|---|---|---|---|---|---|")
    for r in sigs:
        s = signature_bytes(r)
        if r["scheme"].startswith("Ed25519"):
            kes, v = 448, 80  # Sum6KES-Ed25519 and ECVRF (today's Praos)
        else:
            kes, v = kes_sig_bytes(s, r["pk_bytes"], a["kes_depth"], a["hash_bytes"]), vrf["sig_bytes"]
        tot = kes + v
        print(f"| {r['scheme']} | {s} | {kes} | {v} | {tot} | {100*tot/a['praos_block_budget']:.1f}% |")

    print("\n### Vote certificate (no aggregation: quorum of individual signatures)\n")
    hdr = "| Scheme | " + " | ".join(
        f"N={n}: size | N={n}: verify ({a['verify_cores']} cores)" for n in a["committees"]) + " |"
    print(hdr)
    print("|---|" + "---|---|" * len(a["committees"]))
    for r in sigs:
        cells = []
        for n in a["committees"]:
            size, t_ms = vote_certificate(r, n)
            cells += [f"{size/1024:.0f} KiB", f"{t_ms:.0f} ms"]
        print(f"| {r['scheme']} | " + " | ".join(cells) + " |")

    print("\n### On-chain key registry (one public key per registered pool)\n")
    print("| Scheme | Registry size |")
    print("|---|---|")
    for r in sigs:
        print(f"| {r['scheme']} | {registry_bytes(r)/1024:.0f} KiB |")


if __name__ == "__main__":
    if len(sys.argv) > 2 or (len(sys.argv) == 2 and sys.argv[1].startswith("-")):
        # Issue #266: refuse extra/flag arguments instead of ignoring them.
        bad = sys.argv[2] if len(sys.argv) > 2 else sys.argv[1]
        print(f"cert_size.py: unexpected argument {bad!r} "
              "(usage: python3 model/cert_size.py [results.json])", file=sys.stderr)
        sys.exit(2)
    main(sys.argv[1] if len(sys.argv) > 1 else "results/xeon-4core.json")
