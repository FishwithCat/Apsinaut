"""Bake NASA SVS Deep Star Maps 2020. See assets/sky/NOTICE.md."""

# /// script
# requires-python = ">=3.12"
# dependencies = ["numpy==2.5.5", "OpenEXR==3.5.5", "pillow==13.0.0"]
# ///

from hashlib import sha256
from pathlib import Path
from urllib.request import urlretrieve

import numpy as np
import OpenEXR
from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
URL = "https://assets.science.nasa.gov/content/dam/science/cds/svs/a000000/a004800/a004851/"


def read(name, digest):
    path = ROOT / "target" / "starmap" / f"{name}_2020_4k.exr"
    path.parent.mkdir(parents=True, exist_ok=True)
    if not path.exists():
        urlretrieve(URL + path.name, path)
    if sha256(path.read_bytes()).hexdigest() != digest:
        raise ValueError(f"Unexpected input: {path}")
    return OpenEXR.File(str(path)).channels()["RGB"].pixels.astype(np.float32)


def save(name, rgb):
    # A single color at either pole, independent of right ascension.
    for row in (rgb[0], rgb[-1]):
        row[:] = row.mean(axis=0)
    rgb = rgb.clip(0, 1)
    srgb = np.where(rgb <= 0.0031308, 12.92 * rgb, 1.055 * rgb ** (1 / 2.4) - 0.055)
    path = ROOT / "assets" / "sky" / f"{name}.png"
    path.parent.mkdir(parents=True, exist_ok=True)
    Image.fromarray(np.rint(srgb * 255).astype(np.uint8)).save(path)


def main():
    galaxy = read(
        "milkyway", "2eb802d6e68d170b410f766c7fec07f7518619f6b6708fdc81e9302d93e74fdb"
    )
    # Average faint sources in linear light, retaining the dark dust lanes.
    galaxy = galaxy.reshape(1024, 2, 2048, 2, 3).mean(axis=(1, 3))
    save("milkyway", galaxy * 0.24)

    stars = read(
        "hiptyc", "3de43bdd83e26662ee29d82bdc97a19cd343879f1bd1b36cae7351ad75e2cd5d"
    )
    # Suppress the faintest wings and sources, preserving stellar colors.
    peak = stars.max(axis=2, keepdims=True)
    save("stars", stars * (1 - 0.025 / np.maximum(peak, 0.025)))


if __name__ == "__main__":
    main()
