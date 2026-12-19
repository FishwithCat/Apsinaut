# Apsinaut

Run `cargo run` from the repository root. The opening view shows Earth,
the crescent Moon at upper left and the Sun at lower right. Press **M**
to [orbit the Moon](#exploring-the-moon), **S** to [orbit the Sun](#orbiting-the-sun)
or **E** to return to Earth. Each key opens the body's home orbit and
cancels any descent. Drag and scroll continue to control that body.
The simulation keeps its time, rate and lighting mode. At the default
Earth time, most of the near side of the Moon is dark. Press **L** to
illuminate the terrain.
For a view of the [Milky Way](#seeing-the-milky-way), start on June 18, 2026 at 01:00 UTC.

Drag with the left mouse button to orbit. Scrolling changes altitude while
keeping the current camera direction. On Earth and the Moon, use the arrow
keys to turn and tilt. Right-click to land or press **G** to descend at the
current subpoint. Automatic descent tilts the view toward the horizon below
300 km. Scroll at any point to take over at the displayed angle.
Press **R** to reset the current view.
Use `cargo run -- --meteor` for the [entry camera](#meteoroid-entry) or run the [ascent captures](#wenchang-ascent).

![The Moon, Earth and Sun at the initial camera pose](docs/system.png)

## Orbiting the Sun

```sh
cargo run -- --body sun
cargo run -- --body sun --capture-globe
cargo run -- --body sun --capture-system
```

![Faceted photosphere, dark spot groups and corona](docs/sun.png)

The camera starts 2.85 solar radii above the photosphere on 2026-03-23
at 03:00 UTC. Scroll to zoom between 0.5 and 12 radii above the surface.
Press **P** to freeze the activity or **]** to advance one hour and
watch the spots rotate. Press **E** or **M** to leave solar orbit for
Earth or the Moon. Stars have no landing surface.

The [stellar renderer](src/star.rs) builds a faceted photosphere.
The [surface shader](assets/shaders/star.wesl) varies the brightness of
individual triangles, draws dark spot groups and darkens the limb.
The [corona](assets/shaders/corona.wesl) adds streamers behind the
opaque surface. The activity is a procedural
illustration driven by simulation time. Its patterns, scale and timing
do not represent solar observations or a plasma simulation.

The [Sun entry](src/sun.rs) uses the [IAU nominal radius](https://www.iau.org/common/Uploaded%20files/IAUGA2015-Resolution-B3-recommended-nominal-conversion.pdf)
of 695,700 km and rigid rotation from [NAIF PCK 00011](https://naif.jpl.nasa.gov/pub/naif/generic_kernels/pck/pck00011.tpc)
with simulation time approximating TDB. The camera axes stay fixed at
the J2000 orientation. Globe captures save disk, limb, polar and detail
views in `target/sun/globe`.

## Exploring the Moon

Select the initial body with `--body`. Earth is the default. The Moon uses the same
orbit, landing, time and lighting controls. All lunar data ships with
the application and no Earth elevation service runs in a lunar scene.

```sh
cargo run -- --body moon
cargo run -- --body moon --land -20.08 9.62
cargo run -- --body earth
```

![Moon at the default lunar time](docs/moon.png)

Starting with `--body moon` places the camera at 0° E, 5° N, 3,700 km
above the reference sphere on 2026-03-06 at 12:00 UTC. The [lunar renderer](src/moon.rs) uses signed
LOLA elevations and LROC colors from the [NASA CGI Moon Kit](https://science.nasa.gov/svs/cgi-moon-kit/).
See the [credits, data limitations and rebuild instructions](assets/moon/NOTICE.md).

![Touchdown on a slope in Copernicus with a generated crater in the foreground](docs/moon-landing.png)

The global elevation grid has about 3.8 km between posts at the equator.
Around Copernicus, a 4° × 4° [SLDEM2015 tile](https://pgda.gsfc.nasa.gov/products/54)
provides elevations about 59 m apart. The mesh targets 0.6 m edges near
the observer at touchdown. The extra small craters and undulations are
procedural. The window title identifies the layers at the subpoint.
Ground contact uses the displaced triangles. This demonstration cannot
establish the safety of a real landing site.

During automatic lunar descent below 1 km the camera pitches up on steep slopes
to keep the skyline in view. It samples the slope 8–1,024 m ahead along
the viewing direction. The arrow keys still control heading and pitch.
For a gentler landing on the crater floor, try
`cargo run -- --body moon --land -20.6 9.35`.

The lunar Sun follows the integrated Earth–Moon orbit and the Moon's
rotating surface frame. Its longitude and latitude vary with time. The
[March 3, 2026 full Moon](https://aa.usno.navy.mil/calculated/moon/phases?year=2026)
puts the Sun near the center of the near side. Use **L** for a
camera-relative studio light on the night side.

### Lunar verification

```sh
cargo run -- --body moon --capture-globe
cargo run -- --body moon --capture-landing -20.08 9.62
cargo test lunar_lod
cargo test --test moon -- --ignored
```

The GPU test compares near-side and far-side brightness, checks slope
contrast at 2 km and verifies the airless horizon at touchdown.
The stills use studio light, 1280 × 800 pixels and a 42° vertical field of
view. Pass `--utc 2026-03-06T12:00:00Z` to reproduce the startup lighting.
Lunar captures go under `target/moon`. Earth keeps its existing paths.
The Earth streaming commands and Earth-specific camera tracks require
the Earth scene.

| Check | Observations |
| --- | --- |
| `globe/near` and `globe/far` at 3,700 km | The near side shows darker maria. The far side has brighter, heavily cratered terrain. |
| Both poles and the 180° seam at 400 km | No visible openings. The mesh test checks bit-identical shared edges across refinement and batch changes. |
| Copernicus at 20.08° W, 9.62° N | The 400 km view shows the rim. At 40, 10 and 2 km, regional slopes resolve. At 500 m the uphill face fills the frame. |
| Same site at 30 m and 1.8 m, bearing 46° | A fixed 82° tilt from nadir hid the sky behind the slope. Slope following restores the skyline. A small generated crater appears on the right. CPU tests check clearance against GPU vertices to within 2 mm during lateral motion. |
| Floor at 20.6° W, 9.35° N and west tile edge at 22.125° W, 9.625° N | The same descent shows low hills on the floor and generated craters at the edge. No visible cracks at the transition. |

## Adding a body

Register a [Body](src/body.rs) in `BODIES` with a unique physics
`BodyId`, radius, orientation function, atmosphere flag, renderer,
home view, orbit shortcut, default UTC, capture field of view and capture poses.
The physics crate must supply the state for each ID. Its current model
includes the Sun, Earth and Moon. The renderer uses catalog order for
GPU slots and system captures. The first star supplies direct light.
Body-fixed positions are in meters with +Y north, +Z at 0° E on the
equator and +X at 90° E.

For `Renderer::Terrain`, implement [Terrain](src/terrain.rs) and install it with
`terrain::install::<T>`. Supply a baked globe, local elevation samples,
a revision for cache invalidation and a Bevy material. The shared code
handles LOD, floating origins, culling, mesh uploads and ground contact.
[Earth](src/earth.rs) adds streamed elevation, water and atmospheric
scattering. The Moon uses resident grids and an airless material.
Set `Terrain::REFINEMENT` to control minimum edge length and how spacing
grows with altitude and distance from the subpoint. Use the spacing in
`elevation` to filter local relief. A [HeightTile](src/terrain/tile.rs)
provides a regional DEM and its blend weight over the base terrain.
Opt into `FOLLOW_SLOPE` for uphill camera adjustment.

Each terrain renderer decodes its globe on the first visit. Leaving a
body releases its visible patches and stops any terrain requests.
The [distant terrain plugin](src/terrain/distant.rs) draws the other
solid bodies from their baked globes. For `Renderer::Star`, supply a
linear RGB tint and activity amplitude in `StarStyle`. The stellar plugin draws every star, including
the one selected with `--body`, independently of terrain and the sky.

## Orbital dynamics

The [physics crate](physics/src/lib.rs) runs without Bevy, graphics or
terrain assets. To run its tests or print daily state vectors for 30 days
starting at 2000-01-01 12:00 UTC, use

```sh
cargo test -p apsinaut-physics
cargo run -p apsinaut-physics --example orbits
```

`SolarSystem::at(seconds)` initializes the Sun, Earth and Moon at the
requested epoch. `state(BodyId)` returns position in meters and velocity in
meters per second. The inertial origin is the initial center of mass of
these three bodies at rest. The axes follow the J2000 equator, with +X
toward the vernal equinox, +Z north and +Y completing the right-handed
frame. All components use f64. `gravity_at(position_m)` sums the three
accelerations in m/s² at a barycentric point and returns `None` at a
point mass. For relative acceleration, account for the acceleration of
the reference body as well.

[Initialization](physics/src/ephemeris.rs) uses the offline
[sofars](https://crates.io/crates/sofars) EPV00 heliocentric Earth and
MOON98 geocentric Moon models. Both position and velocity are converted
from au and au/day to SI and shifted to the three-body barycenter.
Use dates around 1900–2100 for best accuracy. Outside EPV00's range,
the lower-accuracy PLAN94 Earth–Moon barycenter supplies the initial
Earth position and velocity after subtracting the lunar contribution.

`advance(elapsed_s)` computes each pair's mutual Newtonian attraction
using [JPL DE440 gravitational parameters](https://ssd.jpl.nasa.gov/astro_par.html).
Velocity Verlet advances all three bodies together, including the Sun.
Each fixed tick or signed one-hour jump uses equal substeps of at most
5 simulated seconds. The [Bevy driver](src/simulation.rs) retains two
consecutive states. Rendering interpolates them, subtracts the active
body's position in f64 and rotates all relative positions into scene
axes before the GPU conversion. Pausing integrates the fraction of the
tick up to the displayed instant. Moving the camera or render origin
cannot change the physical state.

The model omits other planets, nonspherical gravity, tides and relativity.
It evolves freely after initialization, so longer runs drift from a full
ephemeris. Surface rotation is prescribed independently of the orbit.
The landing camera remains a scripted descent.

[Physics tests](physics/src/tests.rs) check the gravity field, frame
round trips, energy, angular momentum and barycenter drift over 30 days.
They also compare daily Earth–Sun and Moon–Earth vectors to fresh
ephemeris samples. A separate test runs all seven clock rates over the
same 5,625 simulated seconds and checks each body against a 5 s step reference
within 0.1 m and 1 µm/s. These tolerances measure numerical agreement
between rates, independent of astronomical accuracy.

### Meteoroid entry

The [headless example](physics/examples/meteor_entry.rs) starts a 1 m
sphere at 120 km with an Earth-relative speed of 20 km/s and a uniform
temperature of 250 K. The default run includes drag, heating, radiation
and ablation in a synthetic, co-rotating exponential atmosphere.

```sh
cargo run -p apsinaut-physics --example meteor_entry -- --vacuum --no-thermal > vacuum.csv
cargo run -p apsinaut-physics --example meteor_entry -- --no-thermal > drag.csv
cargo run -p apsinaut-physics --example meteor_entry -- --heating-only > heating.csv
cargo run -p apsinaut-physics --example meteor_entry > entry.csv
cargo run -p apsinaut-physics --example meteor_entry -- --light-curve > light.csv
cargo run -p apsinaut-physics --example meteor_entry -- --light-curve=speed > speed.csv
cargo run -p apsinaut-physics --example meteor_entry -- --two-temperature --light-curve > layers.csv
```

`--no-thermal` reproduces Phase 1. `--heating-only` holds mass fixed while
temperature evolves. Either mode works with `--vacuum`, which removes
drag and aerodynamic heating. Radiation can still cool the sphere in vacuum.

CSV includes heat flux, absorbed power, temperature, radius and positive
mass loss rate alongside the flight data. It records the initial state,
every 1/128 s step and one final event. Peak dynamic pressure, peak
temperature and the outcome go to stderr. A sphere crossing marks zero
height above the reference radius, independent of terrain. See the
[model limits and numerical checks](doc/PLAN.md#phase-2--heating-and-ablation)
before interpreting these synthetic results.

`--light-curve` appends drag and ejecta power, their sum, efficiency,
optical power, cumulative optical energy and the running peak time and
height. It uses the same synthetic 1% efficiency as playback.
`--light-curve=speed` reduces efficiency as airspeed falls. Both
[relative light curves](doc/METEOR_REALISM_PLAN.md#phase-4--derive-a-light-curve-from-telemetry)
leave the trajectory unchanged. Playback uses the constant curve for gas
and wake light. The rock reflects light and emits from its surface
temperature using three visible graybody bands.

The [shared atmospheric effects](doc/METEOR_REALISM_PLAN.md#reusing-the-entry-effects)
take a flight history and separate head and wake powers per entity.
The [meteor preset](src/meteor/effects.rs) defines the light split,
ablation plume, grain switch and LOD ranges used in these captures.

Replay the default trajectory in Bevy or integrate the same case live.

```sh
cargo run -- --offline --meteor
cargo run -- --offline --meteor-live
cargo run -- --offline --capture-meteor
```

In both meteor modes, scroll to zoom and drag with the left mouse button
to orbit the rock. The camera follows the rock until contact, then orbits
the splash site. The controls also work while paused. **Esc** restores
the tracking view at the current time. **R** resets the view and rewinds
to entry.

Press **I** in either interactive mode to play the last half second of
approach and the five-second splashdown at 1×, even from pause. The camera
keeps your viewing angle and distance through contact, subject to a
minimum clearance of 0.15 m above the sea. The title reports speed and
kinetic energy relative to the rotating ocean. Pause with **P** and use
**[** or **]** to revisit the splash.

Both playback modes use the [faceted amber effect](doc/METEOR_REALISM_PLAN.md#amber-rendering).
For a bright crest, a three-layer wake and a remnant that cools to darkness,
run `cargo run -- --offline --meteor --two-temperature --bloom`.
Press **L** to see the glow against the night sky. Use **P**, then **]**
to step through the brightest part of the flight around 6–8 s.

Add `--two-temperature` to any of these commands to heat a 2 mm shell,
conduct heat into the core and cool the surface as the body slows.
The default keeps a uniform temperature. In both cases `temperature_k`
is the surface value. The two-temperature example appends the core
temperature, layer masses and energies, conduction and air exchange.
Compare `target/meteor-two-temperature/20s-natural.png` with the control
in `target/meteor`. Each capture's `cooling.csv` reports when the gas
and surface separately fall below 2 kW. The [Phase 8 measurements](doc/METEOR_REALISM_PLAN.md#phase-8-measurements)
explain the synthetic threshold and the limits of the wind tunnel comparison.

Both interactive modes use a tracking camera and show elapsed time, height,
dynamic pressure, surface and core temperatures and mass in the title.
Use **P** to pause or resume, **[** and **]** to move one second, **−** and **=** to change rate,
and **R** to return to entry. Reset preserves pause and rate. Add `--paused`
to start at the first sample. Press **L** to switch from studio light to the
nighttime Sun geometry. The scenario fixes Earth and UTC. Run `--land`
separately for the usual landing camera.

The meteor camera uses fixed exposure and Reinhard tone mapping. Add
`--bloom` to either interactive mode for optional bloom. Captures always
disable it. Under `target/meteor`, compare `5s-gas.png`, `optical-gas.png`
and `9s-gas.png` at the same exposure. The [capture guide](doc/METEOR_REALISM_PLAN.md#fixed-exposure-captures)
covers the rock, wake and combined views, natural lighting, extra camera
angles, pose and light CSVs, and linear GPU measurements.

The [bow shock](doc/METEOR_REALISM_PLAN.md#phase-6-flow-and-geometry)
follows the velocity through co-rotating air. Compare `optical-axial-gas.png`
with `optical-downstream-gas.png` to see how the rock blocks the far side
of the luminous layer. Inspect the triangular amber and ivory faces in
`optical-detail.png` and `optical-detail-natural.png` at one fifth of the
tracking range. Speed and density control visibility through synthetic
thresholds.

The [wake](doc/METEOR_REALISM_PLAN.md#phase-7-wake-model) rebuilds the
last 16 ms of gas and cooling grains from the flight history. Optical
power, mass loss rate and airspeed set the [display length](doc/METEOR_REALISM_PLAN.md#wake-length)
in meters behind the trailing pole. See `wake.csv` and compare
`onset-before.png`, `onset-after.png` and `growth.png` as ablation starts.
At peak brightness, `optical-wake.png`, `optical-wide-wake.png` and
`optical-trail-wake.png` show the same instant at 1×, 10× and 50× range.
In `light.csv`, `wake_w`
is power deposited into the wake and `wake_emitted_w` tracks its release.

`peak` still marks maximum dynamic pressure. `optical` marks maximum gas
power. Compare `impact` (first contact), `last` (center crossing),
`strike`, `crown`, `splash`, `fall`, `ripples` and `settled` in `target/meteor`.
Both presets strike open ocean near 1.04° E on the equator.
The [splash](src/meteor/splash.rs) uses flat-shaded sheets, ballistic
droplets and receding foam. The [contact and camera notes](doc/PLAN.md#ocean-impact)
describe the sea-level assumption and the limits of the water model.
Use `impact-scale.png`, `fall-scale.png` and `ripples-scale.png` to
[check the ripple diameters](doc/PLAN.md#ripple-scale) from above.
Each alternating segment in the lower left measures one meter.

The optional [breakup experiment](physics/examples/fragmentation.rs)
runs separately with a positive strength in pascals.

```sh
cargo run -p apsinaut-physics --example fragmentation -- --strength-pa 5000000 > fragments.csv
```

See [Phase 3](doc/PLAN.md#phase-3--bevy-playback-and-optional-fragmentation)
for camera poses, verification results and the split assumptions.

## Sun and simulation time

Earth sessions start at **2026-03-23 03:00 UTC**, at 1×. The camera
starts 18,500 km above 18° W, 14° S on the night side so all three
bodies fit in the initial 1280 × 800 view. The Moon spans about 11
pixels. The window title shows the lighting mode, UTC, simulation rate
and orbit shortcuts. The shortcuts apply in free exploration. The meteor
camera stays with the entry trajectory.

| Key | Action |
| --- | --- |
| **M** | Orbit the Moon at 3,700 km. |
| **S** | Orbit the Sun at 2.85 solar radii above the photosphere. |
| **E** | Orbit Earth at 18,500 km. |
| **Esc** | Stop a descent at the current height. |
| **P** | Pause or resume simulation time. The title shows 0× while paused. |
| **−** / **=** | Decrease or increase the rate through 1×, 10×, 60×, 600×, 3600×, 36000× and 360000×. |
| **[** / **]** | Jump back or forward one hour, including while paused. |
| **L** | Toggle natural sunlight and studio lighting while keeping the clock running at its selected rate. |

Use `--utc` to select an instant and `--paused` to hold the Sun there.
At 60×, one simulated minute passes per second. At 360000×, each second
advances the simulation by 100 hours. The camera, terrain loading
and waves retain their own timing, so you can look around a frozen sunset.

```sh
cargo run -- --utc 2026-03-19T22:47:00Z --paused
cargo run -- --land -43.164 -22.957 --utc 2026-03-20T10:47:00Z
cargo run -- --studio
```

The [clock](src/simulation.rs) accepts RFC 3339 timestamps with an
explicit offset. It counts f64 seconds from 2000-01-01 12:00 UTC with
86,400 seconds per day. The ephemeris and rotation models use TT derived
from the library's leap-second table and approximate TDB by TT.

[Surface rotations](physics/src/frame.rs) use the IAU 2000B model for
Earth with UTC approximating UT1 and zero polar motion. The Moon uses
the pole, prime meridian and periodic terms from
[NAIF PCK 00011](https://naif.jpl.nasa.gov/pub/naif/generic_kernels/pck/pck00011.tpc).

### Seeing the Milky Way

Keep the default Earth camera and start with the Sun behind Earth.
The band of starlight and dust lanes crosses the left side of the frame.

```sh
cargo run -- --utc 2026-06-18T01:00:00Z --paused
```

![The Milky Way and its dust lanes to the left of Earth](docs/milky-way.png)

For comparison, use `--utc 2026-03-23T19:00:00Z`. The bright side of
Earth now fills much of the view. Altair is still visible near the left
edge, slightly below center, but the diffuse band is faint.

The background uses [NASA SVS Deep Star Maps 2020](assets/sky/NOTICE.md).
The [star shader](assets/shaders/stars.wesl) draws 83,470 peaks from the
bright-star layer as points with a Gaussian core. Faint cores span about
one pixel and bright ones about two pixels at half intensity. Even the
brightest halos end at a radius of three screen pixels, including near
the edges of wide views. The diffuse Milky Way uses a separate texture.
Both layers stay fixed in J2000 and omit stellar parallax and proper motion.

### Shared exposure

In natural light the camera composites terrain, atmosphere, the Sun,
corona and star field in linear HDR. A single exposure and Reinhard
tone curve apply to the entire image. A white Lambertian surface facing
the Sun at 1 AU defines unit radiance. Direct illumination follows the
inverse square of the distance to the Sun and accounts for eclipses.
The lunar surface uses the same diffuse response in both orbital views.

The [camera meter](src/lighting/exposure.rs) samples a 16 × 16 grid
over each disk clipped to the viewport. It weights the illuminated
samples by screen area and rejects samples hidden by nearer bodies.
This lets a ten-pixel Moon affect the exposure of a wide view.
Near a surface the meter includes local daylight even if the horizon
tilts out of frame. A large solar disk lowers exposure to show sunspots.

Interactive exposure adapts in real time, including while paused.
The time constants are 0.22 s toward bright scenes and 1.6 s toward
dark scenes. Changing bodies or capturing a frame sets the exposure
directly for reproducibility. Studio lighting and meteor measurements
retain their fixed settings.

The star maps, terrain colors, ambient fill and corona are visual
approximations. The meter estimates diffuse reflectance and caps the
gain at 64×. Night emission and the star maps share that reference.
These choices preserve relative changes without calibrating absolute
luminance or stellar magnitudes. Narrow captures fade out the magnified
Milky Way texture while retaining point sources. Atmospheric extinction
still attenuates the horizon.

### Scale, phases and occultations

The [lighting plugin](src/lighting.rs) subtracts the active center and
observer position in double precision. The GPU receives camera-relative
vectors, physical radii and frame rotations in a shared buffer. The
[distant mesh](src/terrain/lod.rs) uses each solid body's existing LOD2
colors and relief, reduced to 16,000 vertices before face expansion.
It rotates in the active frame and shares the terrain depth buffer.
The [distant terrain shader](assets/shaders/distant.wesl) derives phase
from the light direction at each surface point. The dark side remains opaque.

The [sky shader](assets/shaders/space.wesl) places the background at
infinite depth. Stellar and solid meshes share the same depth buffer and
physical scale. For `--capture-system`, the camera narrows the 42°
vertical field of view to 1.6° for the Sun and Moon or 5° for Earth.
For very distant targets the field narrows to four apparent diameters.
The observer stays in place, so a target behind terrain stays hidden.

Direct illumination uses the projected overlap of a uniform solar disk
and each spherical blocker. The shader multiplies the visible fractions
for multiple blockers, an approximation when their shadows overlap.
Atmospheric scattering uses one eclipse sample
at the midpoint of the visible path. The distant Earth limb is illustrative. The model omits
refraction, light travel time and terrain relief in cast eclipse shadows.

```sh
cargo run -- --capture-system
cargo run -- --body moon --capture-system
cargo run -- --utc 2026-08-12T22:07:00Z --capture-system
cargo test --test system -- --ignored
```

System captures save the home view and one frame per other body in
`target/system`, `target/moon/system` or `target/sun/system`. Natural lighting is the default.
The [GPU check](tests/system.rs) uses the home positions at 1280 × 800.
The dates describe simulated views from orbit.

| Observer and UTC | Observation |
| --- | --- |
| Earth, startup | The Moon has a right-hand crescent. Both distant bodies fit in the wide view. The solar disk spans about 267 pixels in the close-up. |
| Earth, 2026-03-03 03:00 | The nearly full Moon shows maria on both sides of the disk. |
| Earth, 2026-03-03 11:34 | The Moon lies in the umbra. The close-up shows a faint disk even at maximum gain. Atmospheric reddening is absent. |
| Earth, 2026-03-23 19:00 and 2026-06-18 01:00 | With a bright Earth, Altair peaks near 46 on the 8-bit luma scale. Five pixels exceed luma 23. With the Sun hidden in June, the Milky Way fills the left strip and the bright star near (27, 51) covers 12 pixels above luma 90. |
| Wenchang, 2026-03-20 16:47, 42° lens | The coast and water occlude the stars at 2 km on approach. At 1.8 m the stars appear above the horizon and fade toward the water. The same view at noon shows no stellar peaks. |
| Earth, 2026-08-12 22:07 | The Moon obscures part of the Sun. See `target/system/sun.png` after capturing at this instant. |
| Earth, 2026-03-23 01:00 | Earth blocks the view of the Sun. Only terrain and the atmospheric limb are visible. |
| Moon, 2026-03-06 12:00 | Earth appears as a blue crescent. |
| Sun, 2026-03-23 03:00:00 | At 0° E, 6° N and 2.85 radii above the surface, spot groups are visible. Additive blending removed a dark rectangle around the corona. The system captures resolve Earth and the Moon separately. |
| Sun, same time, 42° lens | At 80° E, 20° S and 2.4 radii above the surface, the disk has a clean edge against the corona. At 45° W, 85° N and 3.6 radii, the corona continues around the pole. At the home angles and 0.78 radii, individual facets fill the frame. |
| Sun, 2026-03-23 03:00:12 | Facet brightness and streamers change at the same camera pose. Repeating the initial timestamp reproduces the initial disk. |

### Orbit switching check

At 2026-03-23 03:00 UTC, paused at 1280 × 800 with the 42° lens, a
render check sent **M**, **S**, then **E** in one session. Seven inward
wheel steps after each switch brought the camera to 1,389 km above the
Moon, 1.07 solar radii above the photosphere and 6,943 km above Earth.
Each disk grew in place. A second **M** followed by a full zoom to 1.8 m
showed the dark lunar horizon at 0° E, 5° N. Both returns to Earth and the
second lunar orbit reproduced the respective initial frames pixel for
pixel. See [lunar verification](#lunar-verification) for the intermediate
approach heights under studio lighting.

### Reproducing daylight checks

```sh
cargo run -- --capture-daylight
cargo test --test daylight -- --ignored --nocapture
```

Both commands write 20 frames to `target/daylight` with the shared terrain renderer,
a 1280 × 800 target, 42° vertical field of view and waves held at zero.
Each view samples March 19 at 22:47 and March 20 at 04:47, 10:47 and
16:47 UTC in 2026. The names dawn, noon, dusk and night refer to Wenchang.
The four timestamps are fixed for this check. Other terrain captures
except `--capture-system` and `--capture-aurora` default to studio mode. Outside the fixed meteor
sequence, pass `--utc` to freeze
natural lighting at a chosen instant throughout a capture.

| View | Camera and observations |
| --- | --- |
| Globe | 23° E, 19° N at 14,800 km. The terminator crosses Africa while the camera stays fixed. |
| Orbit | 110.95113° E, 19.60392° N at 400 km. The illuminated sides of Hainan ridges reverse between dawn and dusk. |
| Approach | Same site at 2 km. The bay and shoreline dim together at dusk. |
| Landed | Same site at 1.8 m, bearing 90°, pitch −2°. The solar disk and warm water reflection appear at dawn. Sunset is behind the camera. |
| Ascent | First acceptance pose at 8 m. The shore brightens at dawn and the sky shows stars at night. |

The fixed-camera checks passed with shared exposure. At Wenchang the
dawn disk appeared above the water and the noon coastline was bright at
400 km and 2 km. The offline fixture used overview terrain outside its
cached tiles. At Copernicus (20.08° W, 9.62° N, 2026-03-06 12:00 UTC),
the rim and slopes remained visible at 400 km and 2 km and the sky
was dark above the sunlit slope at touchdown. Metering the sphere alone
initially washed out this slope. Including local sunlight in the meter
restored the facets at 1.8 m.

The test compares broad brightness ranges across times. In `globe-dusk`
it also checks the Atlantic west of Africa, where gray haze used to
outline the ocean triangles. It does not validate absolute luminance.
Single scattering leaves a dark band near the antisolar horizon at dusk.
At touchdown the daylight check detects stars over the water at night
and verifies that they disappear at noon.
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

The descent lasts 16 seconds plus any wait for local data. It holds at 400 km
until the native footprint has loaded or fallen back. The descent overlaps
the fade and any remaining overview reads. The title shows signed coordinates, data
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

- Below 650 km the loader prioritizes cells within 8.5 km of the target,
  then fills in the surrounding overviews. A region contains up to 12 cells
  loaded three at a time. HTTP range requests fetch the TIFF directory,
  coarsest overview and compressed blocks near the target. Overlapping
  regions share decoded tiles when all required native blocks are present.
  Each region has a 25-second network budget. A superseded worker stops
  scheduling reads. One retiring batch can finish alongside the active one.
- During sustained motion the loader extrapolates the Earth-fixed subpoint
  by two seconds, limited to 2.4 km. It requests a region when the current
  or predicted point leaves the 2.5 km refresh radius. Speeds above 10 km/s
  are treated as camera jumps and suspend new requests until motion slows.
  A result more than 4 km away cannot replace the active terrain. Slow
  peripheral reads yield to the next local request.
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
  0.85 seconds or 2 km of travel, whichever comes first at constant speed.
  The wider ETOPO surface fades into the base mesh between
  300 and 600 km from the selected point. The entire layer fades in as
  the camera descends from 650 to 400 km. These rules apply everywhere,
  including along test trajectories.

### Preparing terrain for offline use

Run these commands from the project root. The first two run without a
window or GPU. The estimator reads a 16 KiB TIFF header per uncached cell.
The preparation command downloads missing compressed ranges, then reads
and decodes them with HTTP disabled. Both report logical bytes before
filesystem allocation, with shared ranges counted once.

```sh
cargo build
target/debug/apsinaut --terrain-size 110.95113 19.60392
target/debug/apsinaut --prepare-terrain 110.95113 19.60392
target/debug/apsinaut --offline --prepare-terrain 110.95113 19.60392
target/debug/apsinaut --offline --land 110.95113 19.60392
```

The default cache is `target/dem`. For storage that survives `cargo clean`,
set `APSINAUT_DEM_CACHE` to the same directory during preparation and
flight. The application flag `--offline` and `APSINAUT_OFFLINE=1` both
disable terrain HTTP requests. Cargo's own offline option only controls
dependency downloads. Preparation exits with an error on a missing or
undecodable required range. Interactive flight can still fall back to
the packaged overview.

Pass additional longitude/latitude pairs in degrees for multiple sites.
The planner uses the renderer's footprint at each supplied point, with
GLO-30 where listed and GLO-90 elsewhere. It does not fill gaps between
waypoints. For a return trajectory, include the projected track and
possible diversion sites. Allow extra coverage for cross-track motion
and the 2.4 km prefetch lead.

| Coverage | Storage | Basis |
| --- | ---: | --- |
| Embedded Earth mesh, ETOPO overview and coverage index | 8.62 MiB | Already in the executable |
| Wenchang, 110.95113° E, 19.60392° N | 2.84 MiB | Verified offline, seven tiles |
| Rio, 43.164° W, 22.957° S | 5.37 MiB | Ten tiles |
| Everest, 86.925° E, 27.9881° N | 15.43 MiB | Twelve tiles |
| 100 km / 500 km east from 105° E, 42.2° N | 26.13 / 84.58 MiB | Sampled every 2 km along the parallel, including both ends |
| Global GLO-90 source rasters | 66.18 GiB | 26,475 complete GeoTIFFs |
| Global GLO-30 Public with GLO-90 filling gaps | 548.79 GiB | 26,450 plus 25 complete GeoTIFFs |

Site and track sizes use compressed byte counts from the TIFF directories.
The global rows are source storage comparisons. The runtime consumes the
range cache, so copying whole TIFFs into that directory will not enable
offline loading. Totals were measured on 2026-12-19 using the
[AWS Copernicus DEM 2021 buckets](https://registry.opendata.aws/copernicus-dem/).
For each cell listed in `coverage.bin`, sum the S3 object size of
`<tile>/<tile>.tif` at the chosen resolution, excluding auxiliary files,
previews and metadata. The two totals are 71,064,817,393 and
589,253,929,212 bytes respectively. Keep the [terrain notices](assets/earth/NOTICE.md)
with rendered views.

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
glints. Solar elevation controls sky fill. In studio
mode the light follows the camera to keep the selected region illuminated.

The runtime integrates 24 view intervals and 8 solar intervals.

### Earth's auroras

With natural lighting, look toward either pole on the night side. The
[aurora shader](assets/shaders/aurora.wesl) draws two moving ovals around
the [2025 IGRF-14 geomagnetic axis](https://www.geomag.bgs.ac.uk/education/poles.html).
The renderer uses 80.85° N, 72.76° W on the spherical Earth for the north
pole of the dipole and holds it fixed at all dates. The curtains are
procedural. Their shape and brightness follow the simulation clock, with
no live space weather input. **P** freezes them and **L** switches to
studio lighting, which hides them.

The emission layer spans 100–310 km. Local twists let the curtain double
back on itself. Bright folds have a narrow yellow-green base and a softer
upper fringe whose red intensity varies along the arc. The colors follow
[NASA's guide to aurora colors](https://science.nasa.gov/sun/auroras/).
The [lighting system](src/lighting.rs) combines a six-hour cycle and a
90-minute pulse into a synthetic activity level from 0 to 1. Higher
activity brightens the arcs and moves them toward the equator. These
cycles are illustrative and do not predict geomagnetic storms.

The [atmosphere shader](assets/shaders/atmosphere.wesl) integrates
[night airglow](https://science.nasa.gov/earth/earth-observatory/airglow-over-the-indian-ocean-147367/)
separately from auroras. Warm emission peaks at 87.5 km and green at
95 km. Grazing rays cross more of both layers, tracing a thin arc even
in gaps between curtains. Terrain clips the ray, intervening air
attenuates the light and local daylight hides the emissions. Neither
effect changes terrain, collisions or flight dynamics.

```sh
cargo run -- --offline --capture-aurora
cargo test --test aurora -- --ignored
```

The capture writes five 1280 × 800 views to `target/aurora` at a 42°
vertical field of view. All cameras are at 55° W. The default UTC is
2026-03-23 03:00. Pass `--utc` to repeat the views at another time.

| View | Camera and observations |
| --- | --- |
| North and south | Looking down at 61° N and 77° S from 2,400 km, folded arcs cross the dark terrain in both hemispheres. |
| Limb | At 43° N and 400 km, looking north 19° below horizontal, gaps in the green curtains reveal a fainter airglow arc. |
| Approach and landed | At 57° N, looking north 11° above horizontal at 2 km and 16° at 1.8 m, the curtains stay above the sea horizon. |

The original limb view showed a nearly continuous band. With the same
camera and UTC the fraction of columns containing bright green pixels
fell from 94% to 57% using the [GPU test](tests/aurora.rs) color thresholds.
Closer sample spacing reduced striping near the tangent. Compare
2026-03-23 at 02:30 and 03:30 UTC to see the oval expand and the northern
curtains rise from the horizon. At 15:00 UTC the ground view has no
visible curtains. The [ISS limb](https://science.nasa.gov/earth/earth-observatory/lights-on-and-over-the-southern-horizon-90507/)
and [folded arc](https://science.nasa.gov/earth/earth-observatory/aurora-australis-observed-from-the-international-space-station-44348/)
photos informed shape and layering. Exposure remains artistic.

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

For Earth the [baker](tools/build_lod.py) starts with 115,705 vertices and 231,406
triangles on a single closed sphere. It records 113,237 reversible edge
collapses. Each round picks nonadjacent vertices, rejects inverted or
narrow replacement triangles and only moves coast vertices along the
shore. A collapse removes the pair of incident faces. Every other face
keeps its color and uses the surviving vertex.

The [runtime](src/terrain/lod.rs) uses camera distance to each source vertex,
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

[Patch ownership](src/terrain/lod/patches.rs) uses Cartesian bins of width
750 km. Above the streaming threshold the renderer groups faces into
2,500 km bins to reduce draw calls. The face IDs, collapse decisions
and shared edge samples are independent of partition size. Bounds include
possible collapse survivors and a margin for terrain displacement.
Horizon and view-cone rejection leave the contact patch available even
when the observer looks away from the ground.

Every visible patch retains its mesh while its surviving triangles,
positions, morphs, active detail parameters and DEM revision are unchanged.
Below Earth's 46 m spacing floor (about 1,353 m AGL), streaming terrain
uses a shared selection point for up to 128 m of lateral travel. The
observer stays within the 575 m disk of finest spacing. The ground ray
tracks the actual subpoint against the cached, displaced triangles.
On the Moon the corresponding limits are 25 m AGL, 3 m of lateral
travel and a 12 m radius of finest spacing.
The CPU still selects global collapses on a moving frame. Only changed
patches undergo vertex expansion and upload. All patches share an
origin fixed to the active body. The CPU subtracts that origin from vertices in
f64 and computes its offset from the observer in f64 before narrowing to
Bevy's f32 uniforms. A vertical zoom can move the eye without re-uploading
unchanged terrain. A lateral rebase updates all visible patches together.
One render unit is one body radius. Simulation coordinates stay unchanged.

`globe.bin` is little-endian. The `LOD2` header contains two u32 counts
(vertices and operations) and two f32 values (minimum focal length and
distance multiplier). Each vertex stores f32 longitude and latitude in
radians and i16 height in meters. The 2N − 4 face records store RGB and
a water flag as four bytes, followed by triples of u32 vertex indices.
Each collapse stores two u32 vertex indices and one f32 error scale in meters.

### Terrain relief

In Earth orbit the renderer adds up to 50% of a vertex's elevation along its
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

The camera tests scroll from the Earth and Moon home views to 1.8 m and
back out with a manually tilted view. The rotation stays identical at each
step. At Everest (86.925° E, 27.9881° N), scrolling halfway through descent
keeps the intermediate angle. Pressing **G** again restores the transition
from 400 km to touchdown. At Copernicus (20.08° W, 9.62° N), scrolling up
from touchdown retains the view above the slope.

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

### Near-ground descent checks

Run the scheduler test without a renderer. The timing probe uses the pinned
Wenchang fixture from the ascent test and requires Python 3 on the first
and subsequent runs.

```sh
cargo test --bin apsinaut ground_track
cargo test --bin apsinaut descent_cost -- --ignored --nocapture
```

The scheduler test crosses 180° at 66.25° N for 12 seconds at 60 Hz. With
the first region resident and each synthetic response delayed by 150 ms,
ground speeds of 300, 1,500 and 7,800 m/s kept both sides of each fade
within 4 km of their centers. The test assumes a constant course and
available tiles. A cold network request can exceed the lead time. At
7,800 m/s the 2.4 km lookahead reaches only about 0.31 seconds ahead.

The probe starts at 110.95113° E, 19.60392° N, looking straight down with
a 1,042 px focal length and a 0.65 rad culling half-angle. Each row covers
120 updates after the first mesh, over two seconds of eastward travel.
Times measure CPU terrain selection and mesh generation with a loaded DEM.
They exclude network, GPU submission and presentation. One Apple M4
development run loaded the cached GLO-30 region in 26 ms, down from 76 ms.

| Start height | East / down (m/s) | Median before → after (ms) | After p95 / max (ms) | Mean vertices submitted before → after |
| --- | --- | --- | --- | --- |
| 12 km | 1,500 / 500 | 6.42 → 6.16 | 6.60 / 7.01 | 115,251 → 115,251 |
| 1,200 m | 300 / 100 | 8.28 → 0.50 | 0.82 / 8.20 | 154,136 → 5,138 |
| 60 m | 12 / 8 | 8.30 → 0.45 | 0.54 / 0.80 | 154,064 → 0 |
| 1,200 m | 0 / 100 | 7.17 → 0.35 | 0.42 / 0.62 | 130,611 → 0 |

Rebasing still causes occasional full uploads. The 12 km pass remains
above the reuse threshold. A separate synthetic slope check traverses
240 m near the date line, including a rebase, with rendered clearance
within 1 mm of the requested height. The Wenchang noon captures at 400 km,
2 km and 1.8 m showed no visible gaps. The coastline retains angular edges
on approach.
