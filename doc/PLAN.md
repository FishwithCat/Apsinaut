# Meteoroid entry experiment

**Status** — Phase 1 implemented. The [headless Rust example](../physics/examples/meteor_entry.rs)
compares a spherical meteoroid's trajectory in vacuum and in a synthetic
atmosphere. Heating, mass loss and rendering remain planned.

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
cargo run -p apsinaut-physics --example meteor_entry -- --vacuum > vacuum.csv
cargo run -p apsinaut-physics --example meteor_entry > entry.csv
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

- [ ] Add a single uniform temperature and heat capacity. Begin with fixed
  mass. Specify the heating correlation, its units and validity range, the
  effective heated area, radiating area, emissivity and background temperature.
  Keep local heat flux (W/m²) separate from absorbed power (W).
- [ ] Verify constant-power heating against `ΔT = P * Δt / (m * cp)`. With
  radiation alone, temperature should approach the background temperature.
  Repeat the step convergence check for peak temperature.
- [ ] Introduce an explicit energy budget for ablation. Update mass, radius
  and drag area together at constant bulk density. Stop at a documented
  minimum mass before dividing by zero. Test that mass never increases and
  that disabling thermal effects reproduces phase 1.
- [ ] Extend CSV output with heat flux, temperature, radius and mass loss
  rate. Document sources and uncertainties for the atmosphere, heating law
  and material properties before interpreting the results quantitatively.

## Phase 3 — Bevy playback and optional fragmentation

- [ ] Replay the recorded trajectory first. Keep the existing
  [landing camera](../src/landing.rs) available. Interpolate for display
  only and subtract the render origin in double precision before conversion.
- [ ] Capture fixed views at entry, peak dynamic pressure and the last
  sample. Save camera pose, field of view, timestamp and any visible
  terrain mismatch. Use physical, unexaggerated terrain for future contact
  tests before depicting a ground strike.
- [ ] For live simulation, integrate through the [fixed clock](../src/simulation.rs).
  Compare accelerated and normal runs at equal simulated times. Restore
  a checkpoint and replay forward for backward jumps through dissipative flight.
- [ ] Add glow and a trail after playback matches telemetry. Treat breakup
  as a separate experiment with explicit strength inputs and tests for
  mass and momentum conservation at the split.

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
