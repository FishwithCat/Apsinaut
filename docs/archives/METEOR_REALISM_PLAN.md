# Meteor light, wake and cooling

**Status** — Phases 4–8 are implemented. The [Phase 3 flight](PLAN.md)
now drives separate graybody, gas and wake signals at fixed exposure.
Phase 8 adds opt-in surface and core cooling. This is a physically
motivated visualization without observational calibration.
The [amber renderer](#amber-rendering) supersedes the original surface
shading, shock discretization and near-field disks. The phase measurements
below describe the versions tested at each milestone.

The tracking camera should show a cold, faceted body entering the atmosphere,
a compact luminous region forming around its leading face, a wake that fades
behind it and a decelerating remnant with diminishing surface emission.
Keep the low-poly silhouette and restrained palette. Let exposure and
occlusion determine when the rock is visible through the gas.

**First deliverable** — Produce a headless light curve for the unchanged
Phase 3 flight. Then compare old and new renders at fixed exposure. Change
the thermal solver last so that the first visual comparisons use identical
positions, radii and masses.

## Reusing the entry effects

The [shared renderer](../src/atmospheric_effects.rs) draws an additive
bow shock and a fading wake for each entity with `AtmosphericEffects`.
The [meteor adapter](../src/meteor/effects.rs) assigns 75% of the optical
proxy to the head and 25% to the wake. It scales the wake power thresholds
by that same fraction. The rock, its graybody surface, the splash,
the tracking camera and the replay clock stay in the meteor scene.

To add another source, implement `FlightHistory` on its trajectory type.
Provide interpolated samples and the original accepted segments with stable
indices. Retain at least the longer of the 0.5 s profile window and the
configured parcel lifetime, plus bracketing samples. Clamp reads before
birth to the first sample. Use seconds since the trajectory's own epoch,
body-fixed positions in meters and air-relative velocities in m/s in the
same axes. The origin is the active planet center, with +Y north, +Z at
zero longitude on the equator and +X at 90° east.

Attach `AtmosphericEffects::default()` to the source. In a producer system
ordered before `DrawAtmosphericEffects` in `Update`, replace the component
when the interpolated time, trajectory or settings change.

```rust
*effects = AtmosphericEffects::sample(history, elapsed_s, config);
```

Supply independent head and wake powers in watts. Set `config.shock` or
`config.wake` to `None` to disable a layer. A non-ablating vehicle can set
mass loss and ejecta power to zero, disable grains and tune `glow_m` and
`glow_power_w` for its gas wake. The [material systems](../src/atmospheric_effects/material.rs)
create two children with the source's initial render layers. Only the
static cap mesh is shared. Removing the component releases both draws.
Camera motion rebuilds camera-relative geometry from the same deposits.

The current envelope follows the air-relative velocity and uses one
reference radius. Its shoulder shape, palette and cooling times still
describe the amber effect. An asymmetric heat shield at angle of attack
will need a body attitude and a different envelope. The renderer supplies
no lift, ablation physics or calibrated plasma emission.

### Shared renderer verification

Run `cargo test --bin apsinaut atmospheric_effects` for deposit energy,
replay, LOD and entity isolation. Two synthetic tracks at 50 km altitude
use perpendicular air-relative velocities of 7,800 and 4,500 m/s and a
fixed camera 20 m above the first track. The test changes one source's
layers at the same instant, removes its component, moves the camera and
despawns the other source. A separate check changes the glow length
without ablation and disables grains during mass loss.

Run `cargo test --test meteor --test moon -- --ignored --test-threads=1`
for fixed GPU views. Against the pre-extraction build at `942b88c`, both
meteor thermal models produced identical bytes in all 136 CSVs and 121
of 122 PNGs. In the remaining default `optical-wide-natural` frame
(6.65625 s, 10× range, 42° vertical field of view), the red channel at
(384, 142) changed from 129 to 128. The isolated wake matched exactly.
With no sources, the 13 lunar globe and landing images matched the
previous local captures, including orbit, approach and touchdown at
20.08° W, 9.62° N. Bevy logged unresolved atmosphere imports at lunar
startup. The fixed views showed no visible regression.

## Amber rendering

The game uses a stylized palette at the same fixed exposure. The renderer
reads the existing light and flight history. Color, geometry and apparent
brightness are artistic choices. The watts in the CSVs still refer to the
underlying model before these effects.

- The [rock](../src/meteor.rs) varies from 84% to 100% of the simulated
  radius at its vertices. Its flat faces have stable mineral shades.
  The [material](../assets/shaders/meteor.wesl) grades graybody emission
  toward orange on windward faces. As shock visibility falls, the surface
  returns to a residual glow governed by temperature.
- The [shock](../src/atmospheric_effects/shock.rs) retains the Phase 6 flow, gap and
  thickness. Four sheets each use six octagonal rings at intervals of
  0.48 rock radii. Adjacent rings turn by half a side (π/8 radians).
  Each triangle uses a single flow-frame normal and an emission weight
  sampled at its centroid. For normalized transverse distance `s`, the
  radial factor is `exp(−1.95 s²)`. The steeper falloff keeps the broad
  outer faces translucent over the rock. Two amber sheets lead into an
  ivory crest and copper rim.
- The [near wake](../src/atmospheric_effects/wake/mesh.rs) groups gas by age into
  100 µs intervals. Each section uses the duration-weighted center and
  expanding radius. Its brightness uses the power per 100 µs of release
  divided by radius squared and a 50 MW/m² display scale. Three seven-sided
  shells form a gold core, amber mantle and copper edge. The youngest
  interval spans several rock radii at peak speed. Four cross sections
  resolve the turn from the shock flanks around the shoulders to the
  trailing pole and a short neck. At the pole their nominal radii are
  0.49, 0.93 and 1.34 rock radii. They contract to 0.31, 0.61 and 0.90
  before rejoining the expanding history. The neck extends at most 1.3
  rock radii behind the pole and shortens as the body slows. A view-angle
  weight brightens the limbs while preserving the opaque rock at center.
  These ratios describe the mesh and have no observational calibration.
  The [tip](#wake-length) breaks into wisps that move with simulation time.
  Grains form pointed streaks along their own velocities.
- Between 120 and 300 rock radii from the center, the shells and grains
  crossfade linearly to the Phase 7 disks with a warm tint. This limits
  gaps in the distant trail. The two representations share deposit history
  and decay, but their projected intensity depends on viewing angle.

### Wake length

The [display profile](../src/atmospheric_effects/wake/profile.rs) measures distance
from the trailing pole along the axis opposite air-relative motion.
Drag alone produces a short glow. Ablation adds a plume proportional
to the square root of optical power times mass loss rate. Airspeed
scales both terms. The renderer averages `ln(1 + length_m)` over the
preceding 0.5 s and converts back to meters. A shorter 125 ms average
softens sudden increases in brightness and grain emission. Both windows
use simulated time so a seek reproduces the same plume.

For the synthetic 1 m body the display limit is the smaller of 200 m
and 75% of the distance traveled at the current airspeed in 16 ms.
The [parcel history](#phase-7-wake-model) and deposited energy are unchanged.
The shells taper from 32% of the display length and fade from 46%.
The copper edge ends at 84%, the amber mantle at 93% and the gold
core at 100%. Short wakes interpolate between gas sections to resolve
the gaps. The distant disks shrink and dim along the same path.
`wake.csv` records the inputs and `display_length_m` before exposure
and occlusion. Dim wisps can vanish from view sooner.

### Amber verification

Use the baseline Earth entry below and repeat with `--two-temperature`.
The 1280 × 800 side pose uses a 42° vertical field of view, 0 EV, Reinhard
and no bloom. The uniform gas maxima at 5 s, 6.65625 s and 9 s were 188,
252 and 125 sRGB codes. At the two-temperature peak (6.6875 s), the
rock remained visible behind the bright crest with zero clipped pixels.
The wake broke into faint bands by 9 s. In natural light the central red
code fell from 140 at 12 s to zero at 20 s. Both models reproduced their
pre-change `light.csv` byte for byte at the 1/128 s physics step.

Inspect the planes in `optical-detail.png` and `optical-detail-natural.png`.
These poses rotate the side offset by 25° about local up, scale the range
to one fifth and center the rock. The standard tracking camera is unchanged.
In the uniform axial gas pass the blue codes at (632, 394) and (648, 405)
were 131 and 239, compared with 237 at both pixels before flat shading.
The first faceted pass made the near flank as bright as the underlying
rock at the side-view center. After adjusting the falloff their red codes
were 114 and 153. Isolated rock and wake peak images matched the previous
amber version byte for byte in both thermal models at that milestone.

The first pass dimmed the uniform remnant too much as the shock vanished.
Blending out the directional shading restored the late studio red code
to 168. Compressing grain highlights removed the clipped pixels in the
uniform side view at optical peak. The separate sea-level landing camera
at 1.035° E, 0° N reproduced the original images at 400 km, 10 km and
1.8 m byte for byte.

### Wake root verification

At the two-temperature optical peak, sample perpendicular to the projected
path in `optical-wake.png`. Count pixels above 40 red sRGB codes on black.
At 30 px behind the center, the wake widened from 42 to 84 px around a
56 px rock. It narrowed to 57 px at 80 px downstream and expanded to
79 px at 160 px. The center remained occluded. At 9 s the faint root
still joined the separated streaks. Both thermal models retained identical
light CSVs, isolated rock and shock images, and 10× and 50× wake images.
The separate landing check at 1.035° E, 0° N showed open water at 400 km
and 10 km and a clear horizon at 1.8 m with no meteor geometry.

### Wake length verification

At the same side pose, compare `onset-before.png` and `onset-after.png`
one physics step either side of the first positive mass loss sample.
`growth.png` follows 0.4 s after that sample. Each has a `-wake` pass.
The two-temperature display length grew from 0.566 m to 0.624 m over
the two steps and reached about 4.2 m in the growth shot. The uniform
model already had a stronger glow and grew from 5.81 m to 6.51 m over
the two steps. Both plumes reached the 200 m cap at optical peak.
At 9 s they measured 4.04 m and 3.48 m respectively. Both wake passes
were dark by 12 s.

The first close view smeared the gaps between adjacent facets. Sampling
emission at each facet's axial midpoint left a detached, narrowing wisp
in the growth shot. At 50× range the uniform `optical-trail-wake.png`
retained a continuous core with a dim wisp beyond a gap. Both models
reproduced the previous `light.csv` byte for byte. The sea-level landing
images at 1.035° E, 0° N also matched the wake root check byte for byte,
including orbit, approach and touchdown.

## Baseline and evidence

Use the [synthetic Earth case](PLAN.md#reproducible-starting-case) at
2026-03-23 03:00 UTC, 0° E, 0° N, 120 km, 20 km/s eastward at 45° below
horizontal. Keep the 1 m sphere, exponential atmosphere, ablation and
1/128 s RK4 step. The first command reproduces the flight. The second now captures the
uniform control rendering of that flight.

```sh
cargo run -p apsinaut-physics --example meteor_entry > entry.csv
cargo run -- --offline --capture-meteor
```

The Phase 3 mapping clamped the square root of heat flux
divided by 1 GW/m² to one. In the 4,865-row run, **553 consecutive samples**
from 4.828125 through 9.140625 s shared the maximum gas intensity parameter.
The original shader added a radial halo and a
sinusoidally displaced ribbon. The uniform body still reads 1,948 K at the
37.995126 s sphere crossing, when airspeed is just 140 m/s.

| Quantity from the baseline | Sampled peak time (s) | Peak |
| --- | ---: | ---: |
| Kinetic power proxy defined below | 6.656250 | 215.95 GW |
| Power absorbed by the rock | 6.796875 | 7.735 GW |
| Local heat flux | 7.140625 | 15.137 GW/m² |
| Dynamic pressure | 7.406250 | 10.776 MPa |

These are numerical reference points for one synthetic flight. None
establishes the time, color or intensity of peak observed light.

## Phase 4 — Derive a light curve from telemetry

- [x] Add a pure diagnostic to [apsinaut-physics](../physics/src/meteor_entry/light.rs).
  Use co-rotating airspeed `v` (m/s), drag acceleration magnitude `a`
  (m/s²), remaining mass `m` (kg) and positive mass loss rate `μ` (kg/s).
  Compute in f64 at each accepted sample.

  ```text
  drag_power_w       = m × a × v
  ejecta_power_w     = 0.5 × μ × v²
  loss_proxy_w       = drag_power_w + ejecta_power_w
  optical_proxy_w    = τ × loss_proxy_w
  ```

  The second term counts kinetic energy leaving the surviving body.
  Ejecta may carry it downstream before radiating. Exclude gravitational
  work and Earth's translation. Neither diagnostic removes energy again
  from the integrator.
- [x] Start with constant dimensionless efficiency `τ` for relative curves.
  Use `τ = 1` only as a normalization test. Document the passband, source,
  uncertainties and applicable speeds before selecting a physical efficiency.
  Compare a velocity-dependent alternative and give it a continuous low-speed
  falloff. [Fireball observations](https://academic.oup.com/mnras/article/508/4/5716/6400106)
  illustrate the uncertainty in inferring efficiency from light curves.
- [x] Add an opt-in CSV export preserving the existing example's default
  columns. Report the terms above, efficiency, integrated optical energy
  (J), peak time and height. Use actual sample intervals through the final
  partial step. Carry the same data into [playback](../src/simulation/entry.rs).

**Acceptance** — Zero airspeed gives zero kinetic power. With no mass
loss, recover drag force times speed. Bound `τ` to [0, 1] and reject
nonfinite inputs. Allow 1e−12 relative error for algebraic roundoff in
nonzero fixtures. At constant efficiency the baseline peak should be within
one step of 6.65625 s and 0.1% of 215.95 GW before scaling. At 9 s the
proxy is about 2.71 GW. Preserve that decline before tone mapping.
Compare 1/128 and 1/256 s at common times and report peak and integrated
energy changes. Investigate differences above 1% before tuning exposure.

### Reproducing the light curves

```sh
cargo run -p apsinaut-physics --example meteor_entry -- --light-curve > light.csv
cargo run -p apsinaut-physics --example meteor_entry -- --light-curve=speed > speed.csv
cargo test -p apsinaut-physics light_curve_convergence -- --nocapture
```

The constant curve and playback use `τ = 0.01`. The speed comparison uses
`τ(v) = 0.01 × v² / (v² + (10,000 m/s)²)`. The 1% scale makes the
arithmetic easy to check. The half-efficiency speed lies near the middle
of this flight's airspeed range and gives a smooth quadratic falloff at
low speeds. Both choices are synthetic. No passband, observational fit,
uncertainty bounds or physical range of validity have been established.

Each export keeps the original 14 fields and appends the four power terms,
efficiency, cumulative optical energy in joules and the time and height of
the earliest optical maximum so far. The last row and stderr summarize the
flight. The trapezoidal integral starts at zero and includes the final
0.002938092 s interval. Playback interpolates power linearly, integrating
only to the playhead. Rewinding restores the integral and sampled peak
from the retained history.

### Phase 4 measurements

At 6.65625 s the drag and ejecta terms were 75.784 and 140.168 GW,
giving **215.952 GW** before scaling. The sum fell to **2.707 GW** at
9 s. The two optical proxies then measured 27.073 and 3.944 MW respectively
for the constant and speed-dependent models.

| Efficiency | Step (s) | Optical peak (s) | Height (m) | Peak (MW) | Final energy (MJ) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Constant | 1/128 | 6.656250 | 27,506.536 | 2,159.522694 | 3,354.634 |
| Constant | 1/256 | 6.656250 | 27,506.535 | 2,159.522797 | 3,356.595 |
| Speed-dependent | 1/128 | 6.609375 | 28,082.056 | 1,617.936278 | 2,368.568 |
| Speed-dependent | 1/256 | 6.61328125 | 28,033.885 | 1,617.937600 | 2,370.097 |

Relative to the finer run, the coarse peaks were lower by 0.00000477%
and 0.00008175%, and the final energies by 0.05843% and 0.06450%.
At common times the largest relative power differences were 1.28 × 10⁻⁷
and 1.70 × 10⁻⁷. The largest cumulative differences were 1.969 and
1.535 MJ. The abrupt onset of mass loss makes the integral sensitive to
the first sample above the ablation threshold.

The default CSV matched all 4,865 Phase 3 rows byte for byte. Live and
recorded points agreed at all five clock rates, including after a rewind.
The [Phase 3 studio captures](PLAN.md#fixed-camera-observations) at entry,
peak **dynamic pressure** and crossing produced identical PNG and pose CSV
files before and after the change. The separate landing camera at 1.035° E,
0° N showed open ocean at 400 km and 10 km and a clear horizon at 1.8 m.

## Phase 5 — Separate rock, gas and camera exposure

- [x] Give the opaque rock separate reflected light and surface emission.
  For the first comparison use the existing uniform temperature as a
  provisional surface value. Integrate a graybody spectrum over documented
  visible bands or tabulate an equivalent linear RGB approximation. Keep
  net radiative cooling in the thermal solver.
- [x] Represent excited atmospheric gas and ablated vapor separately from
  the rock. [Meteor spectra](https://academic.oup.com/mnrasl/article/382/1/L67/1041508)
  include line emission. Use a documented illustrative gas palette until
  composition and spectral response are constrained. Avoid assigning gas
  color from rock temperature.
- [x] Define whether efficiency describes total visible light or gas alone.
  For a total-light fit, subtract the surface contribution in the same
  band before distributing the nonnegative remainder between head and wake.
  Report cases where the surface alone exceeds the estimate. A hot rock
  may continue to radiate after aerodynamic emission ends.
- [x] Add a meteor-only HDR path in [the camera](../src/view.rs). Accumulate
  linear light, apply fixed exposure and a documented tone curve, then
  encode the screenshot. Make bloom optional. Record exposure and provide
  separate rock, gas, wake and combined views with bloom disabled.

**Acceptance** — On a dark background, doubling a test emitter's power
should double its pre-tone-map signal within 1% at fixed pose and area,
allowing for GPU precision. The 5 s, 6.65625 s and 9 s gas-only images
must remain distinguishable at one exposure. Record linear intensities
and clipped pixel counts. Confirm that disabling bloom preserves the
bright leading region and that other scene cameras keep their settings.

### Phase 5 light sources

The [display model](../src/meteor/emission.rs) integrates hemispherical
graybody exitance at 1 nm midpoints. With wavelength λ in meters, each
band sums `2π ε h c² Δλ / (λ⁵ expm1(hc / (λ k T)))` in W/m². The three
rectangular responses are 600–700 nm for red, 500–600 nm for green and
400–500 nm for blue. The uniform temperature and emissivity of 0.9 come
from the thermal model. At 2,000 K the bands give 4,618.46, 1,480.73 and
248.50 W/m². Multiplying their sum by 4πr² gives `surface_w`. The thermal
solver still handles net cooling over all wavelengths.

The [opaque material](../assets/shaders/meteor.wesl) adds diffuse reflection
to these bands divided by 5,000 W/m². Studio mode uses a fixed key and fill.
Natural mode uses the Sun direction with an Earth-sphere shadow test.
Emission persists in shadow. The band responses and display scale are
illustrative and do not model a calibrated RGB sensor.

**The 1% efficiency covers gas alone**, including ablated vapor. The head
receives 75% of the optical proxy and the wake receives 25%. Through
Phase 6 each used 50 MW per unit of linear amplitude before spatial
weighting. Phase 7 distributes wake energy over time and area. The linear
RGB palette interpolates from atmospheric blue (0.48, 0.74, 1.0) to
amber vapor (1.0, 0.46, 0.14) using ejecta power divided by summed kinetic
loss. These colors and the split are synthetic. Neither the surface nor
the gas has been fitted to a measured spectrum. The two display scales
are independent, so pixel sums cannot be interpreted as watts.

The surface first exceeds the gas estimate at 33.0390625 s. At crossing
the respective powers are 3,368 and 3,048 W. Both remain in the exported
curve. There is no total-light budget from which to deduct the surface.

### Fixed-exposure captures

Run `cargo run -- --offline --capture-meteor`. The [capture sequence](../src/capture/meteor.rs)
writes PNG and pose CSV pairs through [splashdown](PLAN.md#ocean-impact),
plus `light.csv` and four linear GPU readbacks to `target/meteor`.
Ordinary cameras retain their previous settings. Meteor cameras accumulate opaque and additive
light in linear RGBA16F. Bevy applies a fixed 0 EV adjustment (gain 1),
per-channel Reinhard `x / (1 + x)`, then sRGB encoding. Dithering and
bloom are off. Add `--bloom` to `--meteor` or `--meteor-live` to enable
Bevy's natural bloom preset interactively.

- The side views use the [Phase 3 pose](PLAN.md#fixed-camera-observations).
  The labels are `entry`, `5s`, `optical`, `peak`, `9s`, `12s`, `20s`,
  `late` and `last`. The two peaks use the sampled optical and dynamic
  pressure maxima respectively. The last intact view is at 37.9921875 s,
  with the center 0.399 m above the reference sphere.
- The plain name is the combined studio view. The `-natural` suffix selects
  simulated sunlight. Before crossing, `-rock`, `-gas` and `-wake` isolate
  each source on black. The rock still writes depth in the two gas passes.
  Pose CSV powers describe the sources before isolation. A clipped pixel
  has at least one encoded RGB channel equal to 255.
- At the optical peak, `-oblique` rotates the eye 45° around local up,
  `-axial` looks from 2° off the upstream direction at the same
  nominal range and `-wide` multiplies the side offset by ten. These views
  also have natural variants. Phase 6 uses the instantaneous air-relative
  velocity for the axial pose and adds three isolated gas views described
  below. Phase 7 adds two wake-only poses at ten and fifty times the
  side offset. All use 1280 × 800 and a 42° vertical FOV.
- The `-linear.csv` probes repeat the isolated gas poses on a floating-point
  target with tone mapping bypassed. They measure the maximum RGB channel
  and the sum of RGB across the image after depth testing and MSAA resolve.

### Phase 5 measurements with the planar head

| Gas-only time (s) | Linear maximum | Linear RGB sum | Peak sRGB code | Clipped pixels |
| ---: | ---: | ---: | ---: | ---: |
| 5 | 1.558594 | 5,736.65 | 205 | 0 |
| 6.65625 | 26.468750 | 76,674.89 | 251 | 0 |
| 9 | 0.372070 | 357.14 | 142 | 0 |

At the same optical-peak pose and area, doubling power gave a maximum of
52.9375 and a sum of 153,349.78. Both ratios were within 0.00001% of two.
The [GPU check](../tests/meteor.rs) also compares the encoded peaks with
the tone curve, allowing two 8-bit codes for GPU rounding.

At peak dynamic pressure the old studio render had 11,307 clipped pixels
and the new render had zero at unit gain. The body remained visible
inside the bright leading region with bloom off. The side and oblique
views showed a fading wake, and the wide view exposed its short extent.
The nearly axial view compressed the planar gas layer to a narrow streak.
The 80 ms chord capped at 16 m supplied the Phase 5 flow direction.

Formatting, strict workspace Clippy, physics and workspace tests and the
separate meteor GPU test passed. Both telemetry exports matched their
pre-change versions byte for byte across all 4,865 samples. The original
16 pose and telemetry fields also matched at entry, pressure peak and
crossing. Live and replay checks covered all five rates and rewinding.
At crossing the sea hid the lower cyan arc. The separate
landing check at 1.035° E, 0° N showed open water from 400 km and 10 km
and a clear horizon at 1.8 m. No meteor layer appeared in those views.

## Phase 6 — Build a three-dimensional bow shock layer

- [x] Export the full air-relative velocity vector from the existing flow
  calculation. Rotate it into Earth-fixed axes at each sample's timestamp.
  Orient the nose along the body's motion through air and the wake opposite
  it. Handle zero speed without normalizing a zero vector.
- [x] Replace the circular glow with a faceted detached cap and swept-back
  flanks. Put emission in the gas between the body and shock. Scale the
  gap and thickness with radius and flow conditions. Treat their ratios
  as visual parameters until constrained by a suitable flow model.
- [x] Fade the cap in rarefied flow and remove it in subsonic flight.
  The current atmosphere supplies density alone. Specify air temperature,
  sound speed and mean free path before using Mach and Knudsen numbers.
  Document any temporary speed and density gates as synthetic inputs.
  [Shock formation and ablation](https://www.mdpi.com/2073-4433/9/5/202)
  motivate checking regime dependence across the descent.

**Acceptance** — Inspect side, oblique and near-axial views. The cap
stays upstream as the camera moves, clears the solid mesh and disappears
in vacuum. The rock occludes gas behind it. Check that rotating the camera
never rotates the flow and that the mesh remains stable near the flow axis.

### Phase 6 flow and geometry

The [physics sample](../physics/src/meteor_entry.rs) exposes the same
J2000 velocity vector used by drag, in m/s relative to co-rotating air.
[Playback](../src/simulation/entry.rs) rotates each vector at its own
sample epoch before interpolating its components and density. The
Earth-fixed axes are +X east at Greenwich, +Y north and +Z through the
equator at Greenwich. The nose follows the normalized vector. The Phase 6 ribbon
pointed the other way and kept only the length of the previous 80 ms
chord, capped at 16 m. At zero speed the head goes dark and the mesh
uses +X as a fallback axis. Phase 7 lets previous deposits keep fading.

The [shock mesh](../src/atmospheric_effects/shock.rs) uses 16 nested, double-sided
sheets. Each has 16 sides and ten rings spaced 0.3 rock radii apart.
In units of the current radius, let `s` be distance from the flow axis
and `z` distance upstream from the center. The innermost gas boundary
has a nose gap `g` above the rock. The outer shock is another `h` farther
upstream. For sheet `i` from 0 to 15, the [shader](../assets/shaders/atmospheric_effects.wesl)
places vertices at

```text
u = (i + 0.5) / 16
z = 1 + g + u h − 0.44 s²
vertex weight = 6 u (1 − u) exp(−1.6 s²) / 16
```

The shader builds the two transverse axes from the nose and Earth-fixed
north, switching to +X near the poles of that basis. Camera rotation
leaves the facets in place. The opaque rock writes
depth first. Each sheet adds light only where it passes that depth test,
so the near flank can light pixels inside the silhouette. These weights
approximate a luminous layer without solving radiative transfer.

All flow thresholds and dimensions are synthetic. Let `S(x, a, b)` be
`t² (3 − 2t)` for `t = clamp((x − a) / (b − a), 0, 1)`. With density
`ρ` in kg/m³ and airspeed `v` in m/s, the display uses

```text
dense      = S(ρ, 1e−6, 1e−4)
visibility = dense × S(v, 350, 1200)
spread     = 1 − dense × S(v, 350, 18000)
g          = 0.10 + 0.10 spread
h          = 0.32 + 0.20 spread
```

The speed cutoff stands in for the transition to subsonic flight.
This atmosphere supplies no air temperature, sound speed or mean free
path, so the renderer uses neither Mach nor Knudsen numbers. Visibility
scales only the head's display amplitude. The original power split,
integrated energy and flight remain unchanged. Capture pose files and
`target/meteor/light.csv` append the three Earth-fixed velocity components,
density, visibility, inner gap and layer thickness in meters.

### Phase 6 measurements

For the same 1/128 s baseline, visibility first rose above zero at
0.0625 s, reached one at 2.8359375 s and returned to zero at 18.0625 s
(349.87 m/s). At the optical peak the 0.4435 m rock had a 0.0446 m
inner gap and 0.1424 m layer thickness along the nose. Even at minimum
gap, every triangle plane cleared the unit sphere by over 5% of its
radius. Tests also cover vacuum, zero velocity and both transition ramps.

| Gas-only time (s) | Linear maximum | Linear RGB sum | Peak sRGB code | Clipped pixels |
| ---: | ---: | ---: | ---: | ---: |
| 5 | 1.882813 | 3,101.23 | 211 | 0 |
| 6.65625 | 32.125000 | 41,478.90 | 252 | 0 |
| 9 | 0.380127 | 213.88 | 143 | 0 |

At fixed exposure, doubling head power gave a maximum of 64.25 and
a sum of 82,957.81. The side and `optical-oblique-gas` views showed
a bright upstream crescent with dimmer flanks. In `optical-axial-gas`
the nose filled a faceted disk. From directly behind at the same range,
`optical-downstream-gas` showed a dark rock silhouette inside a bright
ring. The central 30 × 30 pixels were black in the rear view and bright
in the near-axial view. The gas-only images at entry and 20 s were black.
The wide view still shows the short ribbon. The sea occluded the lower
half of the crossing marker.

Formatting, strict physics and workspace Clippy, physics and workspace
tests and the meteor GPU test passed. Both headless exports matched
all 4,865 pre-change samples byte for byte. Live and recorded points
agreed at all five clock rates and after rewind. The landing camera at
1.035° E, 0° N showed open water from 400 km and 10 km and a clear sea
horizon at 1.8 m. No meteor geometry appeared in those views.

## Phase 7 — Give the wake a lifetime

- [x] Replace the 16 m chord with a bounded history of emission in
  Earth-fixed meters. Assign each parcel a birth time, position, velocity
  relative to the surrounding air and a share of the wake energy in joules.
  Deposit energy over simulated time, including partial steps. Document
  expansion, deceleration and decay parameters.
- [x] At the proxy peak the body travels about 134 m per integration step.
  Interpolate emission along each accepted segment to avoid gaps in the
  14 m tracking view. Subdivide for display only. Normalize weights so
  more subdivisions cannot brighten the wake.
- [x] Rebuild the visible history from accepted samples after a seek.
  Use deterministic sample indices for any irregularity. Add sparse cooling
  grains only when mass is being lost, with independent drag and cooling.
  Treat them as visual tracers of existing loss. Keep the separate
  [fragmentation experiment](PLAN.md#optional-fragmentation) unchanged.

**Acceptance** — A single isolated pulse must fade after its source stops.
Under a finite lifetime, release expired parcels and bound memory by the
history window. Compare emitted energy at 30, 60 and 120 render frames/s
within 1% to expose frame-count dependence. Pause, rewind and replay to
the same instant. Require matching birth times and positions and no stale
trail across the jump. Check a wider view for abrupt cutoffs.

### Phase 7 wake model

The [wake](../src/atmospheric_effects/wake.rs) rebuilds the last **16 ms** from
[accepted segments](../src/simulation/entry.rs) at the playhead. Each
segment uses its actual duration and Earth-fixed endpoints. Divide it
into equal cells no longer than 0.14 m or 40 µs, whichever is stricter.
Keep the grid anchored to the start of the accepted step, clipping only
the unfinished cell to the playhead. Its midpoint defines birth time,
position, flow and color. Release at the trailing pole of the interpolated
sphere. The deposit in joules is 25% of midpoint optical power times the
cell duration, exactly integrating the piecewise linear proxy.

In co-rotating air, each parcel moves by
`v₀ d (1 − exp(−a/d))` meters from birth, where age `a` and drag
time `d` are in seconds. Speed fractions below refer to the airspeed at
birth. The forward component follows the flow axis defined in Phase 6.
The accepted segment index and cell index determine the transverse
azimuth. All parameters are synthetic.

| Source | Forward | Transverse | Drag time | Cooling time | Initial display radius | Expansion |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Gas | 18% | 1.4% | 1.2 ms | 2.5 ms | 1.45 rock radii | 190 m/s |
| Grain | 94% | 10% | 3 ms | 0.9 ms | 0.045 m | 0 m/s |

During positive mass loss, one cell in 16 assigns a grain 2% of that
cell's ejecta share and deducts it from the gas. Grains use linear RGB
(1, 0.36, 0.09). Gas retains the Phase 5 mixture at birth. No tracer
changes the mass, dynamics, thermal solver or fragmentation experiment.

For energy `E`, lifetime `L` and cooling time `c`, set `b = exp(−L/c)`.
The emitted power is zero outside `0 ≤ a < L`. Inside the window it is

```text
P(a) = E × (exp(−a/c) − b) / (c × (1 − b) − L × b)
```

This fades continuously to zero and integrates to `E`. The renderer
subtracts the corrected eye in f64, then draws a depth-tested additive
disk with radius `R` in meters. For fractional radius `u ≤ 1`, its
profile is `4 (1 − u²)³ / (π R²)`. The integrated weight is one at
any radius. A synthetic 8 MW/m² per linear display unit sets the wake
scale. The head retains its original scale. The temporal and spatial
normalizations apply before occlusion, sampling and tone mapping.

The pose files and `light.csv` retain `wake_w` as the instantaneous input.
They append `wake_parcels` (total), `wake_grains` (subset) and
`wake_emitted_w` (summed age-dependent power before display gates).
Only the current mesh is cached. The meteor adapter stops the gas and
wake at [first water contact](PLAN.md#ocean-impact).

### Phase 7 measurements

Run `cargo test --bin apsinaut atmospheric_effects::wake -- --nocapture` to repeat
the energy and replay checks. At the baseline 1/128 s step, the wake
received **838.658385 MJ**. The test integrates emitted power at render
times by trapezoids, including the remaining fade through 16 ms after
the last deposit. The maximum pairwise difference was **0.246%**.

| Frames/s | Emitted energy (MJ) | Difference from deposit |
| ---: | ---: | ---: |
| 30 | 840.433281 | +0.21164% |
| 60 | 838.374299 | −0.03387% |
| 120 | 838.679860 | +0.00256% |

Individual gas and grain pulses faded to zero. Halving the cell spacing
preserved integrated deposits within 1e−12 relative error on peak and
terminal segments, including fractional playheads. All five live rates
reproduced the recorded peak parcels exactly. Pausing, crossing a
checkpoint backward, resetting and replaying reproduced birth times,
positions, velocities and energies at 6.65502 s. The largest window at
accepted sample times held 2,282 parcels. At 6.65625 s, 2,093 parcels
including 123 grains emitted 539.876 MW.

At the fixed side pose the wake cleared the upstream probe and lit every
column across the close view's core. The 10× `optical-wide-wake` view
showed no break at 16 m. The 50× `optical-trail-wake` view contained
the whole fade. Peak red codes at columns 600, 500, 400 and 300 fell
from 151 to 44, 5 and 0. The crossing marker retained its occluded lower
arc. The separate landing camera at 1.035° E, 0° N showed open ocean at
400 km and 10 km and a clear horizon at 1.8 m with no meteor geometry.

Formatting, strict physics and workspace Clippy, physics and workspace
tests and the meteor GPU test passed. Both headless CSV exports matched
all 4,865 pre-change samples byte for byte. The original capture light
curve columns also matched at every sample.

## Phase 8 — Model surface and core cooling

- [x] Add an opt-in two-temperature model in [thermal.rs](../physics/src/meteor_entry/thermal.rs).
  Keep the uniform model as a control. Define shell thickness, conductivity,
  heat capacities, emissivity and their sources or synthetic ranges.
  Track shell and core masses and thermal energies as the sphere shrinks.
- [x] Apply aerodynamic heating, radiation and ablation at the surface.
  Exchange `G × (T_surface − T_core)` watts internally with equal and
  opposite signs, where `G` is conductance in W/K. Account for sensible
  heat carried away by ejecta and energy transferred as the shell recedes
  into the core. Handle a vanishing core and the existing mass cutoff.
- [x] Specify a low-speed heat exchange law with ambient air temperature
  and a smooth transition out of the hypersonic approximation. Check
  sensitivity to shell thickness and conductance against available
  [ground-test temperature measurements](https://www.sciencedirect.com/science/article/abs/pii/S0019103523004463).
  Record the limits of extrapolating those tests to a meter-scale body.
- [x] Store both temperatures in checkpoints and telemetry. Drive rock
  emission from the surface. Report when gas emission and residual
  incandescence separately fall below a documented detection threshold.
  Do not force a cold endpoint or a fixed dark-flight altitude.

**Acceptance** — With fixed masses and isolated conduction, check conserved
energy and exponential decay of the temperature difference with time
constant `1 / (G × (1/C_shell + 1/C_core))`, where each C is in J/K.
Target 1e−10 relative energy drift for roundoff and 0.1% temperature
difference error after one time constant for integration accuracy.
Test zero conductance, an initially cold core, shell recession and cooling
without mass gain. Halve the step and compare surface temperature, final
mass, light curve and endpoint time. Start with 1% for nonzero thermal and
optical peaks and 0.01 s for event times. Reduce the internal step if
the fastest thermal timescale is unresolved. Record new results alongside
the uniform control before changing defaults.

### Running the two-temperature case

```sh
cargo run -p apsinaut-physics --example meteor_entry -- --two-temperature --light-curve > layers.csv
cargo run -- --offline --meteor-live --two-temperature
cargo run -- --offline --capture-meteor --two-temperature
cargo test -p apsinaut-physics meteor_entry -- --nocapture
```

The default remains uniform ablation. Add `--two-temperature` to the
headless example, replay, live flight or capture to select
`ThermalModel::TwoTemperature`. The example also accepts `--vacuum` and
either light curve. The separate breakup experiment keeps the control.

In both models `temperature_k` is the emitting surface temperature.
The two-temperature example appends `core_temperature_k`, both masses
(kg), both sensible energies (J relative to 0 K), signed conduction into
the core and signed heat exchange from air (W). The latter is separate
from `absorbed_power_w`, which records kinetic heating alone. Each
checkpoint contains mass and both temperatures. Playback interpolates
the two temperatures independently and passes only the surface value
to the graybody calculation.

### Heat and mass balance

Both layers start at 250 K and have specific heat `c = 1,000 J/(kg K)`.
Keep the control's density, graybody emissivity 0.9, radiative background
220 K, ablation temperature `Ta = 2,000 K` and latent cost `L = 8 MJ/kg`.
The shell has a fixed depth `d = 0.002 m` and effective conductivity
`k = 2 W/(m K)`. These are synthetic material choices. For radius `R`,
the core radius is `r = max(R − d, 0)`. Its mass is `mc = m (r/R)³`
and the shell holds `ms = m − mc`. The stored energies are `ms c Ts`
and `mc c Tc` for surface and core temperatures `Ts` and `Tc`.

```text
G = (4π r² k / d) min(1, r/d)                   W/K
Pcore = G (Ts − Tc)                             W
dTc/dt = Pcore / (mc c)                         K/s
```

The taper for `r < d` keeps conductance proportional to the remaining
core volume as it vanishes. At zero core mass, conduction is zero and
the reported core temperature follows the shell. The 1 g cutoff still
uses the flight's event bisection. With the default depth the cutoff
occurs at a radius larger than the depth, so a separate regression uses
a 10 mm shell to exercise disappearance.

For airspeed `v` in m/s and density `ρ` in kg/m³, use the Phase 6 cubic
smoothstep `f = S(v, 350, 1200)` to blend two synthetic laws. The first
acts on the disk, the second on the full sphere. With `x = ρ / 1.225`,

```text
Tair = 220 + 68 min(x, 1)                       K
h = 200 sqrt(x (1 + v/100))                     W/(m² K)
Pkin = f × 0.05 ρ v³ π R²                        W
Pair = (1 − f) × 4π R² h (Tair − Ts)             W
Pext = Pkin + Pair − 4π R² ε σ (Ts⁴ − 220⁴)      W
```

Air can heat a cold surface. Both air terms vanish in vacuum. This
temperature profile only sets the cooling boundary condition. It does
not change drag, density or shock geometry.

RK4 integrates external energy `Q` and core temperature change `ΔTc`
with the same stage weights as the flight. At fixed mass the shell
receives `Q − mc c ΔTc`, exactly offsetting the internal exchange. First
warm the shell to the cap. For surplus energy `B`, solve the following
balance for remaining mass `m′` by bounded Newton iteration. Primes
denote the updated state. The core mass follows the new radius.

```text
B = L (m − m′) + c (Ta − Tc′) (mc − mc′)
E′ = E + Q − (L + c Ta) (m − m′)
```

The receding interface brings core material into the shell at its core
temperature. The first equation heats that material to the cap. The
second shows how removing hot mass already accounts for the sensible
heat of the ejecta. Negative surplus cools the shell at fixed mass.
At the cap the instantaneous loss rate for the light curve is
`max(Pext − Pcore, 0) / (L + c (Ta − Tc) (r/R)²)`, since the derivative
of core mass with respect to total mass is the interface area ratio.

### Phase 8 measurements

For isolated conduction from 1,800 K and 250 K, the initial time constant
was 6.54734 s. After one time constant the relative energy drift was
4.44 × 10⁻¹⁶ and the relative temperature difference error was
1.75 × 10⁻¹⁴. Tests also cover zero conductance, sensible heat loss,
shell recession through the center, the mass cutoff, cooling without
mass gain and both signs of ambient exchange.

Both flights peaked at 2,000 K. The table uses the constant 1% proxy
before display gates. Each row includes its own shortened final step.

| Model | Step (s) | Peak time (s) | Peak (MW) | Optical energy (MJ) | Final mass (kg) | Crossing (s) | Final surface / core (K) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Uniform | 1/128 | 6.656250 | 2,159.523 | 3,354.634 | 189.928507 | 37.995126 | 1,948.32 / same |
| Uniform | 1/256 | 6.656250 | 2,159.523 | 3,356.595 | 189.928504 | 37.995130 | 1,948.32 / same |
| Two temperatures | 1/128 | 6.687500 | 1,707.592 | 3,357.845 | 236.494369 | 34.997135 | 338.70 / 330.03 |
| Two temperatures | 1/256 | 6.691406 | 1,707.598 | 3,357.868 | 236.494368 | 34.997131 | 338.70 / 330.03 |

At common times the two-temperature runs differed by at most 0.00114 K
at the surface, 0.00000837 K in the core and 0.00000856 kg in mass.
The crossing shifted by 3.83 µs. The constant-efficiency peak changed
by 0.00035% and integrated energy by 0.00068%. For the speed-dependent
curve the corresponding changes were 0.00147% and 0.00076%. Both optical peak
times moved by 1/256 s. These errors meet the targets without thermal
substeps. At 1/128 s the first and last positive mass-loss samples were
3.3203125 and 13.1328125 s. The surface cooled to 743.58 K at 20 s.

### Ground-test comparison and sensitivity

[Leiser et al., Icarus 408, 115867](https://www.sciencedirect.com/science/article/abs/pii/S0019103523004463)
report optical surface measurements above 1,000 K for 22 meteorites in
the Stuttgart PWK1 facility. At nominal conditions corresponding to
78.8 km and 11.7 km/s they found a plateau within 0.5 s and a dependence
on material and measurement method. The sensitivity test holds those
nominal inputs for 0.5 s using our exponential density and the 1 m
sphere. It then starts each flight afresh at 120 km. Conductance is the
initial value. Varying conductivity at fixed depth isolates conductance,
while varying depth changes both conductance and the heated mass.

| Depth (mm) | k (W/(m K)) | G (W/K) | Fixed flow at 0.5 s (K) | Flight onset (s) | Final surface / core (K) | Final mass (kg) |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 2 | 6,258 | 552 | 3.039 | 357 / 369 | 237.076 |
| 2 | 2 | 3,117 | 419 | 3.320 | 339 / 330 | 236.494 |
| 4 | 2 | 1,546 | 337 | 3.688 | 672 / 309 | 235.821 |
| 2 | 1 | 1,558 | 422 | 3.289 | 391 / 297 | 236.274 |
| 2 | 4 | 6,233 | 413 | 3.367 | 369 / 382 | 236.880 |

All five spheres were still warming below the optical measurement
range at 0.5 s. The synthetic model misses the rapid laboratory
response. A disk input spread over a full shell, the assumed initial
temperature, atmospheric density law and effective heated mass limit
this extrapolation. The model omits the fixture, local plasma heat
flux, material composition and melt transport. No parameter was fitted
to the tests. The measurements do not establish a core temperature
or validate the predicted terminal temperature.

### Detectability and camera checks

Compare `target/meteor` with `target/meteor-two-temperature`.
Pose files and `light.csv` append core temperature, model and
`gas_emitted_w = head_w × shock_visibility + wake_emitted_w`.
This includes cooling tracers in the wake. The surface signal is the
three-band `surface_w` without reflected light. The diagnostic uses a
common synthetic 2 kW threshold, low enough to retain the uniform
control's residual glow. It applies before occlusion, exposure or
water contact. It never switches off a light source. `cooling.csv`
records parameters, whether the signal reached threshold and the first
sample below it after the last detection. A blank time means no such
sample was observed.

| 1/128 s model | Gas below 2 kW (s) | Surface below 2 kW (s) |
| --- | ---: | ---: |
| Uniform | 24.3359375 | Still above at crossing |
| Two temperatures | 26.4140625 | 14.0859375 |

The late gas signal comes from the wake. The ungated optical proxy
still measures 4.293 kW at the two-temperature crossing. These power
thresholds do not predict what a distant observer can see.

At the same 1280 × 800, 42° side pose and 0 EV, the two-temperature
natural-light center red code dropped from 184 at 12 s to zero at
20 s. The studio key still revealed a faceted rock at 20 s. The
last clear sample was at 34.9921875 s, 0.704 m above the reference
sphere. The sea hid the lower arc of the crossing marker. The separate
landing camera at 1.035° E, 0° N showed open ocean at 400 km and
10 km and a clear horizon at 1.8 m with no meteor layers.

Formatting, strict physics and workspace Clippy, physics and workspace
tests and both meteor GPU tests passed. The macOS linker warned that
the unwind table exceeded its compact encoding limit. Both executables
ran successfully. The default trajectory and constant-efficiency CSVs
matched the saved control byte for byte. Live and recorded playback
agreed at all five rates, including pause, rewind and replay. Headless
and capture temperatures and optical telemetry agreed at all 4,865
uniform and 4,481 two-temperature samples.

## Verification and completion

Keep accepted states in barycentric J2000 SI units. Preserve the fixed
clock, checkpoint replay and f64 subtraction of the corrected eye before
GPU conversion. Through Phase 7 require unchanged Phase 3 flight telemetry.
Compare live and recorded results at equal simulated times across all
clock rates. Run the [repository checks](PLAN.md#verification-for-each-implementation-phase)
after each relevant change, plus the following for Bevy changes.

```sh
cargo test --workspace
cargo test --test meteor -- --ignored --nocapture
cargo run -- --offline --capture-meteor
cargo run -- --offline --capture-landing 1.035 0
```

- [x] Extend [capture](../src/capture.rs) and the [GPU test](../tests/meteor.rs).
  Preserve `entry`, `peak` (dynamic pressure) and `last`. Add 5, 9, 12 and
  20 s, the sampled optical maximum and a late view before
  water contact. Recompute extrema per model. Skip times beyond an
  early terminal event. Replace the orange-pixel check with tests for
  upstream emission, wake decay, exposure and depth occlusion.
- [x] Repeat the [Phase 3 camera](PLAN.md#fixed-camera-observations) at
  1280 × 800 and 42° vertical FOV with studio and natural light. At the
  optical peak rotate the eye offset around local up by 45° and add a
  view 2° off the flow axis at the same range. Repeat the side view at
  ten times the range. Convert degrees to radians at input. Save poses,
  timestamps, model parameters, light curves and labeled images.
- [x] Check the separate landing camera at 400 km, 10 km and 1.8 m.
  The [ocean impact](PLAN.md#ocean-impact) supersedes the original
  crossing marker. Explosions, full gas dynamics and quantitative
  spectral reconstruction remain outside scope.
- [ ] Compare timing and normalized brightness against an independently
  documented fireball with known viewing geometry. Record provenance,
  camera response, saturation and uncertainties. Identify any parameters
  fitted to that event. A distant observation cannot validate the exact
  shape of the gas in a close-up. Until those comparisons exist, describe
  the result as a physically motivated visualization.
