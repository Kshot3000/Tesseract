import unittest

from leios_envelope import Envelope, bitmap_bytes, head, weight, window


class EnvelopeTests(unittest.TestCase):
    def test_cbor_boundaries(self):
        for n, before, after in [(24, 1, 2), (256, 2, 3), (65536, 3, 5), (2**32, 5, 9)]:
            self.assertEqual((head(n - 1), head(n)), (before, after))
        for n in (-1, True, 1.5, 2**64):
            with self.assertRaises(ValueError):
                head(n)

    def test_pair_baseline(self):
        self.assertEqual(Envelope().encoded(48), 166)
        self.assertEqual([bitmap_bytes(n) for n in (1, 8, 9, 900, 65536)], [1, 1, 2, 113, 8192])
        for n in (0, 65537):
            with self.assertRaises(ValueError):
                bitmap_bytes(n)

    def test_draft_against_independent_fixture(self):
        # Concrete CBOR map with epoch 700 and a 65536-byte dummy byte string.
        prefix = (bytes.fromhex("a6 00 5820") + bytes(32) + bytes.fromhex("01 1902bc 02 5871")
                  + bytes(113) + bytes.fromhex("03"))
        suffix = bytes.fromhex("04 581d") + bytes(29) + bytes.fromhex("05 5a00010000") + bytes(65536)
        for registered, field in [(False, b"\xf6"), (True, bytes.fromhex("581c") + bytes(28))]:
            env = Envelope(profile="draft", epoch=700, registered=registered)
            self.assertEqual(env.encoded(65536), len(prefix + field + suffix))

    def test_capacity(self):
        for profile, registered, cap in [("pair", False, 85895), ("draft", False, 85820),
                                         ("draft", True, 85791)]:
            env = Envelope(900, 90112, 4096, profile, 700, registered)
            self.assertEqual(env.capacity(), cap)
            self.assertEqual(env.margin(cap), 0)
            self.assertEqual(env.margin(cap + 1), -1)
        self.assertIsNone(Envelope(profile="draft", body=65536).capacity())
        self.assertEqual(Envelope(profile="draft", body=300000).capacity(), 204800)
        with self.assertRaises(ValueError):
            Envelope(profile="draft", seats=500)

    def test_weighted_quorum(self):
        self.assertEqual(weight(b"\xe0", [10, 10, 10, 70], 100), (30, 75))
        self.assertEqual(weight(b"\x80", [75, 5], 100), (75, 75))
        self.assertEqual(weight(b"\xff\x80", [1] * 9, 13), (9, 10))
        for bits in (b"", b"\x01", b"\x80\x00"):
            with self.assertRaises(ValueError):
                weight(bits, [1], 1)
        with self.assertRaises(ValueError):
            weight(b"\x80", [2], 1)

    def test_windows(self):
        self.assertEqual([window(100, i, True) for i in range(113, 117)],
                         ["early", "primary", "standby", "fallback"])
        self.assertEqual(window(100, 114, True, vote=4001), "early")
        self.assertEqual(window(100, 115, True, vote=4001), "primary")
        self.assertEqual(window(100, 116, False), "expired")
        self.assertEqual(window(100, 114, True, primary=0, standby=0), "fallback")
        with self.assertRaises(ValueError):
            window(100, 114, True, slot_ms=0)


if __name__ == "__main__":
    unittest.main()
