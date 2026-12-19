//! Illustrative relief below the DEM resolution. Coordinates are body-fixed
//! meters on the reference sphere, independent of camera and render origin.
use super::BODY;
use crate::terrain::smooth;
use bevy::math::DVec3;

fn seed(cell: DVec3) -> u32 {
    let [x, y, z] = cell.as_ivec3().as_uvec3().to_array();
    let mut h = x.wrapping_mul(73856093) ^ y.wrapping_mul(19349663) ^ z.wrapping_mul(83492791);
    h = (h ^ (h >> 16)).wrapping_mul(0x7feb352d);
    h = (h ^ (h >> 15)).wrapping_mul(0x846ca68b);
    h ^ (h >> 16)
}

// Signed displacement in crater radii. A shallow floor, raised rim and
// tapered ejecta all meet with continuous height and slope.
fn crater(r: f64) -> f64 {
    -0.24 * (1. - smooth(0.15, 0.96, r)) + 0.065 * smooth(0.68, 1., r) * (1. - smooth(1., 1.45, r))
}

const SCALES_M: [f64; 8] = [2., 5., 13., 32., 80., 200., 500., 1250.];

pub(super) fn active(spacing: f64, survey_weight: f64) -> bool {
    spacing < 0.52 * if survey_weight == 1. { 32. } else { 1250. }
}

/// Sample the same Cartesian lattice on both sides of the date line and
/// at the poles. Each band fades before the mesh undersamples its features.
pub(super) fn relief_m(point: DVec3, spacing: f64, survey_weight: f64) -> f64 {
    if !active(spacing, survey_weight) {
        return 0.;
    }
    let mut height = 0.;
    let mut point = point;
    for size in SCALES_M {
        // Rotate the sampling axes between bands to avoid aligned ridges.
        let [x, y, z] = point.to_array();
        point = DVec3::new(
            x + 2. * y + 2. * z,
            2. * x + y - 2. * z,
            -2. * x + 2. * y - z,
        ) / 3.;
        let resolved = 1. - smooth(0.18, 0.52, spacing / size);
        // Keep only sub-post scales inside the high-resolution survey.
        let weight = if size < 59. {
            resolved
        } else {
            resolved * (1. - survey_weight)
        };
        if weight == 0. {
            continue;
        }
        let p = point / size;
        let origin = p.floor();
        let t = (p - origin).map(|v| smooth(0., 1., v));
        let mut noise = 0.;
        let mut bowl = 0.;
        let impacts = 1. - smooth(0.04, 0.13, spacing / size);
        for i in 0..8 {
            let corner = DVec3::new((i & 1) as f64, ((i >> 1) & 1) as f64, (i >> 2) as f64);
            let cell = origin + corner;
            let h = seed(cell);
            let random = |shift: u32| f64::from((h >> shift) & 255) / 255.;
            let w = DVec3::ONE - (t - corner).abs();
            noise += w.x * w.y * w.z * (random(0) - 0.5);
            if impacts == 0. || h & 1 == 0 {
                continue;
            }
            // Project nearby seeds to the sphere. The largest possible
            // support is less than one cell (0.14 jitter + 0.36 radial
            // correction + 1.45 * 0.32 rim), so eight corners suffice.
            let jitter = DVec3::new(random(8), random(16), random(24)) - 0.5;
            let center = (cell + jitter * 0.28) * size;
            let radius = (0.12 + 0.20 * random(0)) * size;
            let length = center.length();
            if (length - BODY.radius_m).abs() <= 0.36 * size {
                let d = point.distance(center * (BODY.radius_m / length));
                if d < 1.45 * radius {
                    bowl += radius * crater(d / radius);
                }
            }
        }
        let amplitude = if size <= 32. { 0.12 } else { 0.065 };
        height += weight * (amplitude * size * noise + impacts * bowl);
    }
    height
}
