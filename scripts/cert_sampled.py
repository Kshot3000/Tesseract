#!/usr/bin/env python3
"""Sampled-committee costing for the Leios PQ certificate (issue #598, B2).

Desk computation only. Size inputs are the w=256 figures Derived in
Track B1 (PR #600, branch cert-w256-b1-598) from Measured data on main:
short vote 454 B, framing overhead 642 B (900-seat scale), modelled
envelope 85,791 B (docs/leios-envelope.md). Probability inputs are
exact binomial tails computed here -- the binomial model itself is an
assumption and is labelled Conjectured in the results doc: real
sampling is stake-weighted, without replacement, and driven by the
epoch randomness (whose PQ security carries the iVRF Gaps).

Model: a committee of s seats is sampled from the full committee;
the certificate carries at most s distinct w=256 short votes
(worst case: every sampled seat votes), so its size is bounded by
s * 454 + 642. Quorum q = ceil(2s/3). Two failure events:
  forge:    adversary alone reaches q votes, X >= q
  compose:  adversary reaches one third of the sample, X >= ceil(s/3)
            (the BFT composition assumption fails for that sample;
            equivalently the honest sampled seats fall below quorum,
            so this is also the liveness-failure event)
with X ~ Binomial(s, f) for adversarial seat fraction f.
"""
import math
from math import comb

VOTE_B = 454        # w=256 short vote, Derived (B1)
OVERHEAD_B = 642    # 900-seat framing overhead, Measured (leios-cert-scales)
ENVELOPE_B = 85_791
SAMPLES = [48, 72, 96, 120, 150, 180, 187]
FRACTIONS = [0.20, 0.25, 1 / 3]


def tail(s: int, f: float, thr: int) -> float:
    return sum(comb(s, k) * f**k * (1 - f) ** (s - k) for k in range(thr, s + 1))


def log2p(p: float) -> str:
    return f"{math.log2(p):.1f}" if p > 0 else "-inf"


def main() -> None:
    max_s = (ENVELOPE_B - OVERHEAD_B) // VOTE_B
    print(f"max sampled seats whose worst-case cert fits the envelope: {max_s}")
    assert max_s == 187
    assert max_s * VOTE_B + OVERHEAD_B <= ENVELOPE_B < (max_s + 1) * VOTE_B + OVERHEAD_B
    print()
    print(f"{'s':>4} {'q':>4} {'worst cert B':>12} {'headroom':>9} | "
          f"{'log2 P(forge) f=.20/.25/1/3':>28} | {'log2 P(compose) f=.20/.25/1/3':>30}")
    for s in SAMPLES:
        q = math.ceil(2 * s / 3)
        cert = s * VOTE_B + OVERHEAD_B
        forge = "/".join(log2p(tail(s, f, q)) for f in FRACTIONS)
        compose = "/".join(log2p(tail(s, f, math.ceil(s / 3))) for f in FRACTIONS)
        print(f"{s:>4} {q:>4} {cert:>12} {ENVELOPE_B - cert:>9} | {forge:>28} | {compose:>30}")
    # Smallest sample whose forgery probability at f = 1/3 is <= 2^-40.
    for s in range(3, 400):
        if tail(s, 1 / 3, math.ceil(2 * s / 3)) <= 2**-40:
            print(f"\nsmallest s with P(forge | f=1/3) <= 2^-40: {s} "
                  f"(worst cert {s * VOTE_B + OVERHEAD_B} B)")
            break


if __name__ == "__main__":
    main()
