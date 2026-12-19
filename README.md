# Apsinaut

Run `cargo run` from the repository root to explore the low-poly Earth. The
base mesh ships with the application. In globe mode, drag with the left
mouse button to orbit and scroll to zoom from 40,000 km down to eye height.
Right-click to land or press **G** to descend at the current subpoint.
Press **W** to watch the [surf at Wenchang](#waves-and-shorelines) or **R**
to reset. The view tilts toward the horizon below 300 km. Both camera
modes share one Earth mesh and the same spherical atmosphere.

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

For sunrise, start at the first timestamp below, press **W** and turn
east with the right arrow. Press **P** to resume. At 60×, one simulated
minute passes per second. The camera tracks, terrain loading and waves
retain their own playback timing so you can explore a frozen sunset.

```sh
cargo run -- --utc 2026-03-19T22:47:00Z --paused
cargo run -- --land 110.95113 19.60392 --utc 2026-03-20T10:47:00Z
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
The [lighting plugin](src/lighting.rs) rotates the Earth-fixed unit vector
into Wenchang east/up/south axes in double precision. A single 32-byte GPU
buffer supplies both directions to the terrain, ocean and sky. The clock
can change without moving the render origin or rebuilding the terrain.

### Reproducing daylight checks

```sh
cargo run -- --capture-daylight
cargo test --test daylight -- --ignored --nocapture
```

Both commands write 20 frames to `target/daylight` with packaged terrain,
a 1280 × 800 target, 42° vertical field of view and waves held at zero.
Each view samples March 19 at 22:47 and March 20 at 04:47, 10:47 and
16:47 UTC in 2026. The names dawn, noon, dusk and night refer to Wenchang.
The four timestamps are fixed for this check. Other captures default to
studio mode for the original reference images. Pass `--utc` to freeze
natural lighting at a chosen instant throughout a capture.

| View | Camera and observations |
| --- | --- |
| Globe | 23° E, 19° N at 14,800 km. The terminator crosses Africa while the camera stays fixed. |
| Orbit | 110.95113° E, 19.60392° N at 400 km. The illuminated sides of Hainan ridges reverse between dawn and dusk. |
| Approach | Same site at 2 km. The bay and shoreline dim together at dusk. |
| Landed | Same site at 1.8 m, bearing 90°, pitch −2°. The solar disk and warm water reflection appear at dawn. Sunset is behind the camera. |
| Ascent | Preset 1 at 8 m. The shore brightens at dawn and the sky shows stars at night. |

The test compares broad brightness ranges across times. It does not
validate absolute luminance. Single scattering leaves a dark band near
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
initial view. **R** returns to the globe. Exit the scripted Wenchang ascent
with **R** before selecting another landing site.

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
  the camera descends from 650 to 400 km. The first 4 km around Wenchang
  retain the baked coast, with a transition out to 9 km. The reference
  ascent uses only the packaged data.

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
reported source. To reproduce the original globe on
the same trajectory, set `APSINAUT_BASE_GLOBE=1` before running a capture.
This bypasses both the intermediate overview and streaming.
The camera tilts from nadir to 8° below the horizon, ending at bearing 46°.

| Longitude, latitude | Source | Raster / mesh, m | Approach and touchdown |
| --- | --- | ---: | --- |
| −43.164, −22.957 | GLO-30 | 43.92 / 43.86 | Guanabara Bay opens into separate headlands. Water classification blends with the geometry. |
| 86.925, 27.9881 | GLO-30 | 8720.44 / 8718.22 | Snow ridges are visible on approach. The final view faces a steep slope. |
| 46.36, 39.8 | GLO-90 | 1704.89 / 1708.10 | The valley remains visible at eye height in a cell without public GLO-30. |
| 180, 66 | GLO-30 | 150.72 / 150.65 | The date line and a latitude tile boundary meet without an open edge. |
| 0, −90 | GLO-30 | 2835.76 / 2833.74 | Interpolating between loaded meridians removed a false ice wall. Some facets remain apparent. |
| 0, 90 | Sea level | 0 / ≈0 | The horizon is continuous. Sea ice is not modeled. |

The comparison uses a point sample and an independently intersected mesh.
The difference depends on local relief and simplification. The 1 mm
clearance tolerance checks alignment with the rendered mesh only.

## Wenchang ascent

Press **Space** to play or pause an 18-second camera ascent from the coast of
Wenchang, Hainan (110.95113° E, 19.60392° N). The camera climbs eastward over
the sea and looks back at the island in one continuous shot. Scroll to scrub
the track or press **R** to return to the globe. This is a scripted rendering
test, independent of flight dynamics.

| Key and reference | Camera altitude | Downrange | Bearing / pitch / roll | Visual check |
| --- | ---: | ---: | --- | --- |
| [1 · Shore](tests/reference/wenchang/01-ground.png) | 8 m | 0 m | 46° / −4° / 0° | Sand, shallow water and reflections meet without gaps. |
| [2 · Low](tests/reference/wenchang/02-low.png) | 2 km | 1.4 km | 27° / −21° / 0° | The beach remains a continuous strip between green terrain and turquoise water. |
| [3 · High](tests/reference/wenchang/03-high.png) | 40 km | 54 km | −75° / −20° / −6° | The strait and inland ridges remain visible beneath a thin band of scattered light. |
| [4 · Low Earth orbit](tests/reference/wenchang/04-leo.png) | 400 km | 510 km | −83° / −23° / −22° | Hainan and the Qiongzhou Strait stand out against the teal sea. Warm facets separate the ridges. |

Each segment lasts six seconds. Cubic Hermite curves interpolate log altitude,
log(1 + distance in meters) and view angles. Local axes are east, up and south
from the sea-level starting point. The great-circle path has initial tangent
proportional to (1, 0, 0.22). Bearing runs clockwise from transported north,
positive pitch looks up and roll is about camera +Z. The render origin follows
the camera in double precision. Studio captures retain directional lighting and reflections while omitting
the solar disk. Natural lighting renders the disk through the atmosphere.

The offscreen test uses the same camera and a 1280 × 800 sRGB target with
42° vertical field of view. A graphics adapter is required.

```sh
# Write four presets, a second shore view, three turn frames and the 14 s climb to target/ascent
cargo run -- --capture-ascent
# Capture and compare against tests/reference/wenchang
cargo test --test ascent -- --ignored --nocapture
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
cargo run -- --capture-ascent-video
ffmpeg -f rawvideo -pix_fmt rgba -s:v 1280x800 -r 60 -i target/ascent/ascent.rgba \
  -vf 'scale=in_range=full:out_range=tv:out_color_matrix=bt709,format=yuv420p' \
  -colorspace bt709 -color_primaries bt709 -color_trc bt709 -c:v libx264 -crf 14 \
  -movflags +faststart -metadata comment="$(cat assets/earth/NOTICE.md)" target/ascent/ascent.mp4
```

## Waves and shorelines

Press **1** for the fixed shore camera or **W** to look around in globe
mode. Waves continue while the camera is stationary. The shared
[ocean shader](assets/shaders/ocean.wesl) samples crossing sine waves on
triangles spaced 0.5, 2 and 8 m apart. Each triangle has one slope for
sky reflections and sun glints. The finer layers fade first as the camera
pulls back. Globe mode blends three planar projections and wraps the
camera origin every 4096 m in double precision to keep the pattern
anchored to Earth. The shader leaves the mesh and contact height unchanged.

At Wenchang, the signed WorldCover distance guides broken crests toward
the beach. A six-second wash advances over the sand and leaves a darker
wet strip as it recedes. The timing, shallow colors and extent of the
wash are illustrative. Elsewhere, streamed terrain has only a water
fraction inferred from elevation. Foam follows that transition, so its
width depends on mesh resolution and errors in the water mask.
The design draws on [José Villegas’s flat-shaded waves](https://jose-villegas.github.io/post/low_poly_water/)
and [Cyanilux’s shoreline breakdown](https://www.cyanilux.com/tutorials/shoreline-shader-breakdown/).

For a fixed 8 m camera, run `cargo run -- --capture-shore-video`. This
writes 8 s at 60 fps to `target/ascent/shore.rgba` (1.83 GiB). Use the
[ascent encoding command](#wenchang-ascent) with `shore.rgba` and
`shore.mp4`. Video time follows the frame index. The ascent test compares
`01-ground` and `01-swash` at 0 and 2 s with the camera held still. It
checks for motion on the sea and shore and a stable inland view.

Using the landing camera above Wenchang (110.95113° E, 19.60392° N),
the 400 km view retained the island outline. At 500 m the shallows
followed the bay. At 30 m and 1.8 m the foam met the beach without
visible gaps. The 30 m Guanabara Bay view showed a narrower foam band
against rock. No opening was visible at the Bering Strait date line or
the poles in the globe captures.

## Atmospheric scattering

The globe and ascent share [a spherical single-scattering shader](assets/shaders/atmosphere.wesl).
It clips each viewing ray against a shell extending 100 km above a 6,371 km
sphere. The ray ends at the visible terrain or the far side of the atmosphere.
A second integration toward the light accounts for solar attenuation and
Earth's shadow. The shader applies Beer–Lambert transmittance to the surface
or star field and adds the light scattered into the viewing ray.

The model follows the [single-scattering equations described by Bruneton](https://ebruneton.github.io/precomputed_atmospheric_scattering/atmosphere/functions.glsl.html).
Molecules follow an 8 km exponential profile with a Rayleigh phase function.
Aerosols follow a 1.2 km profile with the Cornette–Shanks approximation to
Mie scattering (g = 0.8). Ozone absorption peaks at 25 km and falls to zero
at 10 and 40 km. Optical coefficients in the shader are in inverse meters.
The model omits multiple scattering, refraction and weather. Exposure,
surface fill light and star visibility are artistic choices. Natural light
uses the same solar direction for scattering, direct light and ocean
glints. The sky fill and star visibility follow solar elevation. In studio
mode the ascent uses a fixed launch-frame direction and the globe's light
follows the camera to keep the selected region illuminated.

The runtime integrates 24 view intervals and 8 solar intervals. For a
convergence check, increase both loop limits and their spacing divisors to
96 and 32, capture the four views, then restore the runtime settings. On
the reference system the mean absolute differences in 8-bit sRGB were 0.33,
0.23, 0.19 and 0.07 levels in ascent order. This checks numerical sampling
of the chosen model, independent of the artistic direction.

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

The global baker reads the checked-in Wenchang mesh. When rebuilding
everything, download the three global inputs first, run the
[Wenchang commands](#wenchang-patch), then run `tools/build_earth.py` last.
Rebuild the globe whenever `wenchang.bin` changes because its vertex and
face numbers form the start of the combined index space.

The script checks input hashes and rejects missing or out-of-range samples.
It subtracts lake polygons, simplifies outlines at 0.1°, and adds coastlines
and the highest cells of rugged 1° blocks to a jittered Fibonacci sphere
(seed 42). It removes the artificial polygon closure along the date line
inside Antarctica. The Wenchang inset replaces the surrounding cap. A 3D
convex hull connects the rest of the sphere to the inset's 87 boundary
vertices. The gap in sampling out to 3,390 km in the tangent plane leaves
room for the rim edges. Every edge must have two incident faces.

The same baker writes `overview.zlib` for the intermediate scale and offline
fallback. The 5,400 × 2,700 array stores north-first 4 arc-minute cells.
Each code is the nearest integer to the square root of eight times the
mean elevation in meters of a 4 × 4 ETOPO block, clamped to the byte range
with negative means set to zero. The runtime decompresses the array once,
squares the codes and divides by eight before bilinear interpolation.
This layer smooths peaks and may omit narrow islands and low coastal land.

Outside the inset, triangle centers determine land or water. Vertex heights
use nearest ETOPO cells rounded to meters. Shorelines, water and negative
elevations are set to zero. Water color reflects depth. Land colors, snow
cover and dry regions are procedural. Small islands and narrow straits can
be lost. The density of measured detail is highest around Wenchang. The
global mesh can show a single large plane when viewed from close up.

### Continuous global level of detail

The [baker](tools/build_lod.py) starts with 139,834 vertices and 279,664
triangles on a single closed sphere. It records 137,371 reversible edge
collapses. Each round picks nonadjacent vertices, rejects inverted or
narrow replacement triangles and only moves coast vertices along the
shore. A collapse removes the pair of incident faces. Every other face
keeps its color and uses the surviving vertex.

The [runtime](src/earth/lod.rs) uses camera distance to each source vertex,
vertical field of view and viewport height. The edge-length target is 32
pixels inland or at sea and 4 pixels along the coast. Within 20 km of
Wenchang the targets tighten to 6 and 0.7 pixels, easing back to the
global values by 90 km. Inland elevation differences also have a 0.4 pixel
budget. These are projected size estimates, not bounds on the difference
from the original rasters. The oblique ascent uses 2.5 times the focal
length for selection to retain distant ridge silhouettes.

Each operation stores an error scale in meters. Multiply it by the focal
length in pixels (at least 600) to obtain the distance at which the vertex
starts moving toward its neighbor. A cubic smoothstep finishes at 1.2 times
that distance. The baker raises the next operation's scale at each affected
neighbor to at least `1.2 * scale + edge_length / 600`. By the triangle
inequality, the first move then finishes before another corner of the
same face can move. One index map resolves the whole fan, including the
inset boundary, date line and polar regions. Reversing the camera path
retraces the same surface.

Both cameras subtract their render origin in double precision before
converting vertices to f32. The globe uses Earth-fixed axes and one
radius per render unit. The ascent uses Wenchang east/up/south meters.
On the fixed ascent path the horizon remains inside the inset so the
renderer can omit the outer shell. The hierarchy resides in memory and
the CPU rebuilds the active mesh when the eye or projected scale changes.

`globe.bin` is little-endian. The `LOD1` header contains four u32 counts
(inset vertices, inset faces, additional vertices and operations) and two
f32 values (minimum focal length and distance multiplier). Additional
vertices store longitude and latitude in radians as f32 and elevation in
meters as i16. All faces have three u8 color channels and a u8 water flag.
Outer triangles follow as three u32 indices each. Each collapse stores
two u32 vertex indices and one f32 error scale in meters.

### Terrain relief

In orbit the renderer adds up to 50% of a vertex's elevation along its
local radius. Elevations up to 1,000 m stay at source scale. A cubic
smoothstep increases the lift from zero at 1,000 m to its maximum at
3,000 m. A second smoothstep fades out the lift as the camera descends
from 120 km to 20 km. The free camera blends from sea-level altitude to
clearance above the underlying fine triangle over the same zoom interval.
Baked elevations and physical coordinates remain unchanged.

The globe computes the elevation gradient once per active triangle to
avoid precision loss in near-ground pixel derivatives. The ascent derives
it in the [orbital lighting shader](assets/shaders/hillshade.wesl). Warm side lighting and cool
shadows emphasize its orientation. The mesh builder estimates valley
occlusion from the mean signed slope to neighboring vertices and stores one
value per triangle. This local approximation omits long cast shadows.
Lighting leaves the geometry and silhouette intact.

In natural light, regional and orbital relief follow the Sun. The orbital
shader tapers the contrast for small projected faces and low terrain.
Its lighting fades in with the [orbital palette](#multiscale-shading-during-ascent).
In studio mode the ascent keeps a fixed side light in the launch frame.
The globe's orbital shading follows the studio light and fades with distance.

### Wenchang patch

See the [terrain credits and redistribution notices](assets/earth/NOTICE.md).
The ascent mesh uses the ETOPO file above and four additional GeoTIFFs
(about 86 MB). Both regional products use WGS 84 geographic coordinates
with north first, positive east longitude and positive north latitude.

- [Copernicus DEM GLO-30, AWS 2021 release](https://registry.opendata.aws/copernicus-dem/).
  Tiles N19E110 and N19E111 provide 1 arc-second grid points (about 30 m)
  in meters above EGM2008. The surface can include trees and structures.
- [ESA WorldCover 2021 v200](https://esa-worldcover.org/en/data-access).
  Tiles N18E108 and N18E111 classify 1/12000° cells (about 10 m). The
  classes have no elevation datum. Water classification approximates the
  shoreline and cannot resolve tides.

After downloading ETOPO, run the following commands. The
[baker](tools/build_wenchang.py) contains exact tile URLs and SHA-256
digests. Omit `--download` for an offline rebuild with cached inputs.

```sh
uv run --python 3.12 --with-requirements tools/requirements.txt tools/build_wenchang.py --download
uv run --python 3.12 --with-requirements tools/requirements.txt tools/build_facets.py
uv run --python 3.12 --with-requirements tools/requirements.txt tools/build_earth.py
```

The baker joins the rasters across 111° E before filtering and rejects
missing samples. It retains the ocean-connected component of permanent
water (class 80), computes a signed distance in meters and smooths tree
and mangrove coverage (10 and 95) for land colors. It bilinearly samples
these fields and the surface model. The original camera position fell
offshore in this mask, so the new start is about 470 m farther north.

Surface heights taper to zero within 32 m of the coast. An estimated 6.5%
beach grade capped at 2.4 m fills low shoreline samples. The sea stays at
zero and uses ETOPO depth for color. The local data blend into ETOPO
between 9 and 15 km from the start. Sand, foam and lighting are illustrative.

The source samples follow jittered rings (seed 101) with nominal spacing
that grows continuously from 24 m to 64 km. Extra 12 m samples taper off
within 40 m of the shore and 4.2 km of the start. The baker simplifies
the mesh once and then cuts the coast. Both sides of the shore reuse each
edge intersection. This mesh supplies the finest level of the global hierarchy.
As faces shrink on screen, their normal and tint variations fade.
For distant shading the baker averages elevations by
projected area in larger triangular regions (1.8 km spacing, seed 102),
separating land and water. These colors provide the underlying surface
outside the multiscale shading field.

The little-endian file starts with a u32 vertex count. Each vertex stores
four f32 values for east, up, south in meters and a signed shore field
(positive inland, clipped locally to −1500…200 m, elevation proxy farther
out). Each face stores three u16 indices, three u8 color channels and an
i16 regional elevation in meters or −1 for water. This regional value
controls shading. The [relief curve](#terrain-relief) uses each vertex's
distance from Earth's center. The visible patch avoids the date line and poles.

At 8 m the beach turns toward a distant ridge. At 2 km the headland and
bay resolve into distinct facets. The inlet remains visible at 40 km and
the local detail recedes into Hainan at 400 km. The 500 m launch disk
has about 2.33 times the face density of the 500–1500 m annulus, down
from 16.6. Tests limit this ratio to three, check the shoreline bend and
peak relief, and verify winding and shared edges across the visible disk.

### Feature-driven simplification

The [simplifier](tools/terrain_simplify.py) starts with a Delaunay
triangulation in launch-frame east/north meters. It keeps the outer hull,
strict local summits at or above 4 m, and all faces crossing the shore or
with a vertex within 1.5 km of launch. It also preserves both faces of a
ridge or valley when the grades perpendicular to their shared edge have
the same sign going into each face and both exceed 0.3% and 4 m per edge
length in magnitude. This ignores tilt along the ridge.

After retriangulation the baker tests every omitted sample against its
new face. At horizontal distance `r` in meters, the local up error including
Earth curvature is limited to `clamp(0.0004 r, 1, 40)` meters. Depth for
water color saturates at 1,180 m and allows 5 m or 25% error, whichever
is larger. The barycentric weighted RMS distance to the corners is capped
at `min(50 + 0.06 r, 52000)` meters to limit spacing over flat areas.
Each pass restores the worst violations per face and tries to repair
angles below 20° with the source sample nearest the circumcenter. Outside
the launch area, shoreline quads use the diagonal with the better minimum
angle. Exact shoreline cuts can still produce thin faces.

The baked mesh went from 92,305 to 67,113 triangles. All 3,933 shore
segments and 14,378 faces touching the launch disk matched the original
at vertex precision. At omitted sample locations the largest absolute
up error was 4.53 m within 15 km and 39.50 m overall, over water 424 km
away. These figures measure changes to the sampled surface before visual
height exaggeration. They do not bound errors between samples or measure
accuracy against surveyed terrain.

### Multiscale shading during ascent

The [shading baker](tools/build_facets.py) builds a separate tree of triangles
in launch-frame east/south meters. It recursively bisects the longest edge
near its midpoint (seed 103). Seven samples of the same terrain inputs per
node give separate land and water averages and a least-squares land slope.
The 67,113 source triangles in `wenchang.bin` supply the surface, shore
and silhouette at maximum detail. The shading tree never displaces a vertex.
The globe material also uses this shading near Wenchang and fades it out
with distance before the edge of the measured inset.

Each node in `wenchang-facets.bin` contains eight little-endian f32 values.
The first three encode a line equation whose normal length stores the mean
of the triangle's minimum altitude and square root of twice its area. The
fourth points at two consecutive children, or zero for a leaf. The last
four store land elevation (m), east and south grades, and water depth (m).

The [facet shader](assets/shaders/facets.wesl) passes a smoothly varying
share of each node's lighting to its children. A one-pixel coverage estimate
softens a crossing edge. At a reference viewport height of 800 px, the
globe targets 53 px for water, 37 px for lowlands and 16 px for uplands.
The ascent halves these widths to bring the regional triangles closer in
size to the visible mesh facets. The field fades in over 45–640 m altitude
and 350–3,100 m view range and fades out 185–330 km from the launch site.

The [ascent shader](assets/shaders/ascent.wesl) estimates meters per pixel
as range divided by focal length in pixels and the square root of the
absolute view cosine, clamped to at least 0.055 before taking the root.
It uses the sphere normal so neighboring slopes agree on the scale.
Between 32 and 512 m per pixel a single smoothstep in log space brings
in mesh lighting, elevation colors and water depth together. Distant
ridges resolve first while nearby bays retain the finer regional shading.
The warm coastal tint tapers to zero at 23 m elevation.

The 60 fps review used the fixed track above. At [9 s](tests/reference/wenchang/turn-09.png)
the coastal plain and sea resolve into larger facets. At [10 s](tests/reference/wenchang/turn-10.png)
the inlet remains legible. At [11 s](tests/reference/wenchang/turn-11.png)
the inland ridges bring back stronger contrast. At [14 s](tests/reference/wenchang/climb-14.png)
the western slopes and shallow water around the strait remain distinct
as the island recedes. The fixed Wenchang landing with packaged terrain
showed a continuous shoreline at 40 km, 2 km and 1.8 m. The globe checks
showed no openings at the date line, inset boundary or poles.

In the offline simplification review, before enabling runtime
LOD, the mean absolute RGB channel
difference was 0.083 on a 0–255 scale and 0.006 from 9 to 11 s. The
largest frame mean was 0.345 at 4.13 s, mainly in distant land and sea
colors. No change to the camera or shading tree was needed.

## Verification

Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and
`cargo test`. Tests check coordinate axes, both sides of the date line,
outward winding, paired edges during simultaneous morphs, exact reversal
of the selector and camera clearance above rendered triangles.

Run the synthetic terrain tests without downloading any rasters.

```sh
uv run --python 3.12 --with-requirements tools/requirements.txt python -m unittest discover -s tools
```

The original globe captures use only packaged terrain. They use a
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
| Inset boundary | 81 E, 12 N | 900 km | The two sampling patterns meet without an open edge. |
| Himalaya | 83 E, 29 N | 4,200 km, 400 km and 8 m | The plateau and ridges resolve on approach. Individual faces are very broad at ground level. |
| Wenchang | 110.95113 E, 19.60392 N | 8 m, 2 km and 40 km | Sand and shallow water remain continuous as the camera tilts down. |
| Hainan | 110.95 E, 19.6 N | 400 km | The island and strait remain distinct. Fine shading is still denser around Wenchang. |

On the 12 s track the previous global mesh switched from 101,218 to
20,300 faces at 6.95 s. The current selection changed from 37,010 to
36,868 faces at that step. The maximum change anywhere on the track
was 218 faces per frame. Mean absolute RGB change between the two raw
frames at 6.95 s fell from 9.75 to 3.52 levels on a 0–255 scale.
This includes camera motion and lighting. It does not measure frame rate.
The observer uses the terrain for ground contact. Vehicle landing dynamics remain unimplemented.
