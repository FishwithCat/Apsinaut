"""Check the progressive mesh bake independently of the global source files."""

import unittest

import numpy as np
from scipy.spatial import ConvexHull

from build_lod import MIN_FOCAL_PX, MORPH, hierarchy


class GlobeTests(unittest.TestCase):
    def test_ordered_collapses_keep_a_closed_sphere_and_shore(self):
        directions = np.random.default_rng(42).normal(size=(200, 3))
        points = directions / np.linalg.norm(directions, axis=1)[:, None] * 6371000
        faces = ConvexHull(points).simplices.copy()
        flipped = np.linalg.det(points[faces]) < 0
        faces[flipped] = faces[flipped, ::-1]
        land = points[faces, 1].mean(axis=1) > 0
        zeros = np.zeros(len(points))
        moves = hierarchy(points, zeros, faces, land, zeros, stop_faces=100)
        self.assertGreater(len(moves), 0)
        minimum = np.zeros(len(points))
        for source, target, scale in moves:
            s, t = int(source), int(target)
            fan = (faces == s).any(axis=1)
            pair = fan & (faces == t).any(axis=1)
            self.assertEqual(pair.sum(), 2)
            if land[fan].any() and not land[fan].all():
                self.assertEqual(land[pair].sum(), 1)
            # Allow one part in 10^12 for the two f64 norm implementations.
            self.assertGreaterEqual(scale * (1 + 1e-12), minimum[s])
            adjacent = np.unique(faces[fan])
            run = np.linalg.norm(points[adjacent] - points[s], axis=1)
            minimum[adjacent] = np.maximum(
                minimum[adjacent], scale * MORPH + run / MIN_FOCAL_PX
            )
            faces, land = faces[~pair], land[~pair]
            faces[faces == s] = t
            self.assertTrue((np.linalg.det(points[faces]) > 0).all())
        edges = list(zip(faces.ravel(), np.roll(faces, -1, axis=1).ravel()))
        self.assertEqual(len(edges), len(set(edges)))
        self.assertEqual(set(edges), {(b, a) for a, b in edges})
