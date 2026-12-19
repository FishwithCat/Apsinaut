//! Rotation of inertial vectors into the same local axes used by terrain.
use crate::{BodyId, SolarSystem, ephemeris::tt_days};
use glam::{DMat3, DVec3};
use sofars::{
    consts::{DAYSEC, DJ00, DJC},
    pnp::c2t00b,
};
use std::f64::consts::FRAC_PI_2;

#[derive(Clone, Copy, Debug)]
pub enum SurfaceFrame {
    Earth,
    Moon,
}

impl SurfaceFrame {
    /// Rotation from J2000 to body-fixed axes (+X at 90° E, +Y north,
    /// +Z at 0° E on the equator). Translate points to body center first.
    pub fn rotation(self, seconds: f64) -> DMat3 {
        let tt = tt_days(seconds);
        let fixed = match self {
            Self::Earth => {
                // SOFA matrices are row-major. Use UTC for UT1, no polar motion.
                let rows = c2t00b(DJ00, tt, DJ00, seconds / DAYSEC, 0., 0.);
                DMat3::from_cols_array_2d(&rows).transpose()
            }
            Self::Moon => lunar_rotation(tt),
        };
        // Conventional body-fixed (prime meridian, east, north) -> (east, north, prime).
        DMat3::from_cols(DVec3::Z, DVec3::X, DVec3::Y) * fixed
    }

    pub fn body(self) -> BodyId {
        match self {
            Self::Earth => BodyId::Earth,
            Self::Moon => BodyId::Moon,
        }
    }

    /// Unit vector from the selected body's center towards the Sun.
    pub fn sun_direction(self, system: &SolarSystem) -> DVec3 {
        let delta = system.state(BodyId::Sun).position_m - system.state(self.body()).position_m;
        self.rotation(system.seconds()) * delta.normalize()
    }
}

// IAU Moon pole and prime meridian, NAIF generic PCK 00011, bodies 3/301.
// https://naif.jpl.nasa.gov/pub/naif/generic_kernels/pck/pck00011.tpc
fn lunar_rotation(days: f64) -> DMat3 {
    // Phase (degrees), rate (degrees/century), RA, declination and
    // prime meridian periodic amplitudes (degrees), E1 through E13.
    const TERMS: [[f64; 5]; 13] = [
        [125.045, -1935.5364525, -3.8787, 1.5419, 3.5610],
        [250.089, -3871.072905, -0.1204, 0.0239, 0.1208],
        [260.008, 475263.3328725, 0.0700, -0.0278, -0.0642],
        [176.625, 487269.629985, -0.0172, 0.0068, 0.0158],
        [357.529, 35999.0509575, 0., 0., 0.0252],
        [311.589, 964468.49931, 0.0072, -0.0029, -0.0066],
        [134.963, 477198.869325, 0., 0.0009, -0.0047],
        [276.617, 12006.300765, 0., 0., -0.0046],
        [34.226, 63863.5132425, 0., 0., 0.0028],
        [15.134, -5806.6093575, -0.0052, 0.0008, 0.0052],
        [119.743, 131.84064, 0., 0., 0.0040],
        [239.961, 6003.1503825, 0., 0., 0.0019],
        [25.053, 473327.79642, 0.0043, -0.0009, -0.0044],
    ];
    let t = days / DJC;
    let mut ra = 269.9949 + 0.0031 * t;
    let mut dec = 66.5392 + 0.0130 * t;
    let mut w = 38.3213 + (13.17635815 - 1.4e-12 * days) * days;
    for [phase, rate, a, b, c] in TERMS {
        let (sin, cos) = (phase + rate * t).to_radians().sin_cos();
        ra += a * sin;
        dec += b * cos;
        w += c * sin;
    }
    DMat3::from_rotation_z(-w.to_radians())
        * DMat3::from_rotation_x(dec.to_radians() - FRAC_PI_2)
        * DMat3::from_rotation_z(-FRAC_PI_2 - ra.to_radians())
}
