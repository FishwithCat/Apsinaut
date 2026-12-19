//! Display-only light sources. All RGB values are linear before exposure.
//! See doc/METEOR_REALISM_PLAN.md for the synthetic power scales and bands.
use super::DisplayPoint;
use apsinaut_physics::meteor_entry::EMISSIVITY;
use bevy::math::{DVec3, Vec3};
use std::f64::consts::PI;

// Hemispherical graybody exitance (W/m²) in three rectangular response bands.
// Integrate pi times Planck radiance at 1 nm midpoints using SI constants.
fn visible_exitance(temperature_k: f64) -> DVec3 {
    const H: f64 = 6.626_070_15e-34;
    const C: f64 = 299_792_458.;
    const K: f64 = 1.380_649e-23;
    let band = |start_nm| {
        (start_nm..start_nm + 100)
            .map(|nm| {
                let wavelength_m = (f64::from(nm) + 0.5) * 1e-9;
                let exponent = H * C / (wavelength_m * K * temperature_k);
                2. * PI * EMISSIVITY * H * C * C * 1e-9 / (wavelength_m.powi(5) * exponent.exp_m1())
            })
            .sum()
    };
    DVec3::new(band(600), band(500), band(400))
}

pub(super) const WAKE_FRACTION: f64 = 0.25;

// Mix atmospheric and ablated-vapor colors at the time of emission.
pub(super) fn gas_tint(loss_w: f64, ejecta_w: f64) -> DVec3 {
    let vapor = if loss_w > 0. { ejecta_w / loss_w } else { 0. };
    DVec3::new(0.48, 0.74, 1.).lerp(DVec3::new(1., 0.46, 0.14), vapor)
}

pub struct Emission {
    pub surface_w: f64,
    pub head_w: f64,
    pub wake_w: f64,
    pub surface: Vec3,
    pub head: Vec3,
}

impl Emission {
    pub fn new(point: DisplayPoint, gas_scale: f64) -> Self {
        const SURFACE_UNIT_W_M2: f64 = 5_000.;
        const GAS_UNIT_W: f64 = 50e6;
        let bands = visible_exitance(point.surface_temperature_k);
        let light = point.light;
        let tint = gas_tint(light.loss_proxy_w, light.ejecta_power_w);
        let gas_w = gas_scale * light.optical_proxy_w;
        let head_w = (1. - WAKE_FRACTION) * gas_w;
        let wake_w = gas_w - head_w;
        Self {
            surface_w: 4. * PI * point.radius_m.powi(2) * bands.element_sum(),
            head_w,
            wake_w,
            surface: (bands / SURFACE_UNIT_W_M2).as_vec3(),
            head: (tint * (head_w / GAS_UNIT_W)).as_vec3(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::entry::Timeline;
    use apsinaut_physics::meteor_entry::ThermalModel;

    #[test]
    fn visible_bands_and_persistent_incandescence() {
        // 0.01 W/m² covers rounding and 1 nm midpoint quadrature against
        // a 0.01 nm reference at the ablation temperature.
        let bands = visible_exitance(2000.);
        assert!(
            (bands - DVec3::new(4618.464, 1480.734, 248.500))
                .abs()
                .max_element()
                < 0.01
        );
        assert!(visible_exitance(250.).cmplt(bands).all());
        let mut p = Timeline::new(false, ThermalModel::Ablation).point(9.);
        let hot = Emission::new(p, 1.);
        p.surface_temperature_k = 250.;
        let cold = Emission::new(p, 1.);
        assert_eq!(hot.head, cold.head);
        assert_eq!(hot.wake_w, cold.wake_w);
        p.surface_temperature_k = 2000.;
        p.light.loss_proxy_w = 0.;
        p.light.ejecta_power_w = 0.;
        p.light.optical_proxy_w = 0.;
        let residual = Emission::new(p, 1.);
        assert_eq!(residual.head, Vec3::ZERO);
        assert_eq!(residual.wake_w, 0.);
        assert_eq!(residual.surface, hot.surface);
        assert!(residual.surface_w > 0.);
    }

    #[test]
    fn power_split_preserves_the_unclamped_curve() {
        let replay = Timeline::new(false, ThermalModel::Ablation);
        for t in [0., 5., 6.65625, 9., 20.] {
            let p = replay.point(t);
            let light = Emission::new(p, 1.);
            // Allow 1e-12 relative rounding in the f64 power budget.
            assert!(((light.head_w + light.wake_w) / p.light.optical_proxy_w - 1.).abs() < 1e-12);
            // Multiplication by two is exact for these normal binary floats.
            let doubled = Emission::new(p, 2.);
            assert_eq!(doubled.head, light.head * 2.);
            assert_eq!(doubled.wake_w, light.wake_w * 2.);
            assert_eq!(doubled.surface, light.surface);
        }
    }
}
