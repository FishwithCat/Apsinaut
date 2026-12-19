"""Bake the NASA CGI Moon Kit (2019) inputs listed in assets/moon/NOTICE.md."""

import hashlib
from pathlib import Path
import zlib

import numpy as np
import rasterio
from scipy.spatial import cKDTree

from build_lod import angles, directions, triangulate, write_globe

DATA = Path("target/moon-source")
OUT = Path("assets/moon")


def read(name, digest):
    path = DATA / name
    with path.open("rb") as source:
        if hashlib.file_digest(source, "sha256").hexdigest() != digest:
            raise ValueError(
                f"Unexpected data version or incomplete download for {name}"
            )
    with rasterio.open(path) as source:
        return source.read().transpose(1, 2, 0)


def sample(data, coords):
    lon, lat = np.degrees(coords).T
    h, w = data.shape[:2]
    return data[
        np.clip(((90 - lat) * h / 180).astype(int), 0, h - 1),
        ((lon + 180) * w / 360).astype(int) % w,
    ]


def anchors(dem):
    # Preserve both rim and floor samples in rugged 1.5 degree cells.
    blocks = dem.reshape(120, 24, 240, 24).transpose(0, 2, 1, 3).reshape(120, 240, -1)
    y, x = np.where(np.ptp(blocks, axis=2) > 1300)
    values = blocks[y, x]
    features = []
    for ids in (values.argmin(axis=1), values.argmax(axis=1)):
        lon = (x * 24 + ids % 24 + 0.5) / 16 - 180
        lat = 90 - (y * 24 + ids // 24 + 0.5) / 16
        features.append(np.radians(np.column_stack([lon, lat])))
    coords = np.vstack(features)
    pairs = cKDTree(directions(coords)).query_pairs(0.002, output_type="ndarray")
    return np.delete(coords, np.unique(pairs[:, 1]), axis=0)


def bake(dem, rgb, count=95000):
    fixed = anchors(dem)
    i = np.arange(count) + 0.5
    grid = directions(
        np.column_stack([i * np.pi * (3 - np.sqrt(5)), np.arcsin(1 - 2 * i / count)])
    )
    grid += np.random.default_rng(42).normal(0, 0.38 / np.sqrt(count), grid.shape)
    grid /= np.linalg.norm(grid, axis=1)[:, None]
    distance, _ = cKDTree(directions(fixed)).query(grid)
    coords = np.vstack([fixed, angles(grid[distance > 0.004])])
    coords, xyz, faces, centers = triangulate(coords)
    heights = np.rint(sample(dem, coords))
    colors = sample(rgb, centers)
    write_globe(
        OUT / "globe.bin",
        1737400,
        coords,
        xyz,
        faces,
        heights,
        colors,
        np.ones(len(faces), dtype=bool),
        # Retain small dark maria and crater rings in a whole-globe view.
        min_focal_px=2400.0,
    )
    # Cell-centered 8 pixels/degree, signed relief in 4 m increments.
    coarse = dem.reshape(1440, 2, 2880, 2).mean(axis=(1, 3))
    codes = np.rint(coarse / 4).astype("<i2")
    (OUT / "relief.zlib").write_bytes(zlib.compress(codes.tobytes(), level=9))


if __name__ == "__main__":
    dem = (
        read(
            "ldem_16_uint.tif",
            "45a2b32d56e81ed30db07fead8abc842b249b6511219d9ca2c53f81bc2dc5d62",
        )[:, :, 0]
        * 0.5
        - 10000
    )
    rgb = read(
        "lroc_color_poles_2k.tif",
        "13b797422e8c4b8607ff2b2623ac3a046a6da0132d567c2d272d92fad7052c4a",
    )
    assert dem.shape == (2880, 5760) and -10000 < dem.min() < 0 < dem.max() < 11000
    assert rgb.shape == (1024, 2048, 3)
    OUT.mkdir(parents=True, exist_ok=True)
    bake(dem, rgb)
