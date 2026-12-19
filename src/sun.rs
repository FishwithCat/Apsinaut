//! Catalog entry and orientation. No rendering logic is specific to this star.
use crate::{
    body::{Body, Renderer},
    star::StarStyle,
};
use bevy::{math::DMat3, prelude::KeyCode};
use std::f64::consts::FRAC_PI_2;

const RADIUS_M: f64 = 695_700_000.; // IAU 2015 B3 nominal photospheric radius.

pub const BODY: Body = Body {
    key: KeyCode::KeyS,
    id: apsinaut_physics::BodyId::Sun,
    name: "Sun",
    radius_m: RADIUS_M,
    home: [0., 6., 2.85 * RADIUS_M],
    start_utc: "2026-03-23T03:00:00Z",
    globe_shots: &[
        ("disk", 0., 6., 2.85 * RADIUS_M),
        ("limb", 80., -20., 2.4 * RADIUS_M),
        ("polar", -45., 85., 3.6 * RADIUS_M),
        ("detail", 0., 6., 0.78 * RADIUS_M),
    ],
    atmosphere: false,
    capture_fov: 1.6_f32.to_radians(),
    rotation,
    renderer: Renderer::Star(StarStyle {
        tint: [1., 0.78, 0.36],
        activity: 1.,
    }),
};

// NAIF generic PCK 00011 body 10, rigid rotation. Approximate TDB by
// simulation time. Longitude zero is illustrative for procedural features.
fn rotation(seconds: f64) -> DMat3 {
    let w = (84.176 + 14.18440 * seconds / 86_400.).to_radians();
    let fixed = DMat3::from_rotation_z(-w)
        * DMat3::from_rotation_x(63.87_f64.to_radians() - FRAC_PI_2)
        * DMat3::from_rotation_z(-FRAC_PI_2 - 286.13_f64.to_radians());
    use bevy::math::DVec3;
    DMat3::from_cols(DVec3::Z, DVec3::X, DVec3::Y) * fixed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stellar_spin_has_the_configured_rate_and_orthogonal_axes() {
        let now = rotation(827_074_800.);
        let later = rotation(827_074_800. + 86_400.);
        let step = later * now.transpose();
        // The angles before subtraction are several thousand radians.
        // 1e-11 rad allows accumulated f64 trigonometric rounding.
        let expected = DMat3::from_rotation_y(-14.18440_f64.to_radians());
        assert!(step.abs_diff_eq(expected, 1e-11));
        // Multiplying three orthogonal matrices adds only a few ulps.
        assert!((now * now.transpose()).abs_diff_eq(DMat3::IDENTITY, 1e-14));
    }
}
