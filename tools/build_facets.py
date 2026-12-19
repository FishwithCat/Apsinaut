"""Bake a nested shading field for the Wenchang ascent, independent of its mesh."""

import numpy as np

from build_wenchang import OUT, Coast, sample_terrain, verify_inputs


def bisect(corners, edges, rng):
    # Bisect the longest side near its midpoint to limit skinny descendants.
    i = np.arange(len(corners))
    a, b, c = [corners[i, (edges + j) % 3] for j in range(3)]
    m = a + rng.uniform(0.397, 0.603, (len(a), 1)) * (b - a)
    children = np.stack([a, m, c, m, b, c], axis=1).reshape(-1, 3, 2)
    # Orient the divider from m toward c. The first child is on its left.
    edge = c - m
    normal = np.column_stack([-edge[:, 1], edge[:, 0]])
    return children, normal / np.linalg.norm(normal, axis=1, keepdims=True), m


def hierarchy():
    # Counterclockwise in east/south meters. The root contains a 340 km
    # disk. Finer scales are needed only near the low portion of the track.
    points = np.array(
        [[-750000.0, -495000.0], [825000.0, -410000.0], [-80000.0, 950000.0]]
    )
    corners = points[None, :, :]
    rng = np.random.default_rng(103)
    levels = []
    offset = 0
    while len(corners):
        edges = np.roll(corners, -1, axis=1) - corners
        lengths = np.linalg.norm(edges, axis=2)
        longest = lengths.max(axis=1)
        area2 = np.linalg.det(edges[:, :2])
        assert np.all(area2 > 0)
        radius = np.linalg.norm(corners.mean(axis=1), axis=1)
        refine = (radius < 340000 + longest) & (
            np.sqrt(area2) > np.maximum(145, radius / 20)
        )
        data = np.zeros((len(corners), 4))
        # Blend minimum altitude and area scale to penalize narrow facets.
        width = 0.5 * (area2 / longest + np.sqrt(area2))
        # Encode width as the length of the split normal, including at leaves.
        data[:, 0] = width
        offset += len(corners)
        data[refine, 3] = offset + np.arange(refine.sum()) * 2
        levels.append((data, corners))
        if not refine.any():
            break
        corners, normal, origin = bisect(
            corners[refine], lengths[refine].argmax(axis=1), rng
        )
        data[refine, :2] = normal * width[refine, None]
        data[refine, 2] = -(data[refine, :2] * origin).sum(axis=1)
    assert len(levels) <= 36 and offset < 2**24
    return tuple(np.vstack(group) for group in zip(*levels))


def bake():
    nodes, corners = hierarchy()
    # Seven samples per face. Use the same rasters and coastal blend as the
    # geometry. Average wet and dry samples separately along the coast.
    center = corners.mean(axis=1, keepdims=True)
    samples = np.concatenate([corners, 0.5 * (corners + center), center], axis=1)
    heights, _ = sample_terrain(samples.reshape(-1, 2) * [1, -1], Coast())
    h = heights.reshape(-1, 7)
    dry = np.maximum(h, 0)
    land = dry.sum(axis=1) / np.maximum(1, (h > 0).sum(axis=1))
    depth = -np.minimum(h, 0).sum(axis=1) / np.maximum(1, (h < 0).sum(axis=1))
    # Least squares slope through two concentric triangles and their center.
    xy = samples - center
    gradient = np.linalg.pinv(xy) @ dry[..., None]
    field = np.column_stack([nodes, land, gradient[:, :, 0], depth]).astype("<f4")
    assert np.isfinite(field).all()
    OUT.mkdir(parents=True, exist_ok=True)
    field.tofile(OUT / "wenchang-facets.bin")
    print(len(field), "shading facets")


if __name__ == "__main__":
    verify_inputs(False)
    bake()
