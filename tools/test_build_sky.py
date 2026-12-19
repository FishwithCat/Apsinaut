"""Synthetic point-source checks without the NASA downloads."""

import unittest

import numpy as np

from build_sky import star_points


class StarTests(unittest.TestCase):
    def test_flat_peak_across_ra_seam_is_one_star(self):
        sky = np.zeros((9, 18, 3), dtype=np.float32)
        sky[3:6, [0, 1, -2, -1]] = [1, 0.5, 0.25]
        points = star_points(sky)
        self.assertEqual(points.shape, (1, 8))
        u, v = points[0, :4].view("<u2")
        self.assertEqual(u, 0)
        self.assertEqual(v, 32768)  # Equator rounded to nearest 16-bit code.
        r, g, b, halo = points[0, 4:]
        self.assertGreater(r, g)
        self.assertGreater(g, b)
        self.assertEqual(halo, 255)

    def test_poles_do_not_wrap_or_inflate_halos(self):
        sky = np.zeros((32, 64, 3), dtype=np.float32)
        sky[0, 10:21] = 1
        sky[-1, 10:21] = 0.5
        sky[16, 10:21] = 1
        points = star_points(sky)
        self.assertEqual(points[:, 7].tolist(), [0, 255, 0])

    def test_below_threshold_is_empty(self):
        sky = np.full((4, 8, 3), 0.02, dtype=np.float32)
        self.assertEqual(star_points(sky).shape, (0, 8))
