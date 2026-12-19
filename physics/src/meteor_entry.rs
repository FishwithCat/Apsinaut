//! A spherical test particle entering Earth's atmosphere.
//! States use the crate's barycentric J2000 axes. Heights are radial distances
//! above a 6,371 km sphere, independent of terrain and rendering.
//! Use [`LightModel::sample`] on consecutive [`Sample`] values for a relative light curve.
mod light;
mod thermal;

use crate::{BodyId, SolarSystem, State, SurfaceFrame};
use glam::{DVec2, DVec3};
pub use light::{LightModel, LightPeak, LightSample};
use std::f64::consts::PI;
pub use thermal::{
    CONDUCTIVITY_W_M_K, EMISSIVITY, SHELL_DEPTH_M, SPECIFIC_HEAT_J_KG_K, ThermalModel,
};
use thermal::{MIN_MASS_KG, Sphere};

const EPOCH_S: f64 = 827_506_800.; // 2026-03-23 03:00 UTC since J2000 noon UTC
const EARTH_RADIUS_M: f64 = 6_371_000.;
const ENTRY_HEIGHT_M: f64 = 120_000.;
/// Nominal duration of an accepted integration step in seconds.
pub const STEP_S: f64 = 1. / 128.;
const TIMEOUT_S: f64 = 600.;

const DIAMETER_M: f64 = 1.;
const BULK_DENSITY_KG_M3: f64 = 3_300.;
const RADIUS_M: f64 = DIAMETER_M / 2.;
const AREA_M2: f64 = PI * RADIUS_M * RADIUS_M;
const MASS_KG: f64 = BULK_DENSITY_KG_M3 * (4. / 3. * AREA_M2 * RADIUS_M);
const CD: f64 = 1.;

/// Both fixtures report airspeed relative to the co-rotating frame.
#[derive(Clone, Copy, Debug)]
pub enum Atmosphere {
    Vacuum,
    /// Synthetic test profile with sea-level density 1.225 kg/m³ and scale height 8.5 km.
    Exponential,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Downward crossing of the reference sphere, independent of terrain.
    SphereCrossing,
    /// Outward crossing of 120 km after entry, regardless of orbital energy.
    OutwardCrossing,
    /// The remaining mass reached the numerical cutoff of 0.001 kg.
    MinimumMass,
    Timeout,
}

/// SI telemetry since entry. Earth-relative speed excludes Earth's translation
/// only. Airspeed also excludes local rotation. Only the final sample has an event.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub elapsed_s: f64,
    pub height_m: f64,
    pub earth_relative_speed_m_s: f64,
    /// Body velocity relative to co-rotating air, in J2000 axes (m/s).
    pub air_relative_velocity_m_s: DVec3,
    pub airspeed_m_s: f64,
    pub density_kg_m3: f64,
    pub dynamic_pressure_pa: f64,
    pub drag_acceleration_m_s2: f64,
    pub mass_kg: f64,
    /// Absorbed kinetic energy flux per projected area, zero if disabled.
    pub heat_flux_w_m2: f64,
    /// Heat flux integrated over the disk, before radiation losses.
    pub absorbed_power_w: f64,
    /// Surface temperature in K (uniform temperature in the controls).
    pub temperature_k: f64,
    /// Equals the surface temperature when there is no distinct core.
    pub core_temperature_k: f64,
    pub shell_mass_kg: f64,
    pub core_mass_kg: f64,
    /// Sensible energies relative to 0 K, excluding latent heat.
    pub shell_energy_j: f64,
    pub core_energy_j: f64,
    /// Internal heat flow into the core, positive for a hotter shell.
    pub conduction_w: f64,
    /// Signed low-speed heat flow from air into the surface.
    pub air_exchange_w: f64,
    pub radius_m: f64,
    /// Instantaneous rate of material removal, positive for decreasing mass.
    pub mass_loss_rate_kg_s: f64,
    pub event: Option<Event>,
}

/// Start at 0° E on the equator at 2026-03-23 03:00 UTC, moving east at
/// 20 km/s, 45° below horizontal. Includes the initial state, 1/128 s steps
/// and one terminal sample at a crossing, the mass cutoff or 600 s timeout.
/// Uses the full heating and ablation model.
pub fn trajectory(atmosphere: Atmosphere) -> impl Iterator<Item = Sample> {
    trajectory_with_thermal(atmosphere, ThermalModel::Ablation)
}

/// Same initial conditions and step as [`trajectory`], with selectable heat
/// exchange. Use [`ThermalModel::Disabled`] for the Phase 1 trajectory.
pub fn trajectory_with_thermal(
    atmosphere: Atmosphere,
    model: ThermalModel,
) -> impl Iterator<Item = Sample> {
    Entry::new(atmosphere, model)
        .frames()
        .map(|frame| frame.sample)
}

/// One accepted state in barycentric J2000 axes (m, m/s), with the matching
/// Sun, Earth and Moon at the same instant. Elapsed time starts at 2026-03-23 03:00 UTC.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub system: SolarSystem,
    pub particle: State,
    pub sample: Sample,
}

/// Clone to checkpoint both integrators, including the thermal state.
/// Only forward steps are defined for dissipative flight.
#[derive(Clone)]
pub struct Entry {
    flight: Flight,
    atmosphere: Atmosphere,
    event: Option<Event>,
}

impl Entry {
    pub fn new(atmosphere: Atmosphere, model: ThermalModel) -> Self {
        Self {
            flight: Flight::initial(model),
            atmosphere,
            event: None,
        }
    }

    pub fn frame(&self) -> Frame {
        Frame {
            system: self.flight.system,
            particle: self.flight.particle,
            sample: self.flight.sample(self.atmosphere, self.event),
        }
    }

    /// Advance by 1/128 s, shortened only at a terminal event.
    pub fn step(&mut self) -> Option<Frame> {
        if self.event.is_some() {
            return None;
        }
        self.event = self.flight.advance(self.atmosphere, STEP_S);
        Some(self.frame())
    }

    /// Include the current state and exactly one terminal frame.
    pub fn frames(mut self) -> impl Iterator<Item = Frame> {
        std::iter::successors(Some(self.frame()), move |_| self.step())
    }
}

/// Separate synthetic breakup experiment on the exponential ablation run.
/// Split once at the first accepted dynamic pressure >= strength (Pa).
/// Both children inherit the parent's temperature and velocity. There is
/// no separation impulse or mutual shielding. The 2:1 mass ratio gives
/// different area-to-mass ratios, so the subsequent drag separates them.
pub fn fragmentation(strength_pa: f64) -> Result<Option<(Frame, [Entry; 2])>, &'static str> {
    if !strength_pa.is_finite() || strength_pa <= 0. {
        return Err("Expected a finite positive strength in Pa");
    }
    let mut entry = Entry::new(Atmosphere::Exponential, ThermalModel::Ablation);
    let mut parent = entry.frame();
    while parent.sample.event.is_none() {
        if parent.sample.dynamic_pressure_pa >= strength_pa {
            let small = parent.sample.mass_kg / 3.;
            if small <= MIN_MASS_KG {
                break;
            }
            let mut children = [entry.clone(), entry];
            children[0].flight.sphere.mass_kg = parent.sample.mass_kg - small;
            children[1].flight.sphere.mass_kg = small;
            return Ok(Some((parent, children)));
        }
        parent = entry.step().unwrap();
    }
    Ok(None)
}

#[derive(Default)]
struct Flow {
    velocity_m_s: DVec3,
    density_kg_m3: f64,
}

impl Flow {
    fn force_n(&self, area_m2: f64) -> DVec3 {
        -0.5 * self.density_kg_m3 * CD * area_m2 * self.velocity_m_s.length() * self.velocity_m_s
    }
}

impl Atmosphere {
    fn density_kg_m3(self, height_m: f64) -> f64 {
        match self {
            Self::Vacuum => 0.,
            Self::Exponential => 1.225 * (-height_m / 8_500.).exp(),
        }
    }

    fn flow(self, system: &SolarSystem, particle: State) -> Flow {
        let earth = system.state(BodyId::Earth);
        let offset = particle.position_m - earth.position_m;
        // Differentiate the inertial position of the same Earth-fixed point
        // over a centered one-second interval, avoiding barycentric cancellation.
        const HALF_SPAN_S: f64 = 0.5;
        let t = system.seconds();
        let fixed = SurfaceFrame::Earth.rotation(t) * offset;
        let inertial = |time| SurfaceFrame::Earth.rotation(time).transpose() * fixed;
        let rotation_m_s =
            (inertial(t + HALF_SPAN_S) - inertial(t - HALF_SPAN_S)) / (2. * HALF_SPAN_S);
        Flow {
            velocity_m_s: particle.velocity_m_s - earth.velocity_m_s - rotation_m_s,
            density_kg_m3: self.density_kg_m3(offset.length() - EARTH_RADIUS_M),
        }
    }
}

#[derive(Clone)]
struct Flight {
    system: SolarSystem,
    particle: State,
    sphere: Sphere,
    elapsed_s: f64,
}

impl Flight {
    fn initial(model: ThermalModel) -> Self {
        let system = SolarSystem::at(EPOCH_S);
        let earth = system.state(BodyId::Earth);
        let to_inertial = SurfaceFrame::Earth.rotation(EPOCH_S).transpose();
        // At the prime meridian on the equator, +X is east and +Z is up.
        let (down, east) = 45_f64.to_radians().sin_cos();
        let particle = State {
            position_m: earth.position_m
                + to_inertial * (DVec3::Z * (EARTH_RADIUS_M + ENTRY_HEIGHT_M)),
            velocity_m_s: earth.velocity_m_s
                + to_inertial * (DVec3::new(east, 0., -down) * 20_000.),
        };
        Self {
            system,
            particle,
            sphere: Sphere::initial(model),
            elapsed_s: 0.,
        }
    }

    fn height_m(&self) -> f64 {
        self.particle
            .position_m
            .distance(self.system.state(BodyId::Earth).position_m)
            - EARTH_RADIUS_M
    }

    fn sample(&self, atmosphere: Atmosphere, event: Option<Event>) -> Sample {
        let earth = self.system.state(BodyId::Earth);
        let flow = atmosphere.flow(&self.system, self.particle);
        let heat = self.sphere.heat(&flow);
        let core_mass_kg = self.sphere.core_mass_kg();
        let shell_mass_kg = self.sphere.mass_kg - core_mass_kg;
        Sample {
            elapsed_s: self.elapsed_s,
            height_m: self.height_m(),
            earth_relative_speed_m_s: self.particle.velocity_m_s.distance(earth.velocity_m_s),
            air_relative_velocity_m_s: flow.velocity_m_s,
            airspeed_m_s: flow.velocity_m_s.length(),
            density_kg_m3: flow.density_kg_m3,
            dynamic_pressure_pa: 0.5 * flow.density_kg_m3 * flow.velocity_m_s.length_squared(),
            drag_acceleration_m_s2: flow.force_n(self.sphere.area_m2()).length()
                / self.sphere.mass_kg,
            mass_kg: self.sphere.mass_kg,
            heat_flux_w_m2: heat.flux_w_m2,
            absorbed_power_w: heat.absorbed_w,
            temperature_k: self.sphere.temperature_k,
            core_temperature_k: self.sphere.core_temperature_k,
            shell_mass_kg,
            core_mass_kg,
            shell_energy_j: shell_mass_kg * SPECIFIC_HEAT_J_KG_K * self.sphere.temperature_k,
            core_energy_j: core_mass_kg * SPECIFIC_HEAT_J_KG_K * self.sphere.core_temperature_k,
            conduction_w: self.sphere.conduction_w(),
            air_exchange_w: heat.air_exchange_w,
            radius_m: self.sphere.radius_m(),
            mass_loss_rate_kg_s: self.sphere.mass_loss_kg_s(heat.net_w),
            event,
        }
    }

    // Each Verlet snapshot starts from the same accepted state. Both middle
    // stages see the same bodies but different velocities and thermal states.
    fn rk4(&self, dt: f64, rates: impl Fn(&SolarSystem, State, Sphere) -> (DVec3, f64)) -> Self {
        let mut middle = self.system;
        middle.advance(dt / 2.);
        let mut end = self.system;
        end.advance(dt);

        let p1 = self.particle;
        // Integrate external energy (J) and core temperature (K) with
        // identical RK weights. Surface energy follows by conservation.
        let rates = |system: &SolarSystem, particle, sphere: Sphere| {
            let (a, power_w) = rates(system, particle, sphere);
            (a, DVec2::new(power_w, sphere.core_rate_k_s()))
        };
        let stage = |v: DVec3, a: DVec3, thermal: DVec2, time: f64| {
            let particle = State {
                position_m: p1.position_m + v * time,
                velocity_m_s: p1.velocity_m_s + a * time,
            };
            (
                particle,
                self.sphere.with_energy(thermal.x * time, thermal.y * time),
            )
        };
        let (a1, w1) = rates(&self.system, p1, self.sphere);
        let (p2, s2) = stage(p1.velocity_m_s, a1, w1, dt / 2.);
        let (a2, w2) = rates(&middle, p2, s2);
        let (p3, s3) = stage(p2.velocity_m_s, a2, w2, dt / 2.);
        let (a3, w3) = rates(&middle, p3, s3);
        let (p4, s4) = stage(p3.velocity_m_s, a3, w3, dt);
        let (a4, w4) = rates(&end, p4, s4);
        let (particle, sphere) = stage(
            p1.velocity_m_s + 2. * (p2.velocity_m_s + p3.velocity_m_s) + p4.velocity_m_s,
            a1 + 2. * (a2 + a3) + a4,
            w1 + 2. * (w2 + w3) + w4,
            dt / 6.,
        );
        Self {
            system: end,
            particle,
            sphere,
            elapsed_s: self.elapsed_s + dt,
        }
    }

    fn advance(&mut self, atmosphere: Atmosphere, step_s: f64) -> Option<Event> {
        let trial = |dt| {
            self.rk4(dt, |system, particle, sphere| {
                let gravity = system
                    .gravity_at(particle.position_m)
                    .expect("particle outside point masses");
                // Radiation still acts in vacuum. Only telemetry needs the
                // rotating frame there, since drag and heat input both vanish.
                let flow = match atmosphere {
                    Atmosphere::Vacuum => Flow::default(),
                    Atmosphere::Exponential => atmosphere.flow(system, particle),
                };
                let drag = flow.force_n(sphere.area_m2()) / sphere.mass_kg;
                (gravity + drag, sphere.heat(&flow).net_w)
            })
        };
        let dt = step_s.min(TIMEOUT_S - self.elapsed_s);
        let mut next = trial(dt);
        let start_height = self.height_m();
        let crossing = |flight: &Flight| {
            let height = flight.height_m();
            if flight.sphere.mass_kg <= MIN_MASS_KG {
                Some(Event::MinimumMass)
            } else if start_height > 0. && height <= 0. {
                Some(Event::SphereCrossing)
            } else if start_height < ENTRY_HEIGHT_M && height >= ENTRY_HEIGHT_M {
                Some(Event::OutwardCrossing)
            } else {
                None
            }
        };
        let Some(mut event) = crossing(&next) else {
            *self = next;
            return (self.elapsed_s >= TIMEOUT_S).then_some(Event::Timeout);
        };

        // Bisect with fresh integrations from the accepted start. A 10 ns
        // bracket spans at most 0.2 mm at the initial speed.
        let (mut lo, mut hi) = (0., dt);
        while hi - lo > 1e-8 {
            let mid = (lo + hi) / 2.;
            let candidate = trial(mid);
            // Another event may precede the one found at the end of the step.
            if let Some(first) = crossing(&candidate) {
                event = first;
                hi = mid;
                next = candidate;
            } else {
                lo = mid;
            }
        }
        *self = next;
        Some(event)
    }
}

#[cfg(test)]
mod tests;
