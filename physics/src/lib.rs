//! Newtonian Sun–Earth–Moon system, independent of Bevy and render origins.
//! The inertial origin is the initial three-body barycenter at rest. Axes
//! follow the J2000 equator (+X vernal equinox, +Z north, +Y completes
//! the right-handed frame). Epoch seconds count 86400 s per UTC day from
//! 2000-01-01 12:00 UTC, including for dates before that instant.

mod ephemeris;
mod frame;
pub mod meteor_entry;

pub use frame::SurfaceFrame;
use glam::DVec3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyId {
    Sun,
    Earth,
    Moon,
}

const BODIES: [BodyId; 3] = [BodyId::Sun, BodyId::Earth, BodyId::Moon];

// DE440 gravitational parameters (m³/s²), Earth and Moon converted from km³/s².
// https://ssd.jpl.nasa.gov/astro_par.html
const GM: [f64; 3] = [
    1.327_124_400_412_794_2e20,
    3.986_004_355_07e14,
    4.902_800_118e12,
];
const MAX_STEP_S: f64 = 5.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    pub position_m: DVec3,
    pub velocity_m_s: DVec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolarSystem {
    seconds: f64,
    states: [State; 3],
}

impl SolarSystem {
    /// Seed from offline ephemerides at seconds since J2000 noon UTC.
    /// The best supported interval is 1900–2100. See the project README.
    pub fn at(seconds: f64) -> Self {
        assert!(seconds.is_finite());
        Self {
            seconds,
            states: ephemeris::barycentric_states(seconds),
        }
    }

    pub fn seconds(&self) -> f64 {
        self.seconds
    }

    pub fn state(&self, body: BodyId) -> State {
        self.states[body as usize]
    }

    /// Acceleration of a massless probe in inertial m/s² at a barycentric
    /// position in meters. A point mass has no defined field at its center.
    pub fn gravity_at(&self, position_m: DVec3) -> Option<DVec3> {
        let mut result = DVec3::ZERO;
        for body in BODIES {
            let delta = self.state(body).position_m - position_m;
            if delta == DVec3::ZERO {
                return None;
            }
            result += inverse_square(delta) * GM[body as usize];
        }
        Some(result)
    }

    fn accelerations(&self) -> [DVec3; 3] {
        let mut a = [DVec3::ZERO; 3];
        // Evaluate each pair once, applying equal and opposite forces.
        for i in 0..3 {
            for j in i + 1..3 {
                let field = inverse_square(self.states[j].position_m - self.states[i].position_m);
                a[i] += GM[j] * field;
                a[j] -= GM[i] * field;
            }
        }
        a
    }

    /// Integrate a signed interval in seconds using velocity Verlet. Split
    /// accelerated ticks and manual time jumps into equal bounded substeps.
    pub fn advance(&mut self, elapsed_s: f64) {
        assert!(elapsed_s.is_finite());
        if elapsed_s == 0. {
            return;
        }
        let count = (elapsed_s.abs() / MAX_STEP_S).ceil() as u64;
        let dt = elapsed_s / count as f64;
        let mut acceleration = self.accelerations();
        for _ in 0..count {
            for (state, a) in self.states.iter_mut().zip(acceleration) {
                state.velocity_m_s += a * (0.5 * dt);
                state.position_m += state.velocity_m_s * dt;
            }
            acceleration = self.accelerations();
            for (state, a) in self.states.iter_mut().zip(acceleration) {
                state.velocity_m_s += a * (0.5 * dt);
            }
        }
        self.seconds += elapsed_s;
    }

    /// Sample two consecutive ticks at a fraction in [0, 1]. This copy is
    /// for presentation only and never feeds back into the integrator.
    pub fn interpolate(&self, next: &Self, fraction: f64) -> Self {
        let mut sample = *self;
        sample.seconds += (next.seconds - self.seconds) * fraction;
        for (s, end) in sample.states.iter_mut().zip(next.states) {
            s.position_m += (end.position_m - s.position_m) * fraction;
            s.velocity_m_s += (end.velocity_m_s - s.velocity_m_s) * fraction;
        }
        sample
    }
}

fn inverse_square(delta: DVec3) -> DVec3 {
    let r2 = delta.length_squared();
    delta / (r2 * r2.sqrt())
}

#[cfg(test)]
mod tests;
