"""Exhaustive small-roster availability check. Research only."""
import argparse
from itertools import combinations, product


def enumerate_triples(n, t):
    """Return ordered triples, empty survivor sets and minimum survivors."""
    if not 0 <= t <= n or n == 0:
        raise ValueError("require n > 0 and 0 <= t <= n")
    masks = [sum(1 << i for i in subset) for subset in combinations(range(n), t)]
    total = empty = 0
    minimum = n
    for corrupt, missing, excluded in product(masks, repeat=3):
        survivors = n - (corrupt | missing | excluded).bit_count()
        total += 1
        empty += survivors == 0
        minimum = min(minimum, survivors)
    return total, empty, minimum


if __name__ == "__main__":
    argparse.ArgumentParser(description=__doc__).parse_args()
    print("n t triples zero minimum")
    for faults in range(1, 4):
        for size in (3 * faults, 3 * faults + 1):
            print(size, faults, *enumerate_triples(size, faults))
