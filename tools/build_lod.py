"""Build a view-independent sequence of reversible spherical edge collapses."""

import struct

import numpy as np
from scipy.spatial import ConvexHull

# The renderer uses at least this focal length in pixels. A split spans
# the distance interval [f * error, f * error * MORPH] in meters.
MIN_FOCAL_PX = 600.0
MORPH = 1.20


def norm(v):
    return np.sqrt(np.einsum("ij,ij->i", v, v))


def hierarchy(points, heights, faces, land, stop_faces=5000):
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
        error = np.maximum(length / 32.0, np.abs(heights[a] - heights[b]) / 0.40)
        error = np.where(coast[a], length / 4.0, error)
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


def directions(coords):
    lon, lat = coords.T
    return np.column_stack(
        [np.cos(lat) * np.sin(lon), np.sin(lat), np.cos(lat) * np.cos(lon)]
    )


def angles(xyz):
    x, y, z = xyz.T
    return np.column_stack([np.arctan2(x, z), np.arctan2(y, np.hypot(x, z))])


def boundary(tri):
    edges = np.stack([tri, np.roll(tri, -1, axis=1)], axis=-1).reshape(-1, 2)
    _, first, n = np.unique(
        np.sort(edges, axis=1), axis=0, return_index=True, return_counts=True
    )
    assert n.max() == 2
    return edges[first[n == 1]]


def triangulate(coords):
    # Triangulate exactly the same angular samples as the runtime decodes.
    coords = coords.astype("<f4").astype(float)
    xyz = directions(coords)
    faces = ConvexHull(xyz).simplices.copy()
    a, b, c = xyz[faces].transpose(1, 0, 2)
    inward = (np.cross(b - a, c - a) * a).sum(axis=1) < 0
    faces[inward] = faces[inward, ::-1]
    assert len(faces) == 2 * len(xyz) - 4 and not len(boundary(faces))
    centers = angles(xyz[faces].sum(axis=1))
    return coords, xyz, faces, centers


def write_globe(
    path,
    radius_m,
    coords,
    xyz,
    faces,
    heights,
    colors,
    dry,
    *,
    min_focal_px=MIN_FOCAL_PX,
):
    assert min_focal_px >= MIN_FOCAL_PX
    points = xyz * (radius_m + heights[:, None])
    ops = hierarchy(points, heights, faces, dry)
    print(len(xyz), "vertices,", len(faces), "faces,", len(ops), "collapses")
    with path.open("wb") as f:
        f.write(
            struct.pack("<4s2I2f", b"LOD2", len(coords), len(ops), min_focal_px, MORPH)
        )
        for (lon, lat), h in zip(coords, heights):
            f.write(struct.pack("<ffh", lon, lat, round(h)))
        f.write(np.column_stack((colors, ~dry)).astype("u1").tobytes())
        f.write(faces.astype("<u4").tobytes())
        for src, dest, scale in ops:
            f.write(struct.pack("<IIf", int(src), int(dest), scale))
