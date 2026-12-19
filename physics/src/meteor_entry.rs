//! A constant-mass spherical test particle entering Earth's atmosphere.
//! States use the crate's barycentric J2000 axes. Heights are radial distances
//! above a 6,371 km sphere, independent of terrain and rendering.
use crate::{BodyId, SolarSystem, State, SurfaceFrame};
use glam::DVec3;
use std::f64::consts::PI;

const EPOCH_S: f64 = 827_506_800.; // 2026-03-23 03:00 UTC since J2000 noon UTC
const EARTH_RADIUS_M: f64 = 6_371_000.;
const ENTRY_HEIGHT_M: f64 = 120_000.;
const STEP_S: f64 = 1. / 128.;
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
    Timeout,
}

/// SI telemetry since entry. Earth-relative speed excludes Earth's translation
/// only. Airspeed also excludes local rotation. Only the final sample has an event.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub elapsed_s: f64,
    pub height_m: f64,
    pub earth_relative_speed_m_s: f64,
    pub airspeed_m_s: f64,
    pub density_kg_m3: f64,
    pub dynamic_pressure_pa: f64,
    pub drag_acceleration_m_s2: f64,
    pub mass_kg: f64,
    pub event: Option<Event>,
}

/// Start at 0° E on the equator at 2026-03-23 03:00 UTC, moving east at
/// 20 km/s, 45° below horizontal. Includes the initial state, 1/128 s steps
/// and a single terminal sample at the refined crossing or 600 s timeout.
pub fn trajectory(atmosphere: Atmosphere) -> impl Iterator<Item = Sample> {
    samples(Flight::initial(), atmosphere, STEP_S)
}

fn samples(
    mut flight: Flight,
    atmosphere: Atmosphere,
    step_s: f64,
) -> impl Iterator<Item = Sample> {
    std::iter::successors(Some(flight.sample(atmosphere, None)), move |last| {
        if last.event.is_some() {
            return None;
        }
        let event = flight.advance(atmosphere, step_s);
        Some(flight.sample(atmosphere, event))
    })
}

struct Flow {
    velocity_m_s: DVec3,
    density_kg_m3: f64,
}

impl Flow {
    fn force_n(&self) -> DVec3 {
        -0.5 * self.density_kg_m3 * CD * AREA_M2 * self.velocity_m_s.length() * self.velocity_m_s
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

struct Flight {
    system: SolarSystem,
    particle: State,
    elapsed_s: f64,
}

impl Flight {
    fn initial() -> Self {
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
        Sample {
            elapsed_s: self.elapsed_s,
            height_m: self.height_m(),
            earth_relative_speed_m_s: self.particle.velocity_m_s.distance(earth.velocity_m_s),
            airspeed_m_s: flow.velocity_m_s.length(),
            density_kg_m3: flow.density_kg_m3,
            dynamic_pressure_pa: 0.5 * flow.density_kg_m3 * flow.velocity_m_s.length_squared(),
            drag_acceleration_m_s2: flow.force_n().length() / MASS_KG,
            mass_kg: MASS_KG,
            event,
        }
    }

    // Each Verlet snapshot starts from the same accepted state. Both middle
    // stages see the same bodies but evaluate drag at different velocities.
    fn rk4(&self, dt: f64, acceleration: impl Fn(&SolarSystem, State) -> DVec3) -> Self {
        let mut middle = self.system;
        middle.advance(dt / 2.);
        let mut end = self.system;
        end.advance(dt);

        let p1 = self.particle;
        let stage = |v: DVec3, a: DVec3, time: f64| State {
            position_m: p1.position_m + v * time,
            velocity_m_s: p1.velocity_m_s + a * time,
        };
        let a1 = acceleration(&self.system, p1);
        let p2 = stage(p1.velocity_m_s, a1, dt / 2.);
        let a2 = acceleration(&middle, p2);
        let p3 = stage(p2.velocity_m_s, a2, dt / 2.);
        let a3 = acceleration(&middle, p3);
        let p4 = stage(p3.velocity_m_s, a3, dt);
        let a4 = acceleration(&end, p4);
        let particle = stage(
            p1.velocity_m_s + 2. * (p2.velocity_m_s + p3.velocity_m_s) + p4.velocity_m_s,
            a1 + 2. * (a2 + a3) + a4,
            dt / 6.,
        );
        Self {
            system: end,
            particle,
            elapsed_s: self.elapsed_s + dt,
        }
    }

    fn advance(&mut self, atmosphere: Atmosphere, step_s: f64) -> Option<Event> {
        let trial = |dt| {
            self.rk4(dt, |system, particle| {
                let gravity = system
                    .gravity_at(particle.position_m)
                    .expect("particle outside point masses");
                // Vacuum needs the rotating frame only for telemetry.
                match atmosphere {
                    Atmosphere::Vacuum => gravity,
                    Atmosphere::Exponential => {
                        gravity + atmosphere.flow(system, particle).force_n() / MASS_KG
                    }
                }
            })
        };
        let dt = step_s.min(TIMEOUT_S - self.elapsed_s);
        let mut next = trial(dt);
        let start_height = self.height_m();
        let crossing = |height: f64| {
            if start_height > 0. && height <= 0. {
                Some(Event::SphereCrossing)
            } else if start_height < ENTRY_HEIGHT_M && height >= ENTRY_HEIGHT_M {
                Some(Event::OutwardCrossing)
            } else {
                None
            }
        };
        let Some(event) = crossing(next.height_m()) else {
            *self = next;
            return (self.elapsed_s >= TIMEOUT_S).then_some(Event::Timeout);
        };

        // Bisect with fresh integrations from the accepted start. A 10 ns
        // bracket spans at most 0.2 mm at the initial speed.
        let (mut lo, mut hi) = (0., dt);
        while hi - lo > 1e-8 {
            let mid = (lo + hi) / 2.;
            let candidate = trial(mid);
            if crossing(candidate.height_m()) == Some(event) {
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
