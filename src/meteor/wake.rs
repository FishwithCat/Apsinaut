//! Display-only deposits along accepted flight segments. Reconstruct just
//! the active window, even on a large jump or a live checkpoint rewind.
use super::{
    DisplayPoint, Layer, MeteorView,
    emission::{WAKE_FRACTION, gas_tint},
};
use crate::{
    body::SurfaceState,
    earth::{BODY, RADIUS_M},
    simulation::{SimulationClock, entry::Timeline},
    view::Orbit,
};
use bevy::{
    math::DVec3,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

const LIFETIME_S: f64 = 0.016;
const SPACING_M: f64 = 0.14;
const MAX_INTERVAL_S: f64 = 0.00004;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Gas,
    Grain,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Parcel {
    kind: Kind,
    birth_s: f64,
    // Earth-centered and co-rotating, +X east at Greenwich, +Y north.
    position_m: DVec3,
    velocity_m_s: DVec3,
    radius_m: f64,
    energy_j: f64,
    tint: DVec3,
}

impl Parcel {
    fn center_m(&self, age_s: f64) -> DVec3 {
        let drag_s = match self.kind {
            Kind::Gas => 0.0012,
            Kind::Grain => 0.003,
        };
        // Exact displacement for exponentially decaying air-relative velocity.
        self.position_m - self.velocity_m_s * drag_s * (-age_s / drag_s).exp_m1()
    }

    fn power_w(&self, age_s: f64) -> f64 {
        if !(0.0..LIFETIME_S).contains(&age_s) {
            return 0.;
        }
        let cooling_s = match self.kind {
            Kind::Gas => 0.0025,
            Kind::Grain => 0.0009,
        };
        // Shift the decay to reach zero at expiry. Its integral is energy_j.
        let end = (-LIFETIME_S / cooling_s).exp();
        let area_s = cooling_s * (1. - end) - LIFETIME_S * end;
        self.energy_j * ((-age_s / cooling_s).exp() - end) / area_s
    }
}

// Mix absolute segment and cell indices into one repeatable azimuth.
// The 1103 stride exceeds the largest cell count on the baseline flight.
fn transverse_direction(forward: DVec3, index: usize, cell: usize) -> DVec3 {
    let (right, up) = forward.any_orthonormal_pair();
    let seed = (index as u32).wrapping_mul(1103).wrapping_add(cell as u32);
    let phase = seed.wrapping_mul(0x9e37_79b9) ^ seed.wrapping_mul(0x85eb_ca6b);
    let (sin, cos) = (f64::from(phase) * std::f64::consts::TAU / 2_f64.powi(32)).sin_cos();
    right * cos + up * sin
}

fn deposit(
    index: usize,
    a: DisplayPoint,
    b: DisplayPoint,
    now_s: f64,
    spacing_m: f64,
    parcels: &mut Vec<Parcel>,
) {
    let dt = b.elapsed_s - a.elapsed_s;
    let distance_m = a.position_m.distance(b.position_m);
    // Resolve both the near field at entry and the cooling time at low speed.
    let count = (distance_m / spacing_m).max(dt / MAX_INTERVAL_S).ceil() as usize;
    let mix = |x: f64, y: f64, f: f64| x + (y - x) * f;
    for i in 0..count {
        let start = dt * i as f64 / count as f64;
        let end = (dt * (i + 1) as f64 / count as f64).min(now_s - a.elapsed_s);
        if end <= start {
            break;
        }
        let mid = (start + end) * 0.5;
        let birth_s = a.elapsed_s + mid;
        if now_s - birth_s >= LIFETIME_S {
            continue;
        }
        let f = mid / dt;
        // Midpoint power integrates a linear ramp exactly, including the
        // partial cell at the playhead. Never multiply by frame duration.
        let power = mix(a.light.optical_proxy_w, b.light.optical_proxy_w, f);
        let energy_j = power * WAKE_FRACTION * (end - start);
        if energy_j <= 0. {
            continue;
        }
        let loss = mix(a.light.loss_proxy_w, b.light.loss_proxy_w, f);
        let ejecta = mix(a.light.ejecta_power_w, b.light.ejecta_power_w, f);
        let velocity = a
            .air_relative_velocity_m_s
            .lerp(b.air_relative_velocity_m_s, f);
        // Release from the trailing surface. Use the same deterministic
        // transverse direction for the gas and its occasional grain.
        let radius_m = mix(a.radius_m, b.radius_m, f);
        let forward = velocity.try_normalize().unwrap_or(DVec3::X);
        let transverse = velocity.length() * transverse_direction(forward, index, i);
        let mut gas = Parcel {
            kind: Kind::Gas,
            birth_s,
            position_m: a.position_m.lerp(b.position_m, f) - radius_m * forward,
            velocity_m_s: velocity * 0.18 + 0.014 * transverse,
            radius_m: 1.45 * radius_m,
            energy_j,
            tint: gas_tint(loss, ejecta),
        };
        // Sparse visual tracers take a share of the existing ejecta light.
        // Absolute segment and cell indices make the spray seek-independent.
        if (i + index).is_multiple_of(16)
            && mix(a.mass_loss_rate_kg_s, b.mass_loss_rate_kg_s, f) > 0.
            && ejecta > 0.
        {
            let share = energy_j * 0.02 * ejecta / loss;
            parcels.push(Parcel {
                kind: Kind::Grain,
                velocity_m_s: 0.94 * velocity + 0.10 * transverse,
                radius_m: 0.045,
                energy_j: share,
                tint: DVec3::new(1., 0.36, 0.09),
                ..gas
            });
            gas.energy_j -= share;
        }
        parcels.push(gas);
    }
}

fn history(entry: &Timeline, now_s: f64) -> Vec<Parcel> {
    let mut parcels = Vec::new();
    for (index, a, b) in entry.segments(now_s - LIFETIME_S, now_s) {
        deposit(index, a, b, now_s, SPACING_M, &mut parcels);
    }
    parcels
}

/// Emission from the surviving deposits before layer isolation and exposure.
#[derive(Default)]
pub struct WakeLight {
    pub parcels: usize,
    pub grains: usize,
    pub power_w: f64,
}

impl WakeLight {
    pub fn sample(entry: &Timeline, now_s: f64) -> Self {
        let mut light = Self::default();
        for p in history(entry, now_s) {
            light.parcels += 1;
            light.grains += usize::from(p.kind == Kind::Grain);
            light.power_w += p.power_w(now_s - p.birth_s);
        }
        light
    }
}

// Each quad carries a camera-relative center, linear RGB and radius.
// The shader expands it in the view plane and applies a radial profile.
fn mesh(parcels: &[Parcel], now_s: f64, eye_m: DVec3) -> Mesh {
    const UNIT_W_M2: f64 = 8e6;
    let mut positions = Vec::with_capacity(4 * parcels.len());
    let mut colors = Vec::with_capacity(4 * parcels.len());
    let mut uv = Vec::with_capacity(4 * parcels.len());
    let mut indices = Vec::with_capacity(6 * parcels.len());
    for p in parcels {
        let age = now_s - p.birth_s;
        let center = BODY.render_position(p.center_m(age) - eye_m);
        let expansion = if p.kind == Kind::Gas { 190. } else { 0. };
        let radius_m = p.radius_m + expansion * age;
        // Integral of (1 - r²)³ on the unit disk is pi/4.
        let area_m2 = std::f64::consts::FRAC_PI_4 * radius_m.powi(2);
        let rgb = (p.tint * (p.power_w(age) / (area_m2 * UNIT_W_M2))).as_vec3();
        let i = positions.len() as u32;
        positions.extend([center.to_array(); 4]);
        colors.extend([rgb.extend((radius_m / RADIUS_M) as f32).to_array(); 4]);
        uv.extend([[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]]);
        indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
    }
    Mesh::new(PrimitiveTopology::TriangleList, default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
        .with_inserted_indices(Indices::U32(indices))
}

#[derive(Component, Default)]
pub(super) struct Wake {
    last: Option<(f64, DVec3)>,
}

pub(super) fn draw(
    view: Res<MeteorView>,
    clock: Res<SimulationClock>,
    time: Res<Time<Fixed>>,
    orbit: Res<Orbit>,
    surface: Res<SurfaceState>,
    mut meshes: ResMut<Assets<Mesh>>,
    wake: Single<(&Mesh3d, &mut Visibility, &mut Wake)>,
) {
    let (handle, mut visibility, mut wake) = wake.into_inner();
    let entry = clock.entry().unwrap();
    let t = entry.time(time.overstep_fraction_f64());
    let p = entry.point(t);
    if !matches!(view.layer, Layer::Combined | Layer::Wake) || p.height_m <= p.radius_m || t == 0. {
        *visibility = Visibility::Hidden;
        return;
    }
    let eye = orbit.observer_m(&BODY, &surface);
    if wake.last != Some((t, eye)) {
        let parcels = history(entry, t);
        if parcels.is_empty() {
            *visibility = Visibility::Hidden;
            return;
        }
        *meshes.get_mut(handle).unwrap() = mesh(&parcels, t, eye);
        wake.last = Some((t, eye));
    }
    *visibility = Visibility::Inherited;
}

#[cfg(test)]
mod tests {
    use super::*;
    use apsinaut_physics::meteor_entry::STEP_S;
    use apsinaut_physics::meteor_entry::ThermalModel;

    const PEAK_S: f64 = 6.65625;

    #[test]
    fn isolated_deposits_fade_and_expire() {
        let replay = Timeline::new(false, ThermalModel::Ablation);
        let pulse = history(&replay, PEAK_S);
        for kind in [Kind::Gas, Kind::Grain] {
            let p = pulse.iter().find(|p| p.kind == kind).unwrap();
            assert_eq!(p.power_w(-STEP_S), 0.);
            assert!(p.power_w(0.) > p.power_w(0.001));
            assert!(p.power_w(0.001) > p.power_w(0.01));
            assert!(p.power_w(0.01) > 0.);
            assert_eq!(p.power_w(LIFETIME_S), 0.);
            // Midpoint quadrature with 1 µs cells resolves even 900 µs
            // grain cooling to better than 1e-7 relative energy.
            let joules: f64 = (0..16_000)
                .map(|i| p.power_w((i as f64 + 0.5) * 1e-6) * 1e-6)
                .sum();
            assert!((joules / p.energy_j - 1.).abs() < 1e-7);
            let first = p.center_m(0.001);
            assert!(first.distance(p.position_m) > first.distance(p.center_m(0.002)));
        }
        assert!(history(&replay, 5.).iter().all(|p| p.kind == Kind::Gas));
        let end = replay.capture_times()[2];
        assert!(!history(&replay, end).is_empty());
        assert!(history(&replay, end + LIFETIME_S).is_empty());
    }

    #[test]
    fn partial_and_refined_segments_preserve_the_deposit() {
        let replay = Timeline::new(false, ThermalModel::Ablation);
        let end = replay.capture_times()[2];
        let last = replay.sample_times().rev().nth(1).unwrap();
        for (start, stop) in [(PEAK_S - STEP_S, PEAK_S), (last, end)] {
            let (a, b) = (replay.point(start), replay.point(stop));
            for t in [start + 0.371 * (stop - start), stop] {
                let expected = WAKE_FRACTION
                    * (t - start)
                    * (a.light.optical_proxy_w + replay.point(t).light.optical_proxy_w)
                    * 0.5;
                for spacing in [SPACING_M, SPACING_M * 0.5] {
                    let mut parcels = Vec::new();
                    deposit(0, a, b, t, spacing, &mut parcels);
                    let energy: f64 = parcels.iter().map(|p| p.energy_j).sum();
                    // Summing up to 2,100 f64 midpoint weights, including
                    // the grain split, permits 1e-12 relative roundoff.
                    assert!((energy / expected - 1.).abs() < 1e-12);
                    assert!(parcels.iter().all(|p| p.birth_s >= start && p.birth_s <= t));
                }
            }
        }
    }

    #[test]
    fn live_clock_rates_reproduce_recorded_parcels() {
        let expected = history(&Timeline::new(false, ThermalModel::Ablation), PEAK_S);
        let mut app = App::new();
        let mut fixed = Time::<Fixed>::from_hz(64.);
        fixed.advance_by(fixed.timestep());
        app.insert_resource(fixed)
            .add_plugins(crate::simulation::DynamicsPlugin);
        for index in 0..crate::simulation::RATES.len() {
            let mut clock = SimulationClock::at(BODY.start_utc, false).unwrap();
            clock.start_entry(true, ThermalModel::Ablation);
            clock.change_rate(index as isize);
            let tick_s = f64::from(clock.rate()) / 64.;
            app.insert_resource(clock);
            let ticks = (PEAK_S / tick_s).ceil() as usize;
            for _ in 0..ticks {
                app.world_mut().run_schedule(FixedUpdate);
            }
            let live = app.world().resource::<SimulationClock>().entry().unwrap();
            // The binary peak time lies inside the last tick, even when
            // that single tick spans the whole flight. Require exact replay.
            let fraction = (PEAK_S - live.time(0.)) / tick_s;
            assert_eq!(live.time(fraction), PEAK_S);
            assert_eq!(history(live, live.time(fraction)), expected);
        }
    }

    #[test]
    fn rewind_and_pause_restore_the_same_window() {
        let replay = Timeline::new(false, ThermalModel::Ablation);
        let mut clock = SimulationClock::at(BODY.start_utc, false).unwrap();
        clock.start_entry(true, ThermalModel::Ablation);
        let t = PEAK_S - 0.00123;
        let expected = history(&replay, t);
        assert!(
            expected
                .iter()
                .all(|p| (0.0..LIFETIME_S).contains(&(t - p.birth_s)))
        );
        assert!(expected.iter().any(|p| p.kind == Kind::Grain));
        // In this flight v < 20 km/s, hence <= 1117 cells per full
        // step and one extra grain per 16 cells. At most four segments
        // can intersect a 16 ms window, even at the fractional endpoint.
        assert!(expected.len() <= 4 * (1117 + 70));
        let mut jump = |to: f64, pause: bool| {
            clock.retime(1., to - clock.entry().unwrap().time(1.), pause);
            let live = clock.entry().unwrap();
            history(live, live.time(0.5))
        };
        // Identical checkpoints and cell indices must reproduce even the
        // partial deposit, grain velocity and birth position bit for bit.
        assert_eq!(jump(t, true), expected);
        assert_eq!(jump(t, false), expected);
        assert_ne!(jump(9., true), expected);
        assert_eq!(jump(t, false), expected);
        assert!(jump(0., false).is_empty());
        assert_eq!(jump(t, false), expected);
    }

    #[test]
    fn wake_energy_across_render_rates() {
        let replay = Timeline::new(false, ThermalModel::Ablation);
        let end = replay.capture_times()[2];
        let deposited = replay.point(end).light.optical_energy_j * WAKE_FRACTION;
        let mut energies = vec![];
        // Integrate actual age-dependent power sampled at render times,
        // including the final shortened frame and the residual afterglow.
        for hz in [30, 60, 120] {
            let mut previous = 0.;
            let mut previous_w = 0.;
            let mut energy = 0.;
            for frame in 1.. {
                let t = (frame as f64 / hz as f64).min(end + LIFETIME_S);
                let power = WakeLight::sample(&replay, t).power_w;
                energy += 0.5 * (previous_w + power) * (t - previous);
                if t == end + LIFETIME_S {
                    break;
                }
                previous = t;
                previous_w = power;
            }
            eprintln!("{hz} Hz: {energy:.3} J emitted, {deposited:.3} J deposited");
            energies.push(energy);
        }
        // Phase 7 allows 1% quadrature error across the sharp onset
        // of ablation, both pairwise and against the accepted integral.
        for a in &energies {
            assert!((a / deposited - 1.).abs() < 0.01);
            for b in &energies {
                assert!((a / b - 1.).abs() < 0.01);
            }
        }
    }
}
