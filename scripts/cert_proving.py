#!/usr/bin/env python3
"""Track B3 (issue #598) arithmetic: the prove-instead-of-carry workload
and the envelope comparison for every published proof size the survey
cites. All inputs are Measured or Cited in the repo; this script only
multiplies and divides them. Run from the repository root:

    python3 scripts/cert_proving.py
"""

ENVELOPE = 85_791  # docs/leios-envelope.md, draft-with-ID maximum payload

# Measured verify chain-hash counts per WOTS+ vote
# (bench/results/wots-w256.md, identical in all 4 runs).
VERIFY_HASHES = {16: 264, 256: 2_365}

# Vote counts: quorum 675 at 900 seats and 1,125 at 1,500 seats
# (tau = 0.75, bench/results/leios-cert-scales.md); 1,500 is the
# every-seat-votes upper bracket the issue asks for.
VOTE_COUNTS = (675, 1_125, 1_500)

# Published proof / certificate sizes (bytes) with their sources.
# Every one is Cited in docs/prove-instead-of-carry.md.
PUBLISHED = [
    ("RISC Zero succinct receipt (STARK, ~200 kB)", 200_000),
    ("RISC Zero SLH-DSA batch proof, N=1 (218 KiB)", 218 * 1024),
    ("RISC Zero SLH-DSA batch proof, N=512 (454 KiB)", 454 * 1024),
    ("Winterfell STARK, 8,191 state updates (different statement)", 63_706),
    ("Mithril STM concatenation, 3,000 parties, Blake2b-256", 99_384),
    ("Mithril STM concatenation, 3,000 parties, Blake2b-512", 118_760),
    ("On-chain hash commitment only (32 B digest)", 32),
]


def main() -> None:
    print("Verification workload (Derived from Measured inputs)")
    for w, per_vote in VERIFY_HASHES.items():
        for votes in VOTE_COUNTS:
            print(f"  w={w:<3} votes={votes:>5}  verify hashes = {votes * per_vote:,}")
    print()
    print(f"Envelope (docs/leios-envelope.md): {ENVELOPE:,} B")
    for name, size in PUBLISHED:
        verdict = "fits" if size <= ENVELOPE else "does not fit"
        print(f"  {name:<58} {size:>7,} B  {size / ENVELOPE:.2f}x  {verdict}")
    # The survey's headline comparisons, pinned so a source update
    # that changes them fails loudly instead of drifting the doc.
    assert 675 * VERIFY_HASHES[256] == 1_596_375
    assert 1_500 * VERIFY_HASHES[256] == 3_547_500
    assert 200_000 > ENVELOPE and 218 * 1024 > ENVELOPE
    assert 63_706 <= ENVELOPE  # fits numerically; statement differs (see doc)
    print("\nAll assertions passed.")


if __name__ == "__main__":
    main()
