"""Bake NASA SVS Deep Star Maps 2020. See assets/sky/NOTICE.md."""

# /// script
# requires-python = ">=3.12"
# dependencies = ["numpy==2.5.5", "OpenEXR==3.5.5", "pillow==13.0.0"]
# ///

from hashlib import sha256
from pathlib import Path
from urllib.request import urlretrieve

import numpy as np

ROOT = Path(__file__).resolve().parents[1]
URL = "https://assets.science.nasa.gov/content/dam/science/cds/svs/a000000/a004800/a004851/"


def read(name, digest):
    import OpenEXR

    path = ROOT / "target" / "starmap" / f"{name}_2020_4k.exr"
    path.parent.mkdir(parents=True, exist_ok=True)
    if not path.exists():
        urlretrieve(URL + path.name, path)
    if sha256(path.read_bytes()).hexdigest() != digest:
        raise ValueError(f"Unexpected input: {path}")
    return OpenEXR.File(str(path)).channels()["RGB"].pixels.astype(np.float32)


def save_galaxy(rgb):
    from PIL import Image

    # A single color at either pole, independent of right ascension.
    for row in (rgb[0], rgb[-1]):
        row[:] = row.mean(axis=0)
    rgb = rgb.clip(0, 1)
    srgb = np.where(rgb <= 0.0031308, 12.92 * rgb, 1.055 * rgb ** (1 / 2.4) - 0.055)
    path = ROOT / "assets" / "sky" / "milkyway.png"
    path.parent.mkdir(parents=True, exist_ok=True)
    Image.fromarray(np.rint(srgb * 255).astype(np.uint8)).save(path)


def star_points(rgb):
    """Recover point sources from the display map, including flat-topped peaks."""
    peak = rgb.max(axis=2)
    height, width = peak.shape
    neighbors = [(dy, dx) for dy in (-1, 0, 1) for dx in (-1, 0, 1) if dy or dx]
    maxima = peak > 0.025
    for dy, dx in neighbors:
        other = np.roll(peak, (dy, dx), axis=(0, 1))
        if dy:
            other[0 if dy > 0 else -1] = 0
        maxima &= peak >= other

    # One point per connected peak. Keep x unwrapped while averaging across
    # the RA seam. Polar plateaus can span hundreds of longitude samples.
    points = []
    for y, x in zip(*np.nonzero(maxima)):
        if not maxima[y, x]:
            continue
        maxima[y, x] = False
        group = [(int(y), int(x))]
        for row, col in group:
            for dy, dx in neighbors:
                i, j = row + dy, (col + dx) % width
                if 0 <= i < height and maxima[i, j]:
                    maxima[i, j] = False
                    group.append((i, col + dx))
        cy, cx = map(sum, zip(*group))
        points.append((cy / len(group), cx / len(group), len(group), y, x))

    if not points:
        return np.empty((0, 8), dtype=np.uint8)
    y, x, area, rows, cols = np.array(points).T
    # Refine isolated peaks with the first moment of their 3x3 neighborhood.
    i, j = rows.astype(int), cols.astype(int)
    total = peak[i, j].copy()
    mx, my = np.zeros_like(total), np.zeros_like(total)
    for dy, dx in neighbors:
        weight = peak[(i + dy).clip(0, height - 1), (j + dx) % width] * (area == 1)
        total += weight
        mx += weight * dx
        my += weight * dy
    x += mx / total
    y += my / total
    u, v = ((x + 0.5) / width) % 1, (y + 0.5) / height
    color = rgb[i, j] * (1 - 0.025 / peak[i, j])[:, None]
    # Correct projected area for longitude convergence before sizing halos.
    halo = np.clip((area * np.sin(np.pi * v) - 1) / 10, 0, 1)
    uv = np.rint(np.column_stack((u, v)) * 65535).astype("<u2")
    rgba = np.rint(np.column_stack((np.sqrt(color), halo)) * 255).astype(np.uint8)
    return np.column_stack((uv.view(np.uint8), rgba))


def main():
    galaxy = read(
        "milkyway", "2eb802d6e68d170b410f766c7fec07f7518619f6b6708fdc81e9302d93e74fdb"
    )
    # Average faint sources in linear light, retaining the dark dust lanes.
    galaxy = galaxy.reshape(1024, 2, 2048, 2, 3).mean(axis=(1, 3))
    save_galaxy(galaxy * 0.24)

    stars = read(
        "hiptyc", "3de43bdd83e26662ee29d82bdc97a19cd343879f1bd1b36cae7351ad75e2cd5d"
    )
    star_points(stars).tofile(ROOT / "assets" / "sky" / "stars.bin")


if __name__ == "__main__":
    main()
