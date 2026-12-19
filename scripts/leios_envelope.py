"""Research-only Leios byte and schedule model. Never verifies or accepts proofs."""

import argparse
from dataclasses import dataclass


def integer(value, minimum=0):
    if type(value) is not int or value < minimum:
        raise ValueError(f"expected an integer >= {minimum}")
    return value


def head(n):
    """Shortest definite CBOR argument header, including the initial byte."""
    integer(n)
    for limit, size in ((24, 1), (256, 2), (65536, 3), (2**32, 5), (2**64, 9)):
        if n < limit:
            return size
    raise ValueError("CBOR argument out of range")


def bstr(n):
    return head(n) + n


def bitmap_bytes(seats):
    if integer(seats, 1) > 65536:
        raise ValueError("committee exceeds bitmap capacity")
    return (seats + 7) // 8


@dataclass(frozen=True)
class Envelope:
    """Fixed inputs for a hypothetical body containing one certificate."""

    seats: int = 900
    body: int = 90112
    reserve: int = 0
    profile: str = "pair"
    epoch: int = 0
    registered: bool = False
    account_bytes: int = 29

    def __post_init__(self):
        bitmap_bytes(self.seats)
        integer(self.body, 1)
        integer(self.reserve)
        head(self.epoch)
        integer(self.account_bytes, 1)
        if self.profile not in ("pair", "draft"):
            raise ValueError("unknown envelope")
        if self.profile == "draft" and self.seats != 900:
            raise ValueError("draft scenario fixes 900 seats")
        if type(self.registered) is not bool:
            raise ValueError("registered must be boolean")

    def encoded(self, proof):
        """Arithmetic length only. Other RB fields are accounted for separately."""
        bitmap = bstr(bitmap_bytes(self.seats))
        if self.profile == "pair":
            return head(2) + bitmap + bstr(proof)
        # Six integer keys 0..5, block hash, epoch, bitmap, ID/null, account, proof.
        return (head(6) + 6 + bstr(32) + head(self.epoch) + bitmap
                + (bstr(28) if self.registered else 1)
                + bstr(self.account_bytes) + bstr(proof))

    def margin(self, proof):
        return self.body - self.reserve - self.encoded(proof)

    def capacity(self):
        """Largest in-range payload in bytes, or None if no candidate fits."""
        low, high = (65536, 204800) if self.profile == "draft" else (1, 2**64 - 1)
        high = min(high, self.body)
        if high < low or self.margin(low) < 0:
            return None
        while low < high:
            mid = (low + high + 1) // 2
            if self.margin(mid) >= 0:
                low = mid
            else:
                high = mid - 1
        return low


def weight(bitmap, stakes, total_active, numerator=3, denominator=4):
    """Return signed weight and required weight under the CIP displayed inequality."""
    integer(total_active, 1)
    if integer(numerator, 1) > integer(denominator, 1):
        raise ValueError("fraction exceeds one")
    if type(bitmap) is not bytes or len(bitmap) != bitmap_bytes(len(stakes)):
        raise ValueError("wrong bitmap width")
    if bitmap[-1] & ((1 << (-len(stakes) % 8)) - 1):
        raise ValueError("nonzero unused bits")
    if sum(integer(s) for s in stakes) > total_active:
        raise ValueError("committee stake exceeds total active stake")
    signed = sum(s for i, s in enumerate(stakes) if bitmap[i // 8] & (128 >> (i % 8)))
    return signed, (total_active * numerator + denominator - 1) // denominator


def window(announcement, current, same_epoch, *, hdr=1000, vote=4000,
           diffusion=7000, slot_ms=1000, primary=1, standby=1):
    """Hypothetical half-open windows, assuming the announcement is still pending."""
    for value in (announcement, current, hdr, vote, diffusion, primary, standby):
        integer(value)
    integer(slot_ms, 1)
    if type(same_epoch) is not bool:
        raise ValueError("expected epoch comparison")
    if not same_epoch:
        return "expired"
    delay = (3 * hdr + vote + diffusion + slot_ms - 1) // slot_ms
    elapsed = current - announcement - delay
    if elapsed < 0:
        return "early"
    if elapsed < primary:
        return "primary"
    if elapsed < primary + standby:
        return "standby"
    return "fallback"


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--body", type=int, default=90112)
    p.add_argument("--reserve", type=int, default=0, help="all non-certificate body bytes")
    p.add_argument("--seats", type=int, default=900)
    p.add_argument("--epoch", type=int, default=0)
    p.add_argument("--proof", type=int, nargs="+", default=[65536, 85000, 150000, 204800])
    args = p.parse_args()
    profiles = [("pair", False)]
    if args.seats == 900:
        profiles += [("draft", False), ("draft", True)]
    print("Research arithmetic only. No proof verification. All sizes in bytes.")
    print(f"body={args.body} reserve={args.reserve} seats={args.seats} epoch={args.epoch}")
    for profile, registered in profiles:
        env = Envelope(args.seats, args.body, args.reserve, profile, args.epoch, registered)
        label = "pair" if profile == "pair" else ("draft-ID" if registered else "draft-null")
        print(f"{label} max_payload={env.capacity()}")
        for n in args.proof:
            integer(n, 1)
            if profile == "draft" and not 65536 <= n <= 204800:
                print(f"  payload={n} outside draft length range")
                continue
            print(f"  payload={n} certificate={env.encoded(n)} margin={env.margin(n):+d}")


if __name__ == "__main__":
    main()
