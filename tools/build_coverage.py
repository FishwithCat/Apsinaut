"""Bake a one-byte availability mask per 1° Copernicus cell, south first."""

import hashlib
from pathlib import Path
import re
from urllib.request import urlopen

SOURCES = {
    30: "10604e3052c98a09e9216f1a8f0a555a04148419757575f783d4937fd44316dc",
    90: "e5a5efe088e70506bc1007d22006bdcb09b0ec03177b62f9652363c13f49ed97",
}


def bake():
    cells = bytearray(360 * 180)
    for bit, (spacing, digest) in enumerate(SOURCES.items()):
        url = f"https://copernicus-dem-{spacing}m.s3.amazonaws.com/tileList.txt"
        with urlopen(url, timeout=30) as response:
            data = response.read()
        if hashlib.sha256(data).hexdigest() != digest:
            raise ValueError(f"Review the updated index at {url} before rebuilding")
        for line in data.decode("ascii").splitlines():
            match = re.fullmatch(
                r"Copernicus_DSM_COG_\d+_([NS])(\d+)_00_([EW])(\d+)_00_DEM", line
            )
            ns, lat, ew, lon = match.groups()
            y = int(lat) * (1 if ns == "N" else -1)
            x = int(lon) * (1 if ew == "E" else -1)
            cells[(y + 90) * 360 + x + 180] |= 1 << bit
    Path("assets/earth/coverage.bin").write_bytes(cells)


if __name__ == "__main__":
    bake()
