"""Build a view-independent sequence of reversible spherical edge collapses."""

import numpy as np

# The renderer uses at least this focal length in pixels. A split spans
# the distance interval [f * error, f * error * MORPH] in meters.
MIN_FOCAL_PX = 600.0
MORPH = 1.20


def norm(v):
    return np.sqrt(np.einsum("ij,ij->i", v, v))


def hierarchy(points, heights, faces, land, local_weight, stop_faces=5000):
    """Return (removed vertex, survivor, scale in meters) in collapse order."""
    n = len(points)
    minimum = np.zeros(n)
    result = []
    while len(faces) > stop_faces:
        a = faces.ravel()
        b = np.roll(faces, -1, axis=1).ravel()
        c = np.roll(faces, 1, axis=1).ravel()
        dry = np.repeat(land, 3)
        coast = np.bincount(a[dry], minlength=n).astype(bool) & np.bincount(
            a[~dry], minlength=n
        ).astype(bool)
        length = norm(points[a] - points[b])
        # Order contractions by projected edge length, relief and coast error.
        # Give the launch site's measured topography a tighter pixel budget.
        local = local_weight[a]
        error = np.maximum(
            length / (32.0 - 26.0 * local), np.abs(heights[a] - heights[b]) / 0.40
        )
        error = np.where(coast[a], length / (4.0 - 3.3 * local), error)
        # Only contract a shoreline along its own boundary, never across
        # an inlet. Two consecutive dry triangles share an interior edge.
        both = coast[a] & coast[b]
        edges = a[both] * n + b[both]
        reverse = b[both] * n + a[both]
        along = np.isin(reverse, edges[dry[both]]) != dry[both]
        eligible = ~coast[a]
        eligible[both] = along
        error[~eligible] = np.inf
        best = np.full(n, np.inf)
        np.minimum.at(best, a, error)
        # Break equal-error ties by the last outgoing edge in face order.
        choice = np.zeros(n, dtype=int)
        choose = np.flatnonzero(error == best[a])
        np.maximum.at(choice, a[choose], choose)
        target = b[choice]
        # Keep every surviving face outward throughout the contraction.
        # Signed volume varies linearly as one corner moves along the edge.
        dest = target[a]
        deleted = (dest == b) | (dest == c)
        u = points[b] - points[dest]
        v = points[c] - points[dest]
        cross = np.cross(u, v)
        area = np.einsum("ij,ij->i", cross, points[dest])
        valid = area > 0.035 * norm(points[dest]) * np.maximum(norm(u), norm(v)) ** 2
        best[a[~deleted & ~valid]] = np.inf
        best = np.maximum(best, minimum)
        # Choose nonadjacent local minima. A vertex may move only after
        # every earlier contraction touching one of its faces has finished.
        disallow = (best[a] > best[b]) | ((best[a] == best[b]) & (a > b))
        selected = np.isfinite(best)
        selected[a[disallow]] = False
        if not selected.any():
            break
        src = np.flatnonzero(selected)
        result.append(np.column_stack((src, target[src], best[src])))
        mask = selected[a]
        # Distance to a neighbor differs by at most the edge length.
        # This bound covers all camera locations at any supported focal
        # length, even if two edge directions are nearly collinear.
        np.maximum.at(
            minimum, b[mask], best[a[mask]] * MORPH + length[mask] / MIN_FOCAL_PX
        )
        # Each edge belongs to two faces. Remove precisely this pair.
        remove = (mask & deleted).reshape(-1, 3).any(axis=1)
        assert remove.sum() == 2 * len(src)
        mapping = np.arange(n)
        mapping[src] = target[src]
        faces = mapping[faces[~remove]]
        land = land[~remove]
    return np.vstack(result) if result else np.empty((0, 3))
