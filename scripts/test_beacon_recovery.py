"""Regression rows for the research-only recovery argument."""
import unittest

from enumerate_beacon import enumerate_triples


class RecoveryTests(unittest.TestCase):
    def test_published_counts(self):
        for n, t, total, failures, minimum in [
            (3, 1, 27, 6, 0), (4, 1, 64, 0, 1),
            (6, 2, 3375, 90, 0), (7, 2, 9261, 0, 1),
            (9, 3, 592704, 1680, 0), (10, 3, 1728000, 0, 1),
        ]:
            with self.subTest(n=n, t=t):
                self.assertEqual(enumerate_triples(n, t), (total, failures, minimum))

    def test_no_faults(self):
        self.assertEqual(enumerate_triples(4, 0), (1, 0, 4))

    def test_invalid(self):
        for args in [(0, 0), (2, -1), (2, 3)]:
            with self.assertRaises(ValueError):
                enumerate_triples(*args)
