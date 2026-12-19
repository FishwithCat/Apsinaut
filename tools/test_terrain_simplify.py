"""Synthetic terrain checks. No source rasters or graphics adapter required."""

import unittest

import numpy as np
from scipy.spatial import Delaunay

from build_wenchang import R, split_coast
from terrain_simplify import improve_quads, simplify, terrain_features


class TerrainTests(unittest.TestCase):
    def test_opposing_slopes_across_a_tilted_edge(self):
        xy = np.array([[0, 0], [120, 0], [60, 100], [60, -100]])
        mesh = Delaunay(xy)
        # The central edge rises eastward. Only north/south slopes count.
        for north, south, folded in [
            (30, 30, True),
            (70, 70, True),
            (30, 70, False),
            (51, 51, False),
        ]:
            with self.subTest(north=north, south=south):
                heights = np.array([40, 60, north, south])
                _, flanks = terrain_features(mesh, heights, np.ones(4))
                np.testing.assert_array_equal(flanks, [folded, folded])

    def test_sample_budgets_on_a_flat_square(self):
        # At 5 km the vertical error budget is 2 m and the span budget
        # is 350 m. A 1 m dip may disappear, a 3 m dip must survive.
        square = np.array([[-1, -1], [1, -1], [1, 1], [-1, 1], [0, 0]])

        def count(height, center, half_width=80, east=5000):
            xy = square * half_width + [east, 0]
            h = np.array([height] * 4 + [center], dtype=float)
            return len(simplify(xy, h, np.sign(h), R)[0])

        self.assertEqual(count(10, 9), 4)
        self.assertEqual(count(10, 7), 5)
        self.assertEqual(count(10, 11), 5)  # Strict summit even within budget.
        self.assertEqual(count(10, 10, east=0), 5)  # Protected launch site.
        self.assertEqual(count(10, 10, half_width=300), 5)  # Span exceeds 350 m.
        self.assertEqual(count(-20, -20), 4)
        self.assertEqual(count(-20, -50), 5)  # Preserve depth-dependent tint.
        # At 800 km the 35 km span fits the spacing budget, but the
        # roughly 100 m of spherical sag exceeds the 40 m error limit.
        self.assertEqual(count(-20, -20, half_width=25000, east=800000), 5)

    def test_restore_sample_in_skinny_cavity(self):
        # The apex angle of the outer triangle is about 16°, under the
        # 20° target. The interior site near the circumcenter repairs it.
        xy = np.array([[-25, 0], [25, 0], [0, 175], [0, 85]]) + [5000, 0]
        kept, *_ = simplify(xy, np.ones(4), np.ones(4), R)
        np.testing.assert_array_equal(kept, xy)

    def test_cut_quad_keeps_boundary_and_improves_diagonal(self):
        xy = np.array([[0, 0], [2, 0], [2, 2], [0, 1]])
        faces = np.array([[0, 1, 2], [0, 2, 3]])
        start = np.array([0])
        improve_quads(xy, faces, start)
        np.testing.assert_array_equal(faces, [[0, 1, 2], [0, 2, 3]])
        improve_quads(xy + [5000, 0], faces, start)
        np.testing.assert_array_equal(faces, [[0, 1, 3], [1, 2, 3]])

    def test_coast_segments_survive_retriangulation(self):
        xy = np.mgrid[-6:7, -6:7].reshape(2, -1).T * 80.0 + [6000, 0]
        xy += np.random.default_rng(101).uniform(-10, 10, xy.shape)
        shore = xy[:, 1] - 110 * np.sin(xy[:, 0] / 120)
        h = np.sign(shore) * 10

        def coastline(points, _, field, faces):
            # Compare exact pairs of coordinates, including shared cuts.
            segments = set()
            for face in faces:
                on_shore = face[field[face] == 0]
                if len(on_shore) == 2:
                    segments.add(tuple(sorted(map(tuple, points[on_shore]))))
            return segments

        original = split_coast(xy, h, shore, Delaunay(xy).simplices)
        reduced = split_coast(*simplify(xy, h, shore, R))
        self.assertLess(len(reduced[3]), len(original[3]))
        self.assertTrue(coastline(*original))
        self.assertEqual(coastline(*original), coastline(*reduced))
