//! Display-only bow shock. Length ratios are in current rock radii.
//! The synthetic gates require only the exponential atmosphere's density
//! and the velocity through co-rotating air. See doc/METEOR_REALISM_PLAN.md.
use super::DisplayPoint;
use bevy::{
    math::DVec3,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

pub struct Shock {
    /// Upstream unit vector in Earth-fixed axes. Undefined flow uses +X
    /// only as a finite mesh basis, with the shock dark.
    pub nose: DVec3,
    pub visibility: f64,
    pub gap_r: f64,
    pub thickness_r: f64,
}

impl Shock {
    pub fn new(p: DisplayPoint) -> Self {
        let speed = p.air_relative_velocity_m_s.length();
        let dense = smooth_gate(p.density_kg_m3, 1e-6, 1e-4);
        let fast = smooth_gate(speed, 350., 1_200.);
        // Widen the detached layer in thinner air or as the body slows.
        let spread = 1. - dense * smooth_gate(speed, 350., 18_000.);
        Self {
            nose: p
                .air_relative_velocity_m_s
                .try_normalize()
                .unwrap_or(DVec3::X),
            visibility: dense * fast,
            gap_r: 0.10 + 0.10 * spread,
            thickness_r: 0.32 + 0.20 * spread,
        }
    }
}

fn smooth_gate(x: f64, start: f64, end: f64) -> f64 {
    let t = ((x - start) / (end - start)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

// Sample the gas between two faceted paraboloids. Each sheet has its own
// depth test against the rock. UV stores fractional depth and light weight.
// The vertex shader translates each sheet along local +Z, the nose.
pub(super) fn mesh() -> Mesh {
    const SHEETS: u32 = 16;
    const SIDES: u32 = 16;
    const RINGS: u32 = 10;
    const CURVATURE: f32 = 0.44;
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uv = Vec::new();
    let mut indices = Vec::new();
    // Both sides emit. Opposite windings keep the rock's default backface culling.
    let mut triangle = |a, b, c| indices.extend([a, b, c, a, c, b]);
    for i in 0..SHEETS {
        let u = (i as f32 + 0.5) / SHEETS as f32;
        let weight = 6. * u * (1. - u) / SHEETS as f32;
        let tip = positions.len() as u32;
        positions.push([0., 0., 1.]);
        normals.push(Vec3::Z.to_array());
        uv.push([u, weight]);
        for ring in 1..=RINGS {
            let radius = 0.3 * ring as f32;
            let z = 1. - CURVATURE * radius * radius;
            let first = positions.len() as u32;
            for side in 0..SIDES {
                let (sin, cos) = (std::f32::consts::TAU * side as f32 / SIDES as f32).sin_cos();
                let (x, y) = (radius * cos, radius * sin);
                positions.push([x, y, z]);
                normals.push(
                    Vec3::new(2. * CURVATURE * x, 2. * CURVATURE * y, 1.)
                        .normalize()
                        .to_array(),
                );
                uv.push([u, weight * (-1.6 * radius * radius).exp()]);
                let a = first + side;
                let b = first + (side + 1) % SIDES;
                if ring == 1 {
                    triangle(tip, a, b);
                } else {
                    triangle(a - SIDES, a, b);
                    triangle(a - SIDES, b, b - SIDES);
                }
            }
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U32(indices))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::entry::Timeline;
    use apsinaut_physics::meteor_entry::ThermalModel;

    #[test]
    fn visibility_requires_both_dense_air_and_speed() {
        let mut p = Timeline::new(false, ThermalModel::Ablation).point(6.65625);
        let peak = Shock::new(p);
        assert_eq!(peak.visibility, 1.);
        // Unit-vector roundoff after normalization in f64.
        assert!((peak.nose.dot(p.air_relative_velocity_m_s.normalize()) - 1.).abs() < 1e-14);

        // Keep the optical proxy bright to test the independent display gates.
        p.density_kg_m3 = 0.;
        assert_eq!(Shock::new(p).visibility, 0.);
        p.density_kg_m3 = 5e-5;
        let thin = Shock::new(p);
        assert!(thin.visibility > 0. && thin.visibility < 1.);
        assert!(thin.gap_r > peak.gap_r && thin.thickness_r > peak.thickness_r);
        p.density_kg_m3 = 1.225;
        p.air_relative_velocity_m_s = DVec3::Y * 775.;
        // Exact midpoint of the cubic speed ramp.
        assert_eq!(Shock::new(p).visibility, 0.5);
        assert_eq!(Shock::new(p).nose, DVec3::Y);
        for speed in [350., 140., 0.] {
            p.air_relative_velocity_m_s = DVec3::X * speed;
            let slow = Shock::new(p);
            assert_eq!(slow.visibility, 0.);
            assert!(slow.nose.is_normalized());
        }
    }

    #[test]
    fn every_facet_clears_the_unit_sphere() {
        let mesh = mesh();
        let positions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let mut p = Timeline::new(false, ThermalModel::Ablation).point(5.);
        p.air_relative_velocity_m_s = DVec3::X * 20_000.;
        let gap = Shock::new(p).gap_r as f32;
        // Move all sheets to the innermost possible boundary. Each face
        // plane then bounds its triangle's minimum distance from the origin.
        // The remaining positive axial offsets only increase that distance.
        let vertices: Vec<_> = mesh
            .indices()
            .unwrap()
            .iter()
            .map(|i| Vec3::from(positions[i]) + Vec3::Z * gap)
            .collect();
        assert!(vertices.iter().any(|v| v.z < 0.));
        for &[a, b, c] in vertices.as_chunks::<3>().0 {
            let normal = (b - a).cross(c - a).normalize();
            // Reserve at least 5% of a radius for clearance after faceting.
            assert!(normal.dot(a).abs() > 1.05);
        }
    }
}
