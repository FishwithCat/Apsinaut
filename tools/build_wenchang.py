"""Bake the Wenchang coast and spherical backdrop. See README.md for sources."""

import argparse
import hashlib
import struct
from urllib.request import urlretrieve

import numpy as np
import rasterio
from scipy.ndimage import (
    distance_transform_edt,
    gaussian_filter,
    map_coordinates,
    label,
)
from scipy.spatial import Delaunay, cKDTree

from build_earth import DATA, OUT
from terrain_simplify import improve_quads, simplify

R = 6_371_000
LON, LAT = np.radians([110.95113, 19.60392])
DEM = "Copernicus_DSM_COG_10_N19_00_E{}_00_DEM"
COVER = "ESA_WorldCover_10m_2021_v200_N18E{}_Map"
HASHES = {
    DEM.format(110): "e3a762092b38ac73b13ba917e9251609325479f54aad5e0c5ef2fb26743e328f",
    DEM.format(111): "b1cd1b98e56aabf793d519987ca8610a73201fa33dc9f525fffb2c4578c1f2a7",
    COVER.format(
        108
    ): "6fceb7876a47898297c9ddc7be7957bfc16382fe85489344addacac5b1b723fb",
    COVER.format(
        111
    ): "7530f38c58ce90ac6efde05c9b15dc3fe1fef2115f4333d24ab32599c550f77f",
    "surface": "9d27d4b8ea8e76977e2988bca667d7c8fa68b927355feffcddd6b4875a7fd08e",
}


def verify_inputs(download):
    for name, digest in HASHES.items():
        path = DATA / (name + ".tif")
        if download and not path.exists() and name != "surface":
            root = (
                f"https://copernicus-dem-30m.s3.amazonaws.com/{name}"
                if name.startswith("Copernicus")
                else "https://esa-worldcover.s3.eu-central-1.amazonaws.com/v200/2021/map"
            )
            urlretrieve(f"{root}/{path.name}", path)
        with path.open("rb") as f:
            if hashlib.file_digest(f, "sha256").hexdigest() != digest:
                raise ValueError(f"Unexpected version or incomplete download of {path}")


def smooth(a, b, value):
    t = np.clip((value - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


def grid(rng):
    # Ease out of a broad, nearly uniform local mesh. Never pin a fan to the camera.
    rings = []
    radius = 20.0
    while radius < 3_300_000:
        scale = 36 - 20 * smooth(6000, 45000, radius)
        step = min(np.hypot(24, radius / scale), 64000)
        count = round(2 * np.pi * radius / step)
        angle = (np.arange(count) + rng.random()) * (2 * np.pi / count)
        ring = np.column_stack([np.cos(angle), np.sin(angle)]) * radius
        rings.append(ring + rng.uniform(-0.32, 0.32, ring.shape) * step)
        radius += step
    return np.vstack(rings)


def lonlat(xy):
    east, north = xy.T / R
    up = np.sqrt(1 - east**2 - north**2)
    lat = np.arcsin(north * np.cos(LAT) + up * np.sin(LAT))
    lon = LON + np.arctan2(east, up * np.cos(LAT) - north * np.sin(LAT))
    return np.degrees(lon), np.degrees(lat)


def mosaic(pattern, tiles, half):
    # Stitch the two tiles across 111 E before filtering. The crop is centered
    # on the tile edge in longitude, and the camera start in latitude.
    parts = []
    for i, tile in enumerate(tiles):
        with rasterio.open(DATA / (pattern.format(tile) + ".tif")) as src:
            row, _ = src.index(111, np.degrees(LAT))
            window = rasterio.windows.Window(
                0 if i else src.width - half, row - half, half, 2 * half
            )
            if not i:
                inverse = ~src.window_transform(window)
            data = src.read(1, window=window, masked=True)
            assert not np.any(data.mask) and np.isfinite(data).all()
            parts.append(data.data)
    return np.hstack(parts), inverse


class Coast:
    def __init__(self):
        self.dem, self.dem_pixels = mosaic(DEM, [110, 111], 1050)
        cover, self.pixels = mosaic(COVER, [108, 111], 2450)
        # WorldCover class 80 is permanent water. A single signed field
        # traces bays and islands. Exclude isolated ponds from the marine mask.
        sea = gaussian_filter((cover == 80).astype("f"), 0.8) > 0.5
        assert sea[-1, -1]
        components, _ = label(sea)
        sea = components == components[-1, -1]
        assert not sea[0, 0]
        del components
        spacing = R * np.radians(1 / 12000) * np.array([1, np.cos(LAT)])
        self.distance = distance_transform_edt(~sea, sampling=spacing).astype("f")
        self.distance -= distance_transform_edt(sea, sampling=spacing).astype("f")
        self.distance = gaussian_filter(self.distance, 0.75)
        self.forest = gaussian_filter(np.isin(cover, [10, 95]).astype("f"), 3)

    def sample(self, xy, layer):
        lon, lat = lonlat(xy)
        transform = self.dem_pixels if layer is self.dem else self.pixels
        x, y = transform * (lon, lat)
        value = map_coordinates(layer, [y - 0.5, x - 0.5], order=1, cval=np.nan)
        assert np.isfinite(value).all()
        return value.astype(float)

    def refine(self, xy, rng):
        # Only supplement the shore. Keep the same inland spacing throughout
        # the view and taper the extra samples by distance from the start.
        x, y = np.mgrid[-4200:4200:12, -4200:4200:12]
        candidates = np.column_stack([x.ravel(), y.ravel()]) + rng.uniform(
            -3, 3, (x.size, 2)
        )
        radius = np.linalg.norm(candidates, axis=1)
        d = np.abs(self.sample(candidates, self.distance))
        weight = (1 - smooth(12, 40, d)) * (1 - smooth(750, 4200, radius))
        extra = candidates[rng.random(len(d)) < weight]
        return np.vstack([xy, extra[cKDTree(xy).query(extra)[0] > 7]])


def sample_terrain(xy, coast):
    lon, lat = lonlat(xy)
    with rasterio.open(DATA / "surface.tif") as src:
        h = map_coordinates(
            src.read(1),
            [(90 - lat) * 60 - 0.5, (180 + lon) * 60 - 0.5],
            order=1,
            cval=np.nan,
        ).astype(float)
    assert np.isfinite(h).all() and h.min() > -12000 and h.max() < 9000
    radius = np.linalg.norm(xy, axis=1)
    local = radius < 15000
    points = xy[local]
    d = coast.sample(points, coast.distance)
    measured = coast.sample(points, coast.dem)
    # The DSM sometimes reports zero over the dry part of a beach.
    # Estimate only this narrow slope and bring it to sea level at the mask.
    land = np.maximum(measured * smooth(0, 32, d), np.clip(d * 0.065, 0, 2.4))
    water = np.minimum(h[local], -1.0) * smooth(0, -600, d)
    weight = 1 - smooth(9000, 15000, radius[local])
    h[local] += weight * (np.where(d > 0, land, water) - h[local])
    field = np.clip(h, -20, 20) * 10
    field[local] += weight * (np.clip(d, -1500, 200) - field[local])
    # In the transition belt the blended coast field decides which side
    # of sea level each sample belongs to.
    h = np.where(field > 0, np.maximum(h, 0), np.minimum(h, 0))
    return h, field


def split_coast(xy, h, field, faces):
    # Split mixed triangles once. Share indices, including on narrow spits.
    points = list(xy)
    edges = {}
    triangles = []
    quads = []
    for face in faces.tolist():
        dry = [field[i] > 0 for i in face]
        if all(dry) or not any(dry):
            triangles.append(face)
            continue
        land, sea = [], []
        for i, j in zip(face, face[1:] + face[:1]):
            (land if field[i] > 0 else sea).append(i)
            if (field[i] > 0) != (field[j] > 0):
                key = tuple(sorted((i, j)))
                if key not in edges:
                    edges[key] = len(points)
                    # Keep intersections distinct after rounding to f32.
                    t = np.clip(field[i] / (field[i] - field[j]), 0.001, 0.999)
                    points.append(xy[i] + (xy[j] - xy[i]) * t)
                land.append(edges[key])
                sea.append(edges[key])
        for poly in (land, sea):
            triangles.append(poly[:3])
            if len(poly) == 4:
                quads.append(len(triangles) - 1)
                triangles.append([poly[0], poly[2], poly[3]])
    points = np.array(points)
    triangles = np.array(triangles)
    improve_quads(points, triangles, np.asarray(quads, dtype=int))
    return (
        points,
        np.pad(h, (0, len(edges))),
        np.pad(field, (0, len(edges))),
        triangles,
    )


def regional_heights(xy, faces, centers, z, wet):
    """Group fine facets for distant shading, keeping land and sea separate."""
    # A second, fixed triangulation approximates the spacing at a range
    # of 60 km. Use projected area so beach refinement cannot bias the mean.
    step = 1800
    grid = np.mgrid[-20:21, -20:21].reshape(2, -1).T
    jitter = np.random.default_rng(102).uniform(-0.33, 0.33, grid.shape)
    parents = Delaunay((grid + jitter) * step)
    radius = np.linalg.norm(centers, axis=1)
    near = radius < 30000
    group = parents.find_simplex(centers[near])
    assert np.all(group >= 0)
    group = group * 2 + wet[near]
    a, b, c = xy[faces[near]].transpose(1, 0, 2)
    weights = np.linalg.det(np.stack([b - a, c - a], axis=1))
    total = np.bincount(group, weights=weights)[group]
    mean = np.bincount(group, weights=weights * z[near])[group] / total
    result = z.copy()
    result[near] += (mean - z[near]) * (1 - smooth(12000, 30000, radius[near]))
    return result


def colors(xy, h, field, faces, coast):
    centers = xy[faces].mean(axis=1)
    z = h[faces].mean(axis=1)
    d = field[faces].mean(axis=1)
    radius = np.linalg.norm(centers, axis=1)
    local = radius < 15000
    forest = np.zeros(len(z))
    forest[local] = coast.sample(centers[local], coast.forest)

    def mix(a, b, t):
        return a + (np.array(b) - a) * np.clip(t, 0, 1)[:, None]

    land = mix([130, 180, 101], [43, 125, 88], z / 90)
    land = mix(land, [128, 159, 119], (z - 250) / 1200)
    nearby = mix([149, 184, 91], [48, 131, 78], forest)
    land = mix(land, nearby, 1 - smooth(6500, 15000, radius))
    regional = regional_heights(xy, faces, centers, z, d <= 0)
    # Nearby water is shaded from shore distance in the fragment shader.
    # Keep the regional depth palette for the view from above.
    z = regional
    water = mix([46, 200, 190], [18, 121, 173], -z / 70)
    water = mix(water, [17, 61, 127], (-z - 80) / 1100)
    rgb = np.where((d > 0)[:, None], land, water)
    return rgb.astype("u1"), np.where(d <= 0, -1, np.rint(regional)).astype("<i2")


def bake():
    rng = np.random.default_rng(101)
    coast = Coast()
    xy = coast.refine(grid(rng), rng)
    h, field = sample_terrain(xy, coast)
    xy, h, field, faces = split_coast(*simplify(xy, h, field, R))
    east, north = xy.T
    up = np.sqrt((R + np.maximum(0, h)) ** 2 - east**2 - north**2) - R
    xyz = np.column_stack([east, up, -north]).astype("<f4")
    print(len(xyz), "vertices,", len(faces), "faces")
    assert len(xyz) < 65536
    a, b, c = xyz[faces].astype(float).transpose(1, 0, 2)
    assert np.all(np.cross(b - a, c - a)[:, 1] > 0), (
        "Degenerate triangle at GPU precision"
    )
    OUT.mkdir(parents=True, exist_ok=True)
    with (OUT / "wenchang.bin").open("wb") as f:
        f.write(struct.pack("<I", len(xyz)))
        f.write(np.column_stack([xyz, field]).astype("<f4").tobytes())
        rgb, elevation = colors(xy, h, field, faces, coast)
        for tri, color, height in zip(faces, rgb, elevation):
            f.write(struct.pack("<HHHBBBh", *tri, *color, height))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--download", action="store_true", help="Download missing local inputs"
    )
    verify_inputs(parser.parse_args().download)
    bake()
