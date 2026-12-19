# Meteoroid entry experiment

**Status** — Phases 1–8 implemented. The [headless Rust example](../physics/examples/meteor_entry.rs)
compares vacuum, drag, fixed-mass heating and ablation. Bevy can replay or
integrate the ablation run. Fragmentation is a separate headless experiment.

See [Meteor light, wake and cooling](METEOR_REALISM_PLAN.md) for the Phase 4
light curves, Phase 5 HDR captures, Phase 6 bow shock, Phase 7 wake and Phase 8 surface and core cooling.

## Reproducible starting case

These inputs define a synthetic test case. They do not describe an observed
meteor. Use the same initial conditions for the vacuum, drag and thermal runs.

| Input | Baseline |
| --- | --- |
| Epoch | 2026-03-23T03:00:00Z, the [Earth scene](../src/earth.rs) default |
| Initial subpoint | 0° longitude, 0° latitude |
| Reference sphere | 6,371,000 m radius |
| Initial height | 120,000 m above the sphere |
| Initial velocity | 20,000 m/s relative to Earth's center in inertial axes |
| Direction | Due east, 45° below the local horizontal |
| Diameter and bulk density | 1 m and 3,300 kg/m³ |
| Drag coefficient | 1.0, held constant |
| Initial temperature | 250 K, used from phase 2 onward |

Derive mass from volume and bulk density (about 1,728 kg). Use the projected
disk area for drag. Convert angles to radians at the input boundary.

## Phase 1 — Gravity and drag

Keep the experiment in [apsinaut-physics](../physics/src/lib.rs). It must run
without Bevy, a window, terrain assets or network access.

- [x] **Initialize the state.** Use `SolarSystem::at` with seconds since
  J2000 noon UTC. At the starting subpoint, local east is +X and up is +Z in
  Earth-fixed axes. Rotate the position offset and velocity vector into
  inertial axes with the transpose of [SurfaceFrame::Earth.rotation](../physics/src/frame.rs).
  Add Earth's position and velocity respectively. Store both in `f64`.
- [x] **Sample the atmosphere.** Start with two selectable fixtures, vacuum
  and a synthetic exponential profile. For height `h` in meters above the
  sphere, use `rho = 1.225 * exp(-h / 8500)` in kg/m³. Treat these constants
  as test inputs. Keep the density calculation independent of the scattering
  shader. A measured or standard profile can replace this fixture later.
- [x] **Compute drag.** Assume a co-rotating atmosphere with zero wind.
  Subtract Earth's translational velocity and the local rotational velocity
  from the inertial velocity. Derive rotation from the same surface frame
  used for initialization. For air-relative velocity `u`, compute
  `q = 0.5 * rho * |u|²` in Pa and `F = -0.5 * rho * Cd * A * |u| * u`
  in N. This form handles zero airspeed without normalizing a zero vector.
- [x] **Advance the trajectory.** Add `F / mass` to `gravity_at(position_m)`.
  Treat the meteoroid as a test particle with constant mass. Keep the
  existing three-body Verlet solver. Start with a fixed 1/128 s RK4 step
  for the particle. Evaluate gravity and airflow at matching stage times
  using copies of the solar system advanced from the start of the step.
  Advance the authoritative solar system only once per accepted step.
- [x] **Detect the endpoint.** Locate the first downward crossing of zero
  height or the first outward crossing of 120 km after entry. Refine the
  crossing inside the step and emit one final sample. Stop after 600 s
  with a distinct timeout result. A sphere crossing does not establish
  contact with local terrain or an escape from Earth's gravity.

### First deliverable

Run the example from the repository root with

```sh
cargo run -p apsinaut-physics --example meteor_entry -- --vacuum --no-thermal > vacuum.csv
cargo run -p apsinaut-physics --example meteor_entry -- --no-thermal > drag.csv
```

Write CSV to stdout, including the initial state, every accepted step and
the final event. Report elapsed seconds, height, Earth-relative speed,
airspeed, density, dynamic pressure, drag acceleration, mass and event.
Include units in the column names. Send the peak dynamic pressure, its
time and height, and the terminal outcome to stderr.

### Acceptance checks

| Check | Expected result and rationale |
| --- | --- |
| Initial coordinate round trip | Recover height within 1 mm and speed within 0.000001 m/s. These margins allow double-precision cancellation when subtracting Earth's barycentric state. |
| Vacuum and zero airspeed | Drag is exactly zero because a factor in the force law is zero. A co-rotating point should also recover airspeed below 0.001 m/s, allowing numerical differentiation of the frame rotation. |
| Drag direction and magnitude | Require `F · u <= 0`. Doubling airspeed at fixed density and area quadruples drag within 1e-12 relative error, allowing roundoff in the algebraic calculation. |
| Independent trajectory check | With gravity disabled and uniform stationary air, compare speed against `v0 / (1 + rho * Cd * A * v0 * t / (2 * mass))`. Set the test interval to halve the initial speed and target 1e-6 relative error to expose integration mistakes. |
| Step convergence | Repeat at 1/256 s. Compare both runs at equal simulated times and report event times separately. Target less than 0.1% change in peak dynamic pressure and less than 0.01 s change in crossing time. These provisional limits resolve the peak to three significant figures and timing to about one initial step. |

Record the observed errors before adopting the timestep. If convergence fails,
halve the step again and isolate the source of error before adding heating.

### Phase 1 verification

The [integrator](../physics/src/meteor_entry.rs) uses the baseline above
with constant mass 1,727.876 kg and projected area π/4 m². Air velocity
uses the centered difference of a fixed point's inertial offset at
`t ± 0.5 s`. Crossing refinement bisects the final step to a time bracket
below 10 ns, reintegrating from the previous accepted state each time.

| Fixture | Step (s) | Peak sampled pressure (Pa) | Sphere crossing (s) |
| --- | ---: | ---: | ---: |
| Vacuum | 1/128 | 0 | 8.541552447 |
| Vacuum | 1/256 | 0 | 8.541552469 |
| Exponential | 1/128 | 13,148,214.221 | 14.893608913 |
| Exponential | 1/256 | 13,148,214.190 | 14.893609412 |

At 1/128 s the exponential run peaked at 7.734375 s and 16,110.64 m.
Halving the step changed peak pressure by 2.38 × 10⁻⁹ relative to the finer
run. The crossing times differed by 4.99 × 10⁻⁷ s with drag and 2.24 × 10⁻⁸ s
in vacuum. Both checks support retaining **1/128 s** for this fixture.

At the shared sample times before either endpoint, the maximum absolute
differences in height and Earth-relative speed were 0.822 mm and
0.144 mm/s with drag, and 0.620 mm and 2.46 × 10⁻⁹ m/s in vacuum.
These differences measure numerical agreement for the synthetic case.
The reference sphere represents neither terrain nor an escape boundary.

| Other [acceptance checks](../physics/src/meteor_entry/tests.rs) | Observed error |
| --- | ---: |
| Initial height | 1.59 × 10⁻⁶ m |
| Initial speed | 3.64 × 10⁻¹² m/s |
| Co-rotating airspeed | 3.57 × 10⁻⁵ m/s |
| Vacuum and zero-airspeed drag | 0 N |
| Doubling airspeed with opposing drag | 0 relative error in the factor of four |
| Uniform stationary air at the analytic halving time | 1.35 × 10⁻¹³ relative speed error |

All three checks under [Verification](#verification-for-each-implementation-phase)
passed, including 12 physics tests. To print the measurements, run
`cargo test -p apsinaut-physics meteor_entry -- --nocapture`.
Offline runs produced 1,095 vacuum samples and 1,908 exponential samples,
each with a single final `sphere_crossing`. Separate tests exercise the
outward crossing and timeout.

## Phase 2 — Heating and ablation

- [x] Add a single uniform temperature and heat capacity. Begin with fixed
  mass. Specify the heating correlation, its units and validity range, the
  effective heated area, radiating area, emissivity and background temperature.
  Keep local heat flux (W/m²) separate from absorbed power (W).
- [x] Verify constant-power heating against `ΔT = P * Δt / (m * cp)`. With
  radiation alone, temperature should approach the background temperature.
  Repeat the step convergence check for peak temperature.
- [x] Introduce an explicit energy budget for ablation. Update mass, radius
  and drag area together at constant bulk density. Stop at a documented
  minimum mass before dividing by zero. Test that mass never increases and
  that disabling thermal effects reproduces phase 1.
- [x] Extend CSV output with heat flux, temperature, radius and mass loss
  rate. Document sources and uncertainties for the atmosphere, heating law
  and material properties before interpreting the results quantitatively.

### Running the thermal cases

```sh
cargo run -p apsinaut-physics --example meteor_entry -- --heating-only > heating.csv
cargo run -p apsinaut-physics --example meteor_entry > entry.csv
```

The example and `trajectory(atmosphere)` default to ablation. For the two
controls, pass `ThermalModel::HeatingOnly` or `ThermalModel::Disabled` to
`trajectory_with_thermal`. The latter corresponds to `--no-thermal` and
holds the temperature at 250 K with zero heat exchange. `--vacuum` sets
density to zero independently of the thermal model.

### Energy budget and telemetry

The [thermal model](../physics/src/meteor_entry/thermal.rs) uses airspeed
`v` in m/s and local air density `ρ` in kg/m³. The sphere has one uniform
`temperature_k` and a constant specific heat of 1,000 J/(kg K).

| Quantity | Calculation |
| --- | --- |
| Radius and projected area | `radius_m = (3m / (4πρ_bulk))^(1/3)`, `A = πr²` in m² for both heating and drag |
| Local effective flux | `heat_flux_w_m2 = 0.5 C_H ρ v³` with dimensionless `C_H = 0.1`, applied uniformly over the projected disk |
| Absorbed power | `absorbed_power_w = A × heat_flux_w_m2` before radiation |
| Net radiation leaving the sphere | `P_rad = 4A ε σ (T⁴ − T_bg⁴)` in W, with `ε = 0.9`, `σ = 5.670374419 × 10⁻⁸ W/(m² K⁴)` and `T_bg = 220 K` |
| Available power | `P = absorbed_power_w − P_rad` in W |

Each RK4 stage evaluates drag and power with the same mass, area, air
velocity and density. Starting from the last accepted state, the model
applies the stage energy to sensible heat first. In the fixed-mass control
all net energy changes temperature. With ablation enabled, warming to
2,000 K costs `m cp (2,000 K − T)` joules. Each additional 8 MJ removes
1 kg at that temperature. Negative net energy cools the remaining body
without restoring lost mass. Ejecta carry away their sensible heat
and leave without recoil.

The CSV reports instantaneous `mass_loss_rate_kg_s = max(P, 0) / 8,000,000`
at the ablation threshold and zero otherwise. Steps spanning the threshold
spend only the surplus energy on mass loss. The integrator bounds even
trial masses at **0.001 kg** to keep divisions finite. The first hit ends
the run with `minimum_mass`, using the same 10 ns time bracket as geometric
crossings. This cutoff is a numerical choice.

### Sources and limits

- The vacuum and exponential density profiles, bulk density and entry
  conditions come from the synthetic starting case above. A single scale
  height omits atmospheric layering, weather and winds. Density errors
  transfer directly to the heating flux at fixed speed.
- The power balance, specific heat and emissivity follow the form and
  example values in [Vida et al., section 2.1](https://academic.oup.com/mnras/article/479/4/4307/5054048).
  That model addresses faint meteors. Uniform temperature in a metre-scale
  body neglects surface-to-core gradients. The 220 K background and sharp
  2,000 K transition are synthetic choices. Real material properties vary
  with composition, temperature and phase.
- [Johnston, Stern and Wheeler, sections 1 and 3.1](https://ntrs.nasa.gov/api/citations/20190025958/downloads/20190025958.pdf)
  discuss the conventional 0.1 coefficient and an empirical 8.26 MJ/kg
  energy scale. We use a rounded 8 MJ/kg after warmup. Their coupled
  calculations found coefficients below 0.045 for 14–20 km/s, 20–50 km
  altitude and 1–100 m nose radii. Our initial radius is only 0.5 m.
  The constant-coefficient law is a hypersonic approximation extrapolated
  across the entire 0–120 km test, including rarefied and low-speed flight.
  It has no calibrated accuracy range for this body. Use the results for
  numerical comparisons only.

### Phase 2 verification

Both thermal runs used the baseline exponential atmosphere. Halving the
step gave the following sampled peaks and independently refined endpoints.

| Mode | Step (s) | Peak T (K) | Peak pressure (Pa) | Sphere crossing (s) | Final mass (kg) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Heating only | 1/128 | 13,847.853201 | 13,148,214.221 | 14.893608913 | 1,727.875959 |
| Heating only | 1/256 | 13,847.857884 | 13,148,214.190 | 14.893609412 | 1,727.875959 |
| Ablation | 1/128 | 2,000 | 10,775,677.906 | 37.995125592 | 189.928507 |
| Ablation | 1/256 | 2,000 | 10,775,734.703 | 37.995129682 | 189.928504 |

The uncapped peak changed by 3.38 × 10⁻⁷ relative to the finer run.
Its extreme temperature illustrates the effect of suppressing mass loss.
The ablation peak is fixed by construction, so the tests also compare
temperature and mass at shared times before either endpoint.

| Maximum absolute difference at shared times | Height (m) | Earth-relative speed (m/s) | Temperature (K) | Mass (kg) |
| --- | ---: | ---: | ---: | ---: |
| Heating only | 8.22 × 10⁻⁴ | 1.44 × 10⁻⁴ | 1.20 × 10⁻⁴ | 0 |
| Ablation | 1.25 × 10⁻³ | 8.51 × 10⁻⁵ | 3.08 × 10⁻⁵ | 3.24 × 10⁻⁵ |

With ablation, the relative change in peak pressure was 5.27 × 10⁻⁶.
Crossing time changed by 4.09 × 10⁻⁶ s and final mass by 3.69 × 10⁻⁶ kg.
These differences meet the
0.1% and 0.01 s targets, so the example retains **1/128 s**.

The [tests](../physics/src/meteor_entry/tests.rs) measured a 1.74 × 10⁻¹² K
error for 50 MW applied over 1 s. In isolated radiation tests starting at
150 and 500 K, the residuals from 220 K after 5,000 steps of 1,000 s were
3.05 × 10⁻⁷ and 2.04 × 10⁻⁷ K. A separate near-cutoff case verified one
refined `minimum_mass` event. All three checks below passed, including
19 physics tests. Offline CSV checks found 1,908 heating-only and 4,865
ablation samples, each run ending with a single `sphere_crossing`.
With thermal effects disabled, every original CSV column matched the
Phase 1 output exactly in both atmospheres.

## Phase 3 — Bevy playback and optional fragmentation

- [x] Replay the recorded trajectory first. Keep the existing
  [landing camera](../src/landing.rs) available. Interpolate for display
  only and subtract the render origin in double precision before conversion.
- [x] Capture fixed views at entry, peak dynamic pressure and the last
  sample. Save camera pose, field of view, timestamp and any visible
  terrain mismatch. Use physical, unexaggerated terrain for future contact
  tests before depicting a ground strike.
- [x] For live simulation, integrate through the [fixed clock](../src/simulation.rs).
  Compare accelerated and normal runs at equal simulated times. Restore
  a checkpoint and replay forward for backward jumps through dissipative flight.
- [x] Add glow and a trail after playback matches telemetry. Treat breakup
  as a separate experiment with explicit strength inputs and tests for
  mass and momentum conservation at the split.

### Playback and live integration

```sh
cargo run -- --offline --meteor
cargo run -- --offline --meteor-live
cargo run -- --offline --capture-meteor
cargo test --test meteor -- --ignored --nocapture
```

Both modes use the original epoch, exponential atmosphere, uniform
temperature model and 1/128 s RK4 step. The [timeline](../src/simulation/entry.rs)
records the solver's complete frames in memory before playback. The existing
CSV contains scalar telemetry only. Each frame pairs that telemetry with
the particle and solar system in the same barycentric J2000 axes. Subtract
Earth's position and rotate the offset at the frame's own time in f64.
The [renderer](../src/meteor.rs) subtracts the actual Earth-fixed eye,
including its terrain correction, before converting to f32 Earth radii.

The 64 Hz fixed clock drives both modes. Each display time selects two
adjacent accepted frames, even if a tick covers many steps. Linear
interpolation uses their actual timestamps, including the short final step.
The temperature, wake, sky, ocean and splash follow the same playhead.
The clock pauses when the water settles. Live mode keeps a full
checkpoint at entry and each whole second. Moving backward restores the
last checkpoint at or before the requested time, discards later history
and integrates forward on the original grid. A fractional seek keeps the
first accepted state beyond the playhead for interpolation.

Use **P** to pause or resume, **−** and **=** to change speed, **[** and
**]** to seek by one second and **R** to rewind. Press **I** to replay
the impact from 0.5 s before contact at 1×. `--paused` also works at
startup. Studio light makes the equatorial night scene visible. **L**
toggles natural lighting. The original Phase 3 shader used the square root
of heat flux relative to 1 GW/m² for a bounded glow and wake.
[Phase 5](METEOR_REALISM_PLAN.md#phase-5-light-sources) uses the optical
proxy and a separate graybody surface. [Phase 7](METEOR_REALISM_PLAN.md#phase-7-wake-model)
reconstructs a 16 ms window of expanding gas and cooling grains in
Earth-fixed meters. Brightness and width are illustrative. These effects never enter the forces or energy balance.

### Interactive tracking

Scroll to change the distance and drag with the left button to orbit.
**Esc** restores the initial view without changing time. The eye and
view direction stay fixed relative to the local east, north and up axes
as the target descends and stops at first contact. For views from below,
the pitch is limited to keep the eye at least 0.15 m above the water.
Only the offline side shot below raises the eye to frame the splash.

Checked the two-temperature entry at 1280 × 800 using the initial
tracking view and a 25 m orbit at azimuth 0.75 rad east of south and
elevation 0.58 rad. In both views the rock stayed at the same screen
position from 25 ms before contact through impact. The jet at +0.74 s
and crests at +2.5 s stayed in view without a camera reset.

### Fixed camera observations

The offline capture saves `entry`, `peak` and `last` as PNG and CSV pairs
under `target/meteor`. Each 1280 × 800 studio view uses a 42° vertical
field of view (0.7330383 rad). Above 45 m, the eye sits 14 m south and
1.8 m above the center, aimed 1.5 m west and 1 m above it. On approach
the camera eases up and centers the impact site. At contact the eye
holds 14 m south and about 5.21 m above sea level. The CSV records actual
eye position in Earth-fixed meters, camera-local to Earth-fixed quaternion
(x, y, z, w), elapsed seconds, J2000 seconds, lens, telemetry and terrain
status. Camera forward is local −Z and camera up is +Y.

| Shot | Elapsed (s) | Eye (x, y, z) m | Rotation (x, y, z, w) | Observed |
| --- | ---: | --- | --- | --- |
| Entry | 0 | (0, −14, 6491001.800) | (0.685780, 0.036633, 0.038774, 0.725851) | Cold faceted sphere above the limb, clear of terrain |
| Peak | 7.40625 | (97892.474, −14.000, 6389577.749) | (0.686057, 0.042192, 0.033520, 0.725549) | Luminous wake behind the sphere at 19,325.797 m, no visible intersection |
| Impact | 37.993361953 | (115085.787, −14.000, 6369965.669) | (0.626457, 0.007040, −0.005659, 0.779403) | The remnant touches the sea |
| Last | 37.995125592 | (115085.787, −14.000, 6369965.669) | (0.626457, 0.007040, −0.005659, 0.779403) | Water hides the lower rock as the first lip rises |

### Ocean impact

Both presets descend over open ocean. The [timeline](../src/simulation/entry.rs)
finds the first zero of center height minus the current ablated radius
between accepted samples. It uses the same linear interpolation as the
display. Sea level is the physical 6,371 km sphere. The ocean shader
varies reflections only. The site stays fixed in rotating Earth axes.
The reference flight still ends at the center crossing for comparison
with the headless solver. Pose CSVs distinguish playback `elapsed_s`,
the last available telemetry time `flight_sample_s` and signed seconds
since first contact `impact_age_s`. Atmospheric values hold at the last
sample while the sky, playhead and water advance.

| Model | Longitude east | Contact (s) | Radius (m) | Speed (m/s) | Kinetic energy (MJ) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Uniform | 1.03505° | 37.993362 | 0.2395 | 140.30 | 1.869 |
| Two-temperature | 1.03770° | 34.995324 | 0.2577 | 149.78 | 2.653 |

The rock follows its contact velocity for the few milliseconds until
submerged. The [water mesh](../src/meteor/splash.rs) uses the tangential
velocity for direction and the fourth root of normal kinetic energy
relative to 1.75 MJ for length scaling. Time scales with the square
root of length to keep spray acceleration at 9.81 m/s². The crown,
return jet and two spreading waves are illustrative profiles. There
is no underwater trajectory, fluid solver or dry terrain response.

Five uneven folds define the crown. The eight-sided jet leans downrange
and releases a second group of drops as it rises. The two bursts contain
16 and 8 octahedra. Each wave has 12 long edges with tapered foam, and
the lower edges submerge first. At peak overlap this uses 712 triangles
before double-sided indexing, down from 5,392. Each triangle has a
single flat color. Panel shading stays attached to the mesh as drops
leave the scene.

At 1280 × 800 with the fixed lens above, both studio captures showed a
broken crown at +0.35 s, a central jet with detached spray at +0.74 s
and broken polygonal crests at +2.5 s. The water cleared by +5 s.
The previous 320 small drops and densely spaced wave folds obscured
the silhouette. The larger, separated drops leave open space around
the crest. The separate landing check
(`--offline --capture-landing 1.035 0`) showed open ocean at 400 km
and 10 km and a clear horizon at 1.8 m, with no splash geometry.

#### Ripple scale

The two low-poly crests use one representative wavelength. Taking it
as the nominal fully opened crown foot radius (1.565 m times the
energy-based length scale) is a visual modeling choice. With gravity
`g = 9.81 m/s²`, the [deep-water dispersion relation](https://farside.ph.utexas.edu/teaching/336L/Fluid/node148.html)
gives crest speed `c = sqrt(g λ / (2π))` and period `T = λ / c`. This
describes crest motion. The model does not solve for a wave packet,
impact cavity or measured wave spectrum.

During initial entry, the source radius grows from the remnant radius
toward λ with the same exponential opening as the crown. The leading
crest adds `c t` to this radius and the second adds `c (t − T)` after
one period. Both rings stay centered at first contact. Their widths
and heights scale with λ and diminish over time. For the uniform model
λ is 1.565 m, c is 1.563 m/s and T is 1.001 s. The previous 2.6 m/s
and 0.67 s controls gave 1.74 m spacing but an inconsistent crest speed.

| Model | Remnant diameter (m) | Outer / inner diameter at +1.42 s (m) | Outer / inner diameter at +2.50 s (m) |
| --- | ---: | ---: | ---: |
| Uniform | 0.479 | 7.57 / 4.44 | 10.95 / 7.82 |
| Two-temperature | 0.515 | 8.00 / 4.61 | 11.51 / 8.13 |

Measure between opposite polygon vertices at the center of each foam
band. The distance across opposite flat sides is smaller by the factor
`cos(π/12)`. With `--capture-meteor`, compare `impact-scale`, `fall-scale`
and `ripples-scale`. The north-up camera covers 16 m vertically at sea
level, giving 50 px/m at 1280 × 800. Each of the five alternating bars
at lower left spans 1 m. They appear only in these scale captures.
The [GPU check](../tests/meteor.rs) samples the bars and the crests
at both times. The close tracking view foreshortens the rings.

### Optional fragmentation

```sh
cargo run -p apsinaut-physics --example fragmentation -- --strength-pa 5000000 > fragments.csv
```

The [experiment](../physics/examples/fragmentation.rs) requires a finite
positive strength in Pa. It splits once at the first nonterminal sample
with dynamic pressure at least that high. Detection is quantized to the
1/128 s grid. An unreachable strength (tested at 11 MPa) leaves the body
intact. The synthetic 2:1 mass split keeps density, position, velocity
and temperature. Each child then advances independently with its own
radius, drag and ablation. There is no separation impulse, shielding,
mutual gravity or further breakup. CSV groups the parent at the split
and the two child histories by body, with time measured from entry.

At 5 MPa the split occurred at 6.3515625 s, 31,335.693 m and
5,038,057.526 Pa. The 1,475.504651 kg parent yielded 983.669767 kg and
491.834884 kg. Measured mass and barycentric momentum residuals were
0 kg and 0 kg m/s, within the 1e−14 relative roundoff allowance.
The larger and smaller fragments crossed the sphere at 46.326770373 s
and 61.942105539 s, respectively.

### Phase 3 verification

- All 4,865 recorded frames matched headless telemetry exactly. Maximum
  radial error after rotation was 2.79 nm. Reconstructing the position
  after shifting the render origin at all three poses gave at most
  0.581 µm error. The 10 nm and 2 µm budgets cover f64 rotation at
  Earth scale and one f32 conversion at camera scale, respectively.
- At 9.375 s, 1×, 10×, 60× and 600× had identical accepted states,
  including velocity, temperature and mass. Rewinding by 2.001 s from
  mid-tick, pausing and advancing back to 9.375 s also reproduced the
  recording exactly. A 3600× tick spans the complete flight and holds
  the same refined endpoint. Peak dynamic pressure was 10,775,677.906 Pa.
- Formatting, the 21 physics tests, strict Clippy and workspace tests
  passed. The [GPU test](../tests/meteor.rs) was run separately and
  passed the timing, lens, body, wake and water occlusion checks.

## Verification for each implementation phase

Run the relevant checks from the repository root and record the results
alongside the scenario parameters, timestep and observed numerical errors.

```sh
cargo fmt --all -- --check
cargo test -p apsinaut-physics
cargo clippy -p apsinaut-physics --all-targets -- -D warnings
```

When the Bevy integration changes, also run `cargo test --workspace` and
record the fixed-camera checks. Keep capsule guidance, propulsion, lift
and attitude dynamics outside this experiment.
