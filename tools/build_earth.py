"""Bake the global mesh and its continuous level-of-detail hierarchy. Run from the project root, see README.md."""

import hashlib
from pathlib import Path
import struct
import zlib

import numpy as np
import rasterio
import shapefile
import shapely
from scipy.spatial import ConvexHull, cKDTree

from build_lod import MIN_FOCAL_PX, MORPH, hierarchy

DATA = Path("target/data")
OUT = Path("assets/earth")


def polygons(name):
    with shapefile.Reader(str(DATA / f"{name}.zip")) as reader:
        return shapely.union_all(
            [shapely.geometry.shape(s.__geo_interface__) for s in reader.shapes()]
        )


def directions(coords):
    lon, lat = coords.T
    return np.column_stack(
        [np.cos(lat) * np.sin(lon), np.sin(lat), np.cos(lat) * np.cos(lon)]
    )


def angles(xyz):
    x, y, z = xyz.T
    return np.column_stack([np.arctan2(x, z), np.arctan2(y, np.hypot(x, z))])


def sample(dem, coords):
    lon, lat = np.degrees(coords).T
    return dem[
        np.clip(((90 - lat) * 60).astype(int), 0, 10799),
        ((lon + 180) * 60).astype(int) % 21600,
    ]


def high_points(dem, size):
    # Keep actual summit locations rather than raising a whole area to its peak.
    blocks = dem.reshape(10800 // size, size, 21600 // size, size)
    maxima = blocks.max(axis=(1, 3))
    rows, cols = np.where((maxima > 1800) & (maxima - blocks.min(axis=(1, 3)) > 1000))
    peaks = []
    for r, c in zip(rows, cols):
        patch = blocks[r, :, c, :]
        y, x = np.unravel_index(patch.argmax(), patch.shape)
        peaks.append([(c * size + x + 0.5) / 60 - 180, 90 - (r * size + y + 0.5) / 60])
    return np.radians(peaks)


def surface_colors(coords, height, depth, land, rng):
    lon, lat = np.degrees(coords).T

    # Stylized climate bands and dry regions, not observed land cover.
    def region(x, y, width, span):
        return np.clip(2 - ((lon - x) / width) ** 2 - ((lat - y) / span) ** 2, 0, 1)

    dry = np.maximum.reduce(
        [
            region(13, 24, 28, 9),
            region(47, 24, 12, 9),
            region(134, -25, 11, 8),
            region(19, -23, 6, 8),
            region(96, 42, 15, 5),
            region(-111, 32, 7, 5),
        ]
    )

    def mix(a, b, t):
        return a + (np.array(b) - a) * np.clip(t, 0, 1)[:, None]

    green = mix([43, 147, 107], [150, 188, 101], (np.abs(lat) - 3) / 20)
    green = mix(green, [66, 144, 111], (np.abs(lat) - 36) / 22)
    soil = mix(green, [236, 192, 118], dry)
    soil = mix(soil, [166, 133, 103], (height - 850) / 1350)
    ice = np.maximum.reduce(
        [
            (height - 4100 + 24 * np.abs(lat)) / 1650,
            (np.abs(lat) - 65) / 8,
            region(-42, 74, 14, 13),
            (-lat - 57) / 6,
        ]
    )
    soil = mix(soil, [230, 247, 255], ice)
    water = mix([25, 83, 158], [21, 144, 190], (depth + 5400) / 4900)
    water = mix(water, [54, 192, 201], (depth + 650) / 650)
    rgb = np.where(land[:, None], soil, water)
    return np.clip(rgb * rng.uniform(0.91, 1.08, (len(rgb), 1)), 0, 255).astype("u1")


RADIUS_M = 6_371_000


def wenchang():
    """Read the full-resolution patch in east/up/south coordinates."""
    with (OUT / "wenchang.bin").open("rb") as f:
        count = struct.unpack("<I", f.read(4))[0]
        vertices = np.fromfile(f, "<4f", count).astype(float)
        local = np.fromfile(f, [("tri", "<3H"), ("rgb", "3B"), ("h", "<h")])
    lon, lat = np.radians([110.95113, 19.60392])
    east = np.array([np.cos(lon), 0, -np.sin(lon)])
    up = directions(np.array([[lon, lat]]))[0]
    frame = np.array([east, up, np.cross(east, up)])
    points = (vertices[:, :3] + [0, RADIUS_M, 0]) @ frame
    return points, local["tri"].astype(int), local["h"] >= 0


def boundary(tri):
    edges = np.stack([tri, np.roll(tri, -1, axis=1)], axis=-1).reshape(-1, 2)
    _, first, n = np.unique(
        np.sort(edges, axis=1), axis=0, return_index=True, return_counts=True
    )
    assert n.max() == 2
    return edges[first[n == 1]]


def bake(dem, land, count=98000, tolerance=0.1, peak_block=60):
    rng = np.random.default_rng(42)
    # Limit the chord length so open-ocean vertices cannot cut across long coasts.
    land = land.simplify(tolerance)
    shapely.prepare(land)
    shore = shapely.get_coordinates(land.segmentize(100 / np.sqrt(count)))
    # Canonicalize duplicate polygon endpoints, including the date line and poles.
    shore[:, 0] = (shore[:, 0] + 180) % 360 - 180
    # Natural Earth closes Antarctica along the map boundary. These
    # artificial edges and the pole are inland, not zero-height coasts.
    dateline = np.isclose(shore[:, 0], -180, rtol=0, atol=1e-6)
    across = shapely.contains_xy(land, -179.99999, shore[:, 1]) & shapely.contains_xy(
        land, 179.99999, shore[:, 1]
    )
    shore = shore[~(dateline & across) & (np.abs(shore[:, 1]) < 89.999)]
    shore = np.radians(np.unique(np.round(shore, 5), axis=0))
    peaks = high_points(dem, peak_block)
    anchors = np.vstack([shore, peaks])
    # A jittered Fibonacci sphere keeps triangle sizes comparable near the poles.
    i = np.arange(count) + 0.5
    grid = directions(
        np.column_stack([i * np.pi * (3 - np.sqrt(5)), np.arcsin(1 - 2 * i / count)])
    )
    grid += rng.normal(0, 0.48 / np.sqrt(count), grid.shape)
    grid /= np.linalg.norm(grid, axis=1)[:, None]
    distance, _ = cKDTree(directions(anchors)).query(grid)
    coords = np.vstack([anchors, angles(grid[distance > 1 / np.sqrt(count)])])
    # Triangulate exactly the same angular samples as the runtime decodes.
    coords = coords.astype("<f4").astype(float)
    xyz = directions(coords)
    local, patch, patch_land = wenchang()
    radii = np.linalg.norm(local, axis=1)
    unit = local / radii[:, None]
    # The outer rim is shared by both triangulations. Keep an empty band
    # beyond it so that the spherical hull connects consecutive rim sites.
    rim = boundary(patch)[:, 0]
    axis = directions(np.radians([[110.95113, 19.60392]]))[0]
    outside = (xyz @ axis) < np.sqrt(1 - (3_390_000 / RADIUS_M) ** 2)
    merged = np.vstack([unit[rim], xyz[outside]])
    shell = ConvexHull(merged).simplices.copy()
    shell = shell[(shell >= len(rim)).any(axis=1)]
    a, b, c = merged[shell].transpose(1, 0, 2)
    inward = (np.cross(b - a, c - a) * a).sum(axis=1) < 0
    shell[inward] = shell[inward, ::-1]
    ids = np.r_[rim, np.arange(outside.sum()) + len(unit)]
    faces = np.vstack([patch, ids[shell]])
    xyz = np.vstack([unit, xyz[outside]])
    assert len(faces) == 2 * len(xyz) - 4 and not len(boundary(faces))
    centers = angles(xyz[faces].sum(axis=1))
    dry = np.r_[
        patch_land, shapely.contains_xy(land, *np.degrees(centers[len(patch) :]).T)
    ]
    heights = np.maximum(0, sample(dem, coords))
    heights[: len(shore)] = 0
    heights = np.r_[radii - RADIUS_M, heights[outside]]
    heights[faces[~dry]] = 0
    heights[: len(local)] = np.maximum(0, radii - RADIUS_M)
    colors = surface_colors(
        centers, heights[faces].mean(axis=1), sample(dem, centers), dry, rng
    )
    points = xyz * (RADIUS_M + heights[:, None])
    # Ease out of the stricter error budget within the high-resolution inset.
    distance = np.linalg.norm(points - RADIUS_M * axis, axis=1)
    local_weight = np.clip((90_000 - distance) / 70_000, 0, 1)
    ops = hierarchy(points, heights, faces, dry, local_weight)
    print(len(xyz), "vertices,", len(faces), "faces,", len(ops), "collapses")
    # Local vertices and faces are stored only in wenchang.bin. Include
    # their globe colors here so the same geometry can use both palettes.
    with (OUT / "globe.bin").open("wb") as f:
        f.write(
            struct.pack(
                "<4s4I2f",
                b"LOD1",
                len(local),
                len(patch),
                outside.sum(),
                len(ops),
                MIN_FOCAL_PX,
                MORPH,
            )
        )
        for (lon, lat), h in zip(coords[outside], heights[len(local) :]):
            f.write(struct.pack("<ffh", lon, lat, round(h)))
        f.write(np.column_stack((colors, ~dry)).astype("u1").tobytes())
        f.write(faces[len(patch) :].astype("<u4").tobytes())
        for src, dest, scale in ops:
            f.write(struct.pack("<IIf", int(src), int(dest), scale))


def bake_overview(dem):
    """One byte per 4 × 4 arc-minute cell. Zero denotes sea level."""
    mean = dem.reshape(2700, 4, 5400, 4).mean(axis=(1, 3), dtype=np.float64)
    codes = np.rint(np.sqrt(np.maximum(mean, 0) * 8)).clip(0, 255).astype("u1")
    (OUT / "overview.zlib").write_bytes(zlib.compress(codes.tobytes(), level=9))


if __name__ == "__main__":
    for name, digest in {
        "land.zip": "1926c621afd6ac67c3f36639bb1236134a48d82226dc675d3e3df53d02d2a3de",
        "lakes.zip": "f2eed3c738a93010770acb0ba44273ea6a83b053641588bc902d9d6fd1cdafcb",
        "surface.tif": "9d27d4b8ea8e76977e2988bca667d7c8fa68b927355feffcddd6b4875a7fd08e",
    }.items():
        with (DATA / name).open("rb") as source:
            if hashlib.file_digest(source, "sha256").hexdigest() != digest:
                raise ValueError(
                    f"Unexpected data version or incomplete download for {name}"
                )
    OUT.mkdir(parents=True, exist_ok=True)
    land = polygons("land").difference(polygons("lakes"))
    with rasterio.open(DATA / "surface.tif") as source:
        dem = source.read(1)
        assert dem.shape == (10800, 21600) and np.isfinite(dem).all()
        assert dem.min() > -12000 and dem.max() < 9000, (
            "Unexpected elevation or missing data"
        )
    bake_overview(dem)
    bake(dem, land)
