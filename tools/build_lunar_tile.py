"""Extract the 59 m Copernicus DEM. See assets/moon/NOTICE.md for inputs."""

import hashlib
from pathlib import Path
import zlib

import numpy as np
import rasterio
from rasterio.windows import Window

SOURCE = Path("target/moon-source/SLDEM2015_512_00N_30N_315_360.JP2")
DIGEST = "631ecdf55f281b6fd8cc4c387d0c5042887cff8c59ec980e31384545b3c31ddb"
OUT = Path("assets/moon/copernicus.zlib")


def bake():
    with SOURCE.open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != DIGEST:
            raise ValueError(
                f"Unexpected SLDEM2015 version or incomplete file: {SOURCE}"
            )
    # North-first cells starting at 315 E, 30 N. Keep native half-meter codes.
    west, north = 337.875, 11.625
    window = Window(int((west - 315) * 512), int((30 - north) * 512), 2048, 2048)
    with rasterio.open(SOURCE) as src:
        assert src.shape == (15360, 23040) and src.dtypes == ("int16",)
        codes = src.read(1, window=window)
    assert codes.shape == (2048, 2048) and codes.min() > -32768
    # Differences improve zlib compression, with each row self-contained.
    delta = np.diff(codes, axis=1, prepend=np.int16(0)).astype("<i2")
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_bytes(zlib.compress(delta.tobytes(), level=9))
    print(f"{OUT}: {codes.min() / 2} to {codes.max() / 2} m")


if __name__ == "__main__":
    bake()
