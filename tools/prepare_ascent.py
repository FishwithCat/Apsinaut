"""Build the isolated offline GPU test cache from pinned AWS GLO-30 inputs."""

from pathlib import Path
from urllib.request import urlretrieve
import hashlib
import os

DATA = Path("target/data")
CACHE = Path("target/acceptance-dem")
ROOT = "https://copernicus-dem-30m.s3.amazonaws.com"
# Header, coarsest overview and native block by byte offset and length.
TILES = {
    110: (
        "e3a762092b38ac73b13ba917e9251609325479f54aad5e0c5ef2fb26743e328f",
        [(0, 16384), (1260, 522903), (29327841, 745124)],
    ),
    111: (
        "b1cd1b98e56aabf793d519987ca8610a73201fa33dc9f525fffb2c4578c1f2a7",
        [(0, 16384), (1260, 6890), (84655, 73333)],
    ),
}


def prepare():
    DATA.mkdir(parents=True, exist_ok=True)
    for west, (digest, ranges) in TILES.items():
        name = f"Copernicus_DSM_COG_10_N19_00_E{west}_00_DEM"
        path = DATA / f"{name}.tif"
        if not path.exists():
            if "APSINAUT_OFFLINE" in os.environ:
                raise FileNotFoundError(f"Missing offline test raster {path}")
            part = path.with_suffix(".part")
            urlretrieve(f"{ROOT}/{name}/{name}.tif", part)
            if hashlib.sha256(part.read_bytes()).hexdigest() != digest:
                raise ValueError(f"Unexpected Copernicus download {name}")
            part.replace(path)
        raw = path.read_bytes()
        if hashlib.sha256(raw).hexdigest() != digest:
            raise ValueError(f"Unexpected Copernicus input {path}")
        directory = CACHE / name
        directory.mkdir(parents=True, exist_ok=True)
        for start, length in ranges:
            (directory / f"{start}-{length}").write_bytes(raw[start : start + length])


if __name__ == "__main__":
    prepare()
