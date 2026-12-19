# Apsinaut

Run `cargo run` from the repository root to explore the low-poly Earth. Both
terrain meshes ship with the application. Drag with the left mouse button to
orbit, scroll to zoom between 400 and 40,000 km above sea level, and press
**R** to reset. The camera moves around an Earth-fixed globe. The lighting,
atmospheric rim and star field are illustrative.

![Earth as rendered at startup](docs/earth.png)

## Terrain sources

Both inputs use WGS 84 longitude (−180° to 180°, east positive) and latitude
(−90° to 90°, north positive). Retrieved 2026-12-19.

- NOAA National Centers for Environmental Information (2022).
  [ETOPO 2022 15 Arc-Second Global Relief Model](https://doi.org/10.25921/fd45-gt74).
  This project samples the v1 ice surface GeoTIFF distributed at 60 arc-seconds
  (21,600 × 10,800 cells, north first), in meters relative to EGM2008.
  [CC0 1.0](https://www.ncei.noaa.gov/access/metadata/landing-page/bin/iso?id=gov.noaa.ngdc.mgg.dem%3Aetopo_2022)
  permits redistribution. NOAA requests citation. Unsuitable for navigation.
- Made with Natural Earth. The 1:110 million land (4.1.0) and lakes (5.0.0)
  polygon layers supply outlines only, with no vertical datum. Versions follow
  the ZIP metadata. [Public domain](https://www.naturalearthdata.com/about/terms-of-use/),
  redistribution permitted and credit optional.

### Rebuild the meshes

The following commands use Python 3.12 and uv. The source downloads are
approximately 466 MB. The main application needs only Rust and the baked assets.

```sh
mkdir -p target/data
curl -fL https://naturalearth.s3.amazonaws.com/110m_physical/ne_110m_land.zip -o target/data/land.zip
curl -fL https://naturalearth.s3.amazonaws.com/110m_physical/ne_110m_lakes.zip -o target/data/lakes.zip
curl -fL https://www.ngdc.noaa.gov/mgg/global/relief/ETOPO2022/data/60s/60s_surface_elev_gtif/ETOPO_2022_v1_60s_N90W180_surface.tif -o target/data/surface.tif
uv run --python 3.12 --with-requirements tools/requirements.txt tools/build_earth.py
cargo test
```

The script checks input hashes and rejects missing or out-of-range samples.
It subtracts lake polygons, simplifies outlines at 0.40° or 0.15°, then adds
coastline samples and the highest cells of rugged 3° or 1° blocks to a seeded
Fibonacci sphere. A convex hull connects each globe across the date line and
poles. Triangle centers determine land or water. Vertex heights use nearest
cells rounded to meters. Shorelines, water and negative elevations are set
to zero. Water color reflects depth. Land colors, snow cover and dry regions
are procedural. Small islands and narrow straits can be lost.

The render origin is the center of a sphere of radius 6,371,000 m. The shader
exaggerates distant relief up to 20× and smoothly returns to 1× below 637.1 km.
The entire mesh switches from 20,300 to 101,218 triangles below 5,000 km and
back above 5,500 km. The change in facet size can be visible.

## Verification

Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and
`cargo test`. Tests check coordinate axes, both sides of the date line,
outward winding and paired edges on each closed globe.

Visual checks used a 1280 × 800 window, a 42° vertical field of view, north up
and the camera pointing at Earth's center. Coordinates below are longitude
and latitude in degrees.

| View | Camera location | Altitude | Observation |
| --- | --- | ---: | --- |
| Africa | 23 E, 19 N | 14,800 km | Extra coast samples corrected jagged Mediterranean and Red Sea outlines. |
| Pacific | 180 E, 17 S | 14,800 km | No visible date-line crack. |
| Arctic | 0 E, 89 N | 14,800 km | No visible polar hole. |
| Americas | 84 W, 19 N | 14,800 km | Great Lakes and Central America distinguishable. |
| Himalayan approach | 83 E, 29 N | 4,200 km | Denser facets outline the plateau and foothills. |
| Low orbit | 87 E, 28 N | 400 km | Large facets remain visible at true height scale. |

This viewer stops at low orbit. It has no touchdown camera or collision
surface, so landing alignment cannot yet be checked.
