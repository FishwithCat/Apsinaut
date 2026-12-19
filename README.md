# Apsinaut

Run `cargo run` from the repository root to explore the low-poly Earth. The
base mesh ships with the application. In globe mode, drag with the left
mouse button to orbit and scroll to zoom from 40,000 km down to eye height.
Right-click to land or press **G** to descend at the current subpoint.
Press **R** to reset. The view tilts toward the horizon below 300 km.
Every location uses the same terrain, water and atmospheric rendering.
Camera tracks are available only through [acceptance captures](#wenchang-ascent).

![Earth as rendered at startup](docs/earth.png)

## Sun and simulation time

Interactive sessions start at **2026-03-20 07:00 UTC**, at 1×. The window
title shows the current lighting mode, UTC date, time and rate. Move the
camera freely or switch views without changing the position of the Sun.

| Key | Action |
| --- | --- |
| **P** | Pause or resume simulation time. The title shows 0× while paused. |
| **−** / **=** | Decrease or increase the rate through 1×, 10×, 60×, 600× and 3600×. |
| **[** / **]** | Jump back or forward one hour, including while paused. |
| **L** | Toggle natural sunlight and studio lighting while keeping the clock running at its selected rate. |

Use `--utc` to select an instant and `--paused` to hold the Sun there.
At 60×, one simulated minute passes per second. The camera, terrain loading
and waves retain their own timing, so you can look around a frozen sunset.

```sh
cargo run -- --utc 2026-03-19T22:47:00Z --paused
cargo run -- --land -43.164 -22.957 --utc 2026-03-20T10:47:00Z
cargo run -- --studio
```

The [clock and solar model](src/celestial.rs) accept RFC 3339 timestamps
with an explicit offset. The clock stores f64 seconds since 2000-01-01
12:00 UTC and advances in Bevy's fixed schedule. Rendering interpolates
the previous and current timestamps before evaluating the Sun analytically.
Rate changes affect elapsed simulated time. There is no orbit integrator yet.

The model uses the [US Naval Observatory's approximate solar coordinates](https://aa.usno.navy.mil/faq/sun_approx)
and equation of time. UTC approximates UT1 with 86,400 seconds per day.
It omits leap seconds, atmospheric refraction and solar parallax. The
seasonal declination changes which polar regions receive sunlight.
The [lighting plugin](src/lighting.rs) sends one Earth-fixed unit vector and
the lighting mode to a shared 16-byte buffer for terrain, water and sky.
The clock can change without moving the render origin or rebuilding terrain.

### Reproducing daylight checks

```sh
cargo run -- --capture-daylight
cargo test --test daylight -- --ignored --nocapture
```

Both commands write 20 frames to `target/daylight` with the shared terrain renderer,
a 1280 × 800 target, 42° vertical field of view and waves held at zero.
Each view samples March 19 at 22:47 and March 20 at 04:47, 10:47 and
16:47 UTC in 2026. The names dawn, noon, dusk and night refer to Wenchang.
The four timestamps are fixed for this check. Other captures default to
studio mode for the reference images. Pass `--utc` to freeze
natural lighting at a chosen instant throughout a capture.

| View | Camera and observations |
| --- | --- |
| Globe | 23° E, 19° N at 14,800 km. The terminator crosses Africa while the camera stays fixed. |
| Orbit | 110.95113° E, 19.60392° N at 400 km. The illuminated sides of Hainan ridges reverse between dawn and dusk. |
| Approach | Same site at 2 km. The bay and shoreline dim together at dusk. |
| Landed | Same site at 1.8 m, bearing 90°, pitch −2°. The solar disk and warm water reflection appear at dawn. Sunset is behind the camera. |
| Ascent | First acceptance pose at 8 m. The shore brightens at dawn and the sky shows stars at night. |

The test compares broad brightness ranges across times. In `globe-dusk`
it also checks the Atlantic west of Africa, where gray haze used to
outline the ocean triangles. It does not validate absolute luminance.
Single scattering leaves a dark band near
the antisolar horizon at dusk, and the star fields are illustrative.
See the [terrain credits](assets/earth/NOTICE.md) for rendered views.

## Landing anywhere on Earth

Right-click the globe to select a point on the visible sea-level sphere or
press **G** to descend at the current subpoint. Both start a vertical
approach from 400 km at the selected longitude and latitude. Enter exact
coordinates in degrees with longitude first, east and north positive.

```sh
cargo run -- --land -43.164 -22.957
cargo run -- --land 86.925 27.9881
```

The descent lasts 16 seconds plus any wait for data. It holds at 400 km
while loading the destination. The title shows signed coordinates, data
source and, below 20 km, the observer's foot clearance above ground (AGL)
and the mesh elevation. Drag, scroll or press **Esc** to interrupt. Use the
arrow keys to look around from a fixed point. A steep slope may fill the
initial view. **R** returns to the globe.

The observer's feet touch the visible terrain when the eye is 1.8 m above
the mesh along the local radius. The view uses a ray intersection with the
final, displaced triangles before camera-relative positions are rounded to
f32. This is a camera demonstration. It does not model a vehicle, a safe
landing zone, orbital decay or atmospheric flight.

### Streaming elevation

[Copernicus DEM on AWS](https://registry.opendata.aws/copernicus-dem/)
provides the 2021 release of GLO-30 Public and GLO-90 as
[cloud-optimized GeoTIFFs](https://copernicus-dem-30m.s3.amazonaws.com/readme.html).
They measure the surface, including some buildings and vegetation, in
meters above EGM2008. We add those heights to the spherical Earth radius.
The 1° tiles use WGS 84 longitude and latitude, north first, with 1 and 3
arc-second latitude spacing respectively (nominally 30 and 90 m).
Longitude spacing increases toward the poles. The AWS files omit the east
and south duplicate posts. The sampler reads the actual raster dimensions
and interpolates across shared borders including the date line. The
[credits and licence notices](assets/earth/NOTICE.md) apply to renderings.

Only the coverage index ships for the Copernicus streaming layer. Run
`python3 tools/build_coverage.py` from the repository root to regenerate
`assets/earth/coverage.bin` from the [30 m list](https://copernicus-dem-30m.s3.amazonaws.com/tileList.txt)
and [90 m list](https://copernicus-dem-90m.s3.amazonaws.com/tileList.txt).
The script verifies SHA-256 hashes before writing. Rows start at 90° S and
columns at 180° W. Bits 0 and 1 mark GLO-30 and GLO-90 availability.
The pinned lists contain 26,450 cells with both resolutions and 25 more
with GLO-90 alone.

- In free navigation, streaming starts below 650 km after the camera
  settles. A worker loads up to 12 neighboring cells, three at a time.
  HTTP range requests fetch the TIFF directory, the coarsest averaged
  overview and the compressed blocks near the target. A region has a
  25-second network budget. An obsolete result cannot replace a distant site.
- Set `APSINAUT_DEM_CACHE` to change the cache directory from `target/dem`.
  Compressed ranges persist until removed. Set `APSINAUT_OFFLINE=1` to use
  only locally cached ranges. The title identifies missing terrain as
  `ETOPO fallback`. Unlisted ocean cells use zero elevation. Near the
  South Pole some unsampled sectors use interpolation along parallels.
- GLO-30 takes priority. Missing or unreadable tiles fall back to GLO-90,
  then to the packaged ETOPO overview. The sampler rejects non-finite heights and
  values outside −500 to 9,000 m. Invalid native samples use the overview
  when available. A near-zero height proxy for water can misclassify
  low land. Land colors and snow lines are illustrative.
- A shared edge midpoint refines both adjacent faces. The new point starts
  on the displaced edge and moves toward the measured radius. Refinement
  targets a minimum edge-length threshold of 46 m, increasing with camera
  height and distance from the selected point. The native-to-overview
  blend spans 4–7.5 km. Each Copernicus region fades into ETOPO across
  its outer half, up to a radius of 132 km. The radius shrinks at high
  latitudes to bound the number of tile reads. New regions fade in over
  0.85 seconds. The wider ETOPO surface fades into the base mesh between
  300 and 600 km from the selected point. The entire layer fades in as
  the camera descends from 650 to 400 km. These rules apply everywhere,
  including along test trajectories.

### Reproducing landing checks

```sh
# Real-data checks, online on the first run or with a populated cache
cargo test --bin apsinaut copernicus_landings -- --ignored --nocapture
# Seven frames in target/landing at 400, 40, 10 and 2 km, then 500, 30 and 1.8 m
cargo run -- --capture-landing -43.164 -22.957
# 960 raw RGBA frames, 1280 × 800, 42° vertical field of view, 60 fps
cargo run -- --capture-landing-video -43.164 -22.957
ffmpeg -f rawvideo -pix_fmt rgba -s:v 1280x800 -r 60 -i target/landing/landing.rgba \
  -vf 'scale=in_range=full:out_range=tv:out_color_matrix=bt709,format=yuv420p' \
  -colorspace bt709 -color_primaries bt709 -color_trc bt709 -c:v libx264 -crf 14 \
  -movflags +faststart -metadata comment="$(cat assets/earth/NOTICE.md)" target/landing/landing.mp4
```

Captures wait for the terrain request before the first frame. Check the
reported source. To inspect only the base mesh on
the same trajectory, set `APSINAUT_BASE_GLOBE=1` before running a capture.
This bypasses both the intermediate overview and streaming.
The camera tilts from nadir to 8° below the horizon, ending at bearing 46°.

| Longitude, latitude | Source | Raster / mesh, m | Approach and touchdown |
| --- | --- | ---: | --- |
| −43.164, −22.957 | GLO-30 | 43.92 / 43.86 | Guanabara Bay opens into separate headlands. Water classification blends with the geometry. |
| 86.925, 27.9881 | GLO-30 | 8720.44 / 8716.80 | Snow ridges are visible on approach. The final view faces a steep slope. |
| 46.36, 39.8 | GLO-90 | 1704.89 / 1708.10 | The valley remains visible at eye height in a cell without public GLO-30. |
| 180, 66 | GLO-30 | 150.72 / 150.65 | The date line and a latitude tile boundary meet without an open edge. |
| 0, −90 | GLO-30 | 2835.76 / 2833.74 | Interpolating between loaded meridians removed a false ice wall. Some facets remain apparent. |
| 0, 90 | Sea level | 0 / ≈0 | The horizon is continuous. Sea ice is not modeled. |

The comparison uses a point sample and an independently intersected mesh.
The difference depends on local relief and simplification. The 1 mm
clearance tolerance checks alignment with the rendered mesh only.

## Wenchang ascent

This 18-second trajectory is a GPU acceptance case. It supplies ordinary
Earth-fixed camera poses to the same renderer, streaming code and ground
queries as interactive navigation. No gameplay key starts the trajectory
or jumps to this site. Fixed samples cover 8 m, 2 km, the 9–11 s turn,
40 km, the climb at 14 s and 400 km. The camera starts at 110.95113° E,
19.60392° N, with bearing 46° and pitch −4°.

The ascent and daylight tests run [a fixture builder](tools/prepare_ascent.py)
with Python 3. It downloads two pinned AWS 2021 Copernicus GLO-30 tiles
([N19E110](https://copernicus-dem-30m.s3.amazonaws.com/Copernicus_DSM_COG_10_N19_00_E110_00_DEM/Copernicus_DSM_COG_10_N19_00_E110_00_DEM.tif)
and [N19E111](https://copernicus-dem-30m.s3.amazonaws.com/Copernicus_DSM_COG_10_N19_00_E111_00_DEM/Copernicus_DSM_COG_10_N19_00_E111_00_DEM.tif),
about 39 MiB total) when absent from `target/data`. The [streaming data
conventions](#streaming-elevation) and [Copernicus notices](assets/earth/NOTICE.md)
apply. After SHA-256 verification the helper copies the TIFF header, coarsest
overview and one native block per tile to a separate range cache. Offline
rendering deliberately uses ETOPO where those blocks have no coverage.
These inputs stay in `target` and are never included in the game assets.

```sh
cargo test --test ascent -- --ignored --nocapture
# Reproduce the test outside the harness
python3 tools/prepare_ascent.py
APSINAUT_OFFLINE=1 APSINAUT_DEM_CACHE=target/acceptance-dem cargo run -- --capture-ascent
```

The test removes previous captures by name and waits for each screenshot
before advancing. Mean absolute 8-bit channel error must stay within 2 levels
overall and 12 per 64 × 64 tile. At most 1% of pixels may differ by more than
32 levels in any channel. These thresholds allow small edge and rounding
differences while catching missing local features. Inspect amplified
`-diff.png` files in `target/ascent` before updating individual baselines.

To record the same 18-second shot at 60 fps, allow 4.12 GiB for the raw
RGBA frames. Each frame samples the track at its timestamp, independent of
GPU speed. Keep the [terrain attribution](assets/earth/NOTICE.md) with the video.

```sh
APSINAUT_OFFLINE=1 APSINAUT_DEM_CACHE=target/acceptance-dem cargo run -- --capture-ascent-video
ffmpeg -f rawvideo -pix_fmt rgba -s:v 1280x800 -r 60 -i target/ascent/ascent.rgba \
  -vf 'scale=in_range=full:out_range=tv:out_color_matrix=bt709,format=yuv420p' \
  -colorspace bt709 -color_primaries bt709 -color_trc bt709 -c:v libx264 -crf 14 \
  -movflags +faststart -metadata comment="$(cat assets/earth/NOTICE.md)" target/ascent/ascent.mp4
```

## Waves and shorelines

Waves continue while the camera is stationary. The
[ocean shader](assets/shaders/ocean.wesl) samples crossing sine waves on
triangles spaced 0.5, 2 and 8 m apart. Each triangle has one slope for
sky reflections and sun glints. The finer layers fade first as the camera
pulls back. Globe mode blends three planar projections and wraps the
camera origin every 4096 m in double precision to keep the pattern
anchored to Earth. The shader leaves the mesh and contact height unchanged.

All shorelines use the same interpolated water fraction. Foam and broken
crests follow that transition. A procedural sand band fades with elevation
and range. Its width and placement depend on the resolution and accuracy
of the elevation mask. This is illustrative shading, not observed beach
composition or a tidal model.
The design draws on [José Villegas’s flat-shaded waves](https://jose-villegas.github.io/post/low_poly_water/)
and [Cyanilux’s shoreline breakdown](https://www.cyanilux.com/tutorials/shoreline-shader-breakdown/).

For a fixed 8 m camera, run `cargo run -- --capture-shore-video`. This
writes 8 s at 60 fps to `target/ascent/shore.rgba` (1.83 GiB). Use the
[ascent encoding command](#wenchang-ascent) with `shore.rgba` and
`shore.mp4`. Video time follows the frame index. The ascent test compares
`01-ground` and `01-swash` at 0 and 2 s with the camera held still. It
checks for motion on the sea and shore and a stable inland view.

## Atmospheric scattering

The globe and ascent share [a spherical single-scattering shader](assets/shaders/atmosphere.wesl).
It clips each viewing ray against a shell extending 100 km above a 6,371 km
sphere. The ray ends at the visible terrain or the far side of the atmosphere.
A second integration toward the light accounts for solar attenuation and
Earth's shadow. The shader applies Beer–Lambert transmittance to the surface
or star field and adds the light scattered into the viewing ray.

Large ocean triangles dip below the sea-level sphere between vertices.
From 20 to 120 km camera altitude, the renderer smoothly shifts water
lighting and the end of the scattering path from the mesh to the ray's
intersection with that sphere. This keeps haze and glints continuous
while preserving depth colors, shoreline geometry and contact heights.

The model follows the [single-scattering equations described by Bruneton](https://ebruneton.github.io/precomputed_atmospheric_scattering/atmosphere/functions.glsl.html).
Molecules follow an 8 km exponential profile with a Rayleigh phase function.
Aerosols follow a 1.2 km profile with the Cornette–Shanks approximation to
Mie scattering (g = 0.8). Ozone absorption peaks at 25 km and falls to zero
at 10 and 40 km. Optical coefficients in the shader are in inverse meters.
The model omits multiple scattering, refraction and weather. Exposure,
surface fill light and star visibility are artistic choices. Natural light
uses the same solar direction for scattering, direct light and ocean
glints. The sky fill and star visibility follow solar elevation. In studio
mode the light follows the camera to keep the selected region illuminated.

The runtime integrates 24 view intervals and 8 solar intervals.

## Terrain sources

The two inputs for the packaged globe use WGS 84 longitude (−180° to 180°, east positive) and latitude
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
It subtracts lake polygons, simplifies outlines at 0.1°, and adds coastlines
and the highest cells of rugged 1° blocks to a jittered Fibonacci sphere
(seed 42). It removes the artificial polygon closure along the date line
inside Antarctica. A single convex hull joins all global samples. Every
edge must have two incident faces. The build has no regional input meshes.

The same baker writes `overview.zlib` for the intermediate scale and offline
fallback. The 5,400 × 2,700 array stores north-first 4 arc-minute cells.
Each code is the nearest integer to the square root of eight times the
mean elevation in meters of a 4 × 4 ETOPO block, clamped to the byte range
with negative means set to zero. The runtime decompresses the array once,
squares the codes and divides by eight before bilinear interpolation.
This layer smooths peaks and may omit narrow islands and low coastal land.

Triangle centers determine land or water. Vertex heights
use nearest ETOPO cells rounded to meters. Shorelines, water and negative
elevations are set to zero. Water color reflects depth. Land colors, snow
cover and dry regions are procedural. Small islands and narrow straits can
be lost. Near the surface, the streamed DEM refines the coarse outlines.

### Continuous global level of detail

The [baker](tools/build_lod.py) starts with 115,705 vertices and 231,406
triangles on a single closed sphere. It records 113,237 reversible edge
collapses. Each round picks nonadjacent vertices, rejects inverted or
narrow replacement triangles and only moves coast vertices along the
shore. A collapse removes the pair of incident faces. Every other face
keeps its color and uses the surviving vertex.

The [runtime](src/earth/lod.rs) uses camera distance to each source vertex,
vertical field of view and viewport height. The edge-length target is 32
pixels inland or at sea and 4 pixels along the coast. Inland elevation
differences have a 0.4 pixel budget. These estimates apply at every
longitude and latitude and to every camera path.

Each operation stores an error scale in meters. Multiply it by the focal
length in pixels (at least 600) to obtain the distance at which the vertex
starts moving toward its neighbor. A cubic smoothstep finishes at 1.2 times
that distance. The baker raises the next operation's scale at each affected
neighbor to at least `1.2 * scale + edge_length / 600`. By the triangle
inequality, the first move then finishes before another corner of the
same face can move. One index map resolves the whole fan, including the
date line and polar regions. Reversing the camera path retraces the same surface.

[Patch ownership](src/earth/lod/patches.rs) uses Cartesian bins of width
750 km. Above the streaming threshold the renderer groups faces into
2,500 km bins to reduce draw calls. The face IDs, collapse decisions
and shared edge samples are independent of partition size. Bounds include
possible collapse survivors and a margin for terrain displacement.
Horizon and view-cone rejection leave the contact patch available even
when the observer looks away from the ground.

Every visible patch retains its mesh while its surviving triangles,
positions, morphs, active detail parameters and DEM revision are unchanged.
The CPU still selects global collapses on a moving frame. Only changed
patches undergo vertex expansion and upload. All patches share an
Earth-fixed render origin. The CPU subtracts that origin from vertices in
f64 and computes its offset from the observer in f64 before narrowing to
Bevy's f32 uniforms. A vertical zoom can move the eye without re-uploading
unchanged terrain. A lateral rebase updates all visible patches together.
One render unit is one Earth radius. Simulation coordinates stay unchanged.

`globe.bin` is little-endian. The `LOD2` header contains two u32 counts
(vertices and operations) and two f32 values (minimum focal length and
distance multiplier). Each vertex stores f32 longitude and latitude in
radians and i16 height in meters. The 2N − 4 face records store RGB and
a water flag as four bytes, followed by triples of u32 vertex indices.
Each collapse stores two u32 vertex indices and one f32 error scale in meters.

### Terrain relief

In orbit the renderer adds up to 50% of a vertex's elevation along its
local radius. Elevations up to 1,000 m stay at source scale. A cubic
smoothstep increases the lift from zero at 1,000 m to its maximum at
3,000 m. A second smoothstep fades out the lift as the camera descends
from 120 km to 20 km. The free camera blends from sea-level altitude to
clearance above the underlying fine triangle over the same zoom interval.
Baked elevations and physical coordinates remain unchanged.

The globe computes the elevation gradient once per active triangle to
avoid precision loss in near-ground pixel derivatives. The
[hillshade shader](assets/shaders/hillshade.wesl) adds warm side light
and cool shadows. A per-vertex mean signed neighbor grade estimates
shelter. This approximation omits long cast shadows.

## Verification

Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and
`cargo test`. Tests check coordinate axes, both sides of the date line,
outward winding, paired edges during simultaneous morphs, exact reversal
of the selector and camera clearance above rendered triangles.

Run the synthetic terrain tests without downloading any rasters.

```sh
uv run --python 3.12 --with-requirements tools/requirements.txt python -m unittest discover -s tools
```

Globe captures use the interactive terrain cache by default. They use a
1280 × 800 sRGB target and 42° vertical field of view. The orbit camera points at Earth's center with north up. The
low approach tilts toward the northeast. Raw RGBA video uses 60 fps.
The [encoding settings above](#wenchang-ascent) apply to each file.

```sh
# Write 14 stills under target/globe
cargo run -- --capture-globe
# Track west from Hainan while climbing from 400 to 28,000 km in 12 s
cargo run -- --capture-globe-video
# Pull back from 8 m at Wenchang to 28,000 km in 20 s
cargo run -- --capture-surface-video
```

The videos write `target/globe/globe.rgba` and `target/globe/surface.rgba`.
Keep the [terrain credits](assets/earth/NOTICE.md) with all renderings.

| View | Longitude, latitude | Zoom | Observation |
| --- | --- | ---: | --- |
| Africa and Americas | 23 E, 19 N and 84 W, 19 N | 14,800 km | Mediterranean, Great Lakes and Central America remain legible. |
| Pacific and Bering Strait | 180 E, 17 N and 180 E, 66 N | 5,100 and 400 km | No visible date-line opening. |
| Polar regions | 0 E, 89 N and 90 W, 89 S | 1,500 km | No polar hole. Removing map closure vertices eliminated a dark line across Antarctica. |
| Rio de Janeiro | 43.164 W, 22.957 S | 400 km to 1.8 m | The bay, headlands and near slope remain connected. |
| Hainan acceptance path | 110.95113 E, 19.60392 N | 8 m to 400 km | Foam moves along the estimated coast. A missing native tile can leave the 8 m view on a flat inland face. |

The tests also compare bit-identical boundary vertices on the GPU mesh
across zooms at the date line, equator and both poles, including both
sides of the 650 km batching transition. Landing tests measure radial
clearance using the uploaded vertex values and camera offset.

### Interactive zoom check

A development build on an Apple M4 used a 1280 × 800 viewport and a 42°
vertical field of view. After loading the terrain at 23° E, 19° N, a
temporary probe fed pixel scroll deltas to the free camera to follow
`8 * (14_000_000 / 8)^(t / 7)` meters over seven real seconds. Both clock
rates started at 2026-03-20 07:00 UTC. Measurements use wall time between
updates. They exclude startup, downloads and screenshot readback.

| Simulated rate | Before, mean FPS | After, mean FPS | After, p95 frame interval |
| --- | ---: | ---: | ---: |
| 1× | 11.1 | 60.0 | 17.4 ms |
| 3600× | 11.1 | 60.0 | 17.3 ms |

Below 2 km at 3600× the median number of vertices submitted for upload
fell from 557,958 to 6,342. The same free-camera zoom at the coastal
acceptance site reached 60.0 FPS at both rates with a 17.4 ms p95 frame
interval. The cost of rebuilding patches depends on the visible surface.
These short runs measure throughput on this machine, with the presentation
rate capped near 60 Hz.
