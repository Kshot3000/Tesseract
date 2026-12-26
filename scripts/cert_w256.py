#!/usr/bin/env python3
"""Recompute Leios Telescope certificate sizes with w=256 WOTS+ votes.

Track B1 of issue #598. Desk computation only: every input is a measured
figure already on main, and the script asserts that its accounting
reproduces the measured w=16 certificate sizes exactly before applying
the w=256 vote size.

Measured inputs and their sources:
- Short vote 726 B, full vote 1,408 B, period anchor 694 B, Telescope
  distinct-vote counts and certificate sizes per scale:
  bench/results/leios-cert-scales.md (issue #515, PR #522).
- WOTS+ bare signature 560 B at w=16 (LEN 35) and 288 B at w=256
  (LEN 18), n = 16 B both; verify hash counts 264 (w=16) and 2,365
  (w=256); sign hash counts 260 and 2,224:
  bench/results/wots-w256.md (issue #59).
- Modelled Leios payload capacity 85,791 B: docs/leios-envelope.md.

Decomposition (derived from src/hashkes.rs / src/vote.rs encoding):
a short vote is 4 B seat + SlotSig. SlotSig is the WOTS+ part
(1 B count + LEN x 16 B) plus the bottom Merkle path
(1 B count + 10 x 16 B = 161 B, unchanged by w). At w=16 the WOTS+
part is 561 B, so the short vote is 4 + 561 + 161 = 726 B, matching
the measured size. At w=256 the WOTS+ part is 289 B, giving a 454 B
short vote. A full vote and a period anchor each carry a second WOTS+
part (the top signature), so each shrinks by another 272 B.

Assumption (labelled Estimate in the results doc): the Telescope
distinct-vote counts and the certificate framing overhead are
unchanged by w. The overhead is empirically w-independent in the
measured data: at every scale it is identical for the full-vote and
short-vote certificates, so it contains no WOTS+ bytes.
"""

# scale: (distinct votes, cert overhead B, quorum, measured short cert B,
#         measured full-vote Telescope cert B, measured cert verify ms)
SCALES = {
    208: (161, 632, 156, 117_518, 227_320, 7.89),
    500: (236, 640, 375, 171_976, 332_928, 11.63),
    900: (270, 642, 675, 196_662, 380_802, 14.18),
    1500: (288, 644, 1125, 209_732, 406_148, 14.72),
}

ENVELOPE_B = 85_791  # docs/leios-envelope.md, modelled
NODE_B = 16
BOTTOM_PATH_B = 1 + 10 * NODE_B  # 161 B, w-independent


def wots_part_b(len_chains: int) -> int:
    return 1 + len_chains * NODE_B


SHORT_VOTE_W16 = 4 + wots_part_b(35) + BOTTOM_PATH_B   # 726
SHORT_VOTE_W256 = 4 + wots_part_b(18) + BOTTOM_PATH_B  # 454
FULL_VOTE_W16 = 1_408
ANCHOR_W16 = 694
DELTA_PER_WOTS = wots_part_b(35) - wots_part_b(18)     # 272
FULL_VOTE_W256 = FULL_VOTE_W16 - 2 * DELTA_PER_WOTS    # 864
ANCHOR_W256 = ANCHOR_W16 - DELTA_PER_WOTS              # 422

# Measured WOTS+ hash counts (bench/results/wots-w256.md).
VERIFY_HASHES = {16: 264, 256: 2_365}
SIGN_HASHES = {16: 260, 256: 2_224}
PATH_HASHES = 10  # bottom Merkle path, w-independent


def main() -> None:
    assert SHORT_VOTE_W16 == 726
    print(f"short vote: w=16 {SHORT_VOTE_W16} B -> w=256 {SHORT_VOTE_W256} B")
    print(f"full vote:  w=16 {FULL_VOTE_W16} B -> w=256 {FULL_VOTE_W256} B")
    print(f"anchor:     w=16 {ANCHOR_W16} B -> w=256 {ANCHOR_W256} B")
    print(f"envelope (modelled): {ENVELOPE_B} B")
    print()
    hdr = f"{'seats':>6} {'distinct':>8} {'short cert w256':>15} {'headroom':>9} {'full-tel w256':>13} {'full cert w256':>14} {'anchors/period':>14} {'break-even':>10}"
    print(hdr)
    for seats, (distinct, overhead, quorum, meas_short, meas_full, _v) in SCALES.items():
        # The accounting must reproduce the measured w=16 sizes exactly.
        assert distinct * SHORT_VOTE_W16 + overhead == meas_short, seats
        assert distinct * FULL_VOTE_W16 + overhead == meas_full, seats
        short = distinct * SHORT_VOTE_W256 + overhead
        full_tel = distinct * FULL_VOTE_W256 + overhead
        full_cert = quorum * FULL_VOTE_W256
        anchors = ANCHOR_W256 * seats
        # Break-even basis matches leios-cert-scales.md: anchors per period
        # divided by the per-certificate saving of short votes over the
        # full-vote Telescope at the same w.
        breakeven = anchors / (full_tel - short)
        print(f"{seats:>6} {distinct:>8} {short:>15} {ENVELOPE_B - short:>9} "
              f"{full_tel:>13} {full_cert:>14} {anchors:>14} {breakeven:>10.2f}")
    ratio = (VERIFY_HASHES[256] + PATH_HASHES) / (VERIFY_HASHES[16] + PATH_HASHES)
    print()
    print(f"per-short-vote verify hashes: w=16 {VERIFY_HASHES[16] + PATH_HASHES}, "
          f"w=256 {VERIFY_HASHES[256] + PATH_HASHES}, ratio {ratio:.2f}x")
    print(f"sign hashes per vote: w=16 {SIGN_HASHES[16]}, w=256 {SIGN_HASHES[256]} "
          f"({SIGN_HASHES[256] / SIGN_HASHES[16]:.1f}x, Measured counts)")
    est900 = SCALES[900][5] * ratio
    print(f"900-seat short-cert verify, scaled by hash-count ratio (Estimate): {est900:.1f} ms "
          f"(measured w=16: {SCALES[900][5]} ms)")


if __name__ == "__main__":
    main()
