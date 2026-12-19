"""Simplify the sampled Wenchang surface in launch-frame east/north meters."""

import numpy as np
from scipy.spatial import Delaunay, cKDTree

LAUNCH_RADIUS_M = 1500.0
MIN_ANGLE_RAD = np.deg2rad(20.0)


def terrain_features(mesh, heights, shore):
    """Mark strict local summits and both faces of prominent ridges and valleys."""
    faces = mesh.simplices
    p = mesh.points[faces]
    z = np.maximum(heights[faces], 0)
    grades = np.linalg.solve(p[:, 1:] - p[:, :1], (z[:, 1:] - z[:, :1])[..., None])[
        ..., 0
    ]
    # Neighbor i lies across the edge opposite vertex i. For each CCW
    # face, project the two gradients inward, ignoring along-ridge tilt.
    edge = np.roll(p, 1, axis=1) - np.roll(p, -1, axis=1)
    normal = edge[:, :, [1, 0]] * [-1, 1]
    left = (grades[:, None] * normal).sum(axis=2)
    right = -(grades[mesh.neighbors] * normal).sum(axis=2)
    land = (shore[faces] > 0).all(axis=1)
    interior = (mesh.neighbors >= 0) & land[:, None] & land[mesh.neighbors]
    # Normals have edge length. Require both sides to rise or fall by
    # 4 m per edge length or a 0.3% grade, whichever is larger.
    limit = np.maximum(4.0, 0.003 * np.linalg.norm(edge, axis=2))
    folds = interior & (
        (np.minimum(left, right) > limit) | (np.maximum(left, right) < -limit)
    )
    highest = np.full(len(heights), -np.inf)
    np.maximum.at(highest, faces, np.roll(z, 1, axis=1))
    np.maximum.at(highest, faces, np.roll(z, -1, axis=1))
    peaks = (heights > highest) & (heights >= 4)
    return peaks, folds.any(axis=1)


def _min_angle_sine(triangles):
    """Sine increases monotonically up to the largest possible minimum (π/3)."""
    edges = np.roll(triangles, -1, axis=-2) - triangles
    length = np.linalg.norm(edges, axis=-1)
    area2 = np.linalg.det(edges[..., :2, :])
    return area2 * length.min(axis=-1) / length.prod(axis=-1)


def _shape_samples(tree, triangles):
    """Try filling skinny triangles with the sample nearest their circumcenter."""
    thin = triangles[_min_angle_sine(triangles) < np.sin(MIN_ANGLE_RAD)]
    v = thin[:, 1:] - thin[:, :1]
    offset = np.linalg.solve(2 * v, (v * v).sum(axis=2, keepdims=True))[..., 0]
    return tree.query(thin[:, 0] + offset)[1]


def _error_samples(mesh, faces, xy, missing, radius, up, depth):
    """Return the worst out-of-budget sample in each reduced face."""
    region = mesh.find_simplex(xy[missing])
    assert (region >= 0).all(), "An omitted sample escaped the original hull"
    corners = faces[region]
    affine = mesh.transform[region]
    uv = (affine[:, :2] @ (xy[missing] - affine[:, 2])[..., None])[..., 0]
    weights = np.column_stack([uv, 1 - uv.sum(axis=1)])

    def residual(values):
        return np.abs((weights * values[corners]).sum(axis=1) - values[missing])

    # Bound the weighted RMS distance to the corners so that flat plains
    # and open water retain local color variation even at zero height error.
    distance2 = ((xy[corners] - xy[missing, None]) ** 2).sum(axis=2)
    span = np.sqrt(np.maximum(0, (weights * distance2).sum(axis=1)))
    r = radius[missing]
    score = np.maximum.reduce(
        [
            residual(up) / np.clip(0.0004 * r, 1.0, 40.0),
            residual(depth) / np.maximum(5.0, depth[missing] * 0.25),
            span / np.minimum(50.0 + 0.06 * r, 52000.0),
        ]
    )
    worst = np.ones(len(faces))
    np.maximum.at(worst, region, score)
    return missing[(score > 1) & (score == worst[region])]


def _restore_faces(original, fixed, faces, shore):
    # Removing sites leaves the circumcircles of protected faces empty.
    # Near-cocircular sites can still change diagonals in Qhull. Reuse the
    # original faces in those regions, including their order for shore cuts.
    xy = original.points
    parent = original.find_simplex(xy[faces].mean(axis=1))
    assert (parent >= 0).all()
    free = faces[~fixed[parent]]
    wet = shore[free] <= 0
    assert (wet.all(axis=1) == wet.any(axis=1)).all(), "Unexpected shore crossing"
    result = np.vstack([original.simplices[fixed], free])
    # Reject a mismatched patch boundary or overlapping faces before baking.
    a = result.astype(np.int64).ravel()
    b = np.roll(result, -1, axis=1).ravel()
    edges = a * len(xy) + b
    assert len(np.unique(edges)) == len(edges)
    assert (~np.isin(b * len(xy) + a, edges)).sum() == len(original.convex_hull)
    return result


def simplify(xy, heights, shore, radius_m):
    """Reduce samples before shoreline cuts. Heights and sphere radius are in meters.

    The shore field is positive on land. Water has negative bathymetry but
    lies on the sea-level sphere. All retained samples keep their input values.
    """
    original = Delaunay(xy)
    faces = original.simplices
    radius = np.linalg.norm(xy, axis=1)
    peaks, flanks = terrain_features(original, heights, shore)
    wet = shore[faces] <= 0
    borders = wet.any(axis=1) & ~wet.all(axis=1)
    fixed = borders | flanks | (radius[faces].min(axis=1) <= LAUNCH_RADIUS_M)
    keep = peaks.copy()
    keep[original.convex_hull] = True
    keep[faces[fixed]] = True

    # Measure tangent-frame surface error including spherical sag. The water
    # palette saturates at 1180 m, so deeper bathymetry needs no extra sites.
    up = np.sqrt((radius_m + np.maximum(heights, 0)) ** 2 - radius**2) - radius_m
    depth = np.clip(-heights, 0, 1180)
    tree = cKDTree(xy)
    while True:
        # An insertion can change neighboring faces. Recheck every omitted
        # sample until the mesh is stable. Each pass only adds original sites.
        ids = np.flatnonzero(keep)
        if len(ids) == len(xy):
            return xy, heights, shore, original.simplices
        reduced = Delaunay(xy[ids])
        faces = ids[reduced.simplices]
        missing = np.flatnonzero(~keep)
        add = _error_samples(reduced, faces, xy, missing, radius, up, depth)
        repair = _shape_samples(tree, xy[faces])
        repair = repair[~keep[repair]]
        if not len(add) and not len(repair):
            break
        keep[add] = True
        keep[repair] = True

    faces = _restore_faces(original, fixed, faces, shore)
    assert np.array_equal(np.unique(faces), ids)
    return xy[ids], heights[ids], shore[ids], (np.cumsum(keep) - 1)[faces]


def improve_quads(xy, faces, start):
    """In place, choose the cut quad diagonal maximizing the smallest angle."""
    quads = np.column_stack([faces[start], faces[start + 1, 2]])
    current = quads[:, [[0, 1, 2], [0, 2, 3]]]
    other = quads[:, [[0, 1, 3], [1, 2, 3]]]
    far = np.linalg.norm(xy[quads], axis=-1).min(axis=1) > LAUNCH_RADIUS_M
    before = _min_angle_sine(xy[current]).min(axis=1)
    after = _min_angle_sine(xy[other]).min(axis=1)
    flip = (after > before) & far
    faces[start[flip]] = other[flip, 0]
    faces[start[flip] + 1] = other[flip, 1]
