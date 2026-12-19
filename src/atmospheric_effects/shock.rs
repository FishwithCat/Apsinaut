//! Display-only bow shock. Length ratios are in reference radii.
//! The synthetic gates require only local atmospheric density
//! and the velocity through co-rotating air. See doc/METEOR_REALISM_PLAN.md.
use super::AtmosphericSample;
use bevy::{
    math::DVec3,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

/// Minimum gap and thickness in reference radii, before rarefaction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShockConfig {
    pub gap_r: f64,
    pub thickness_r: f64,
}

pub struct Shock {
    /// Upstream unit vector in body-fixed axes. Undefined flow uses +X
    /// only as a finite mesh basis, with the shock dark.
    pub nose: DVec3,
    pub visibility: f64,
    pub gap_r: f64,
    pub thickness_r: f64,
}

impl Shock {
    pub fn new(p: AtmosphericSample, config: ShockConfig) -> Self {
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
            gap_r: config.gap_r + 0.10 * spread,
            thickness_r: config.thickness_r + 0.20 * spread,
        }
    }
}

fn smooth_gate(x: f64, start: f64, end: f64) -> f64 {
    let t = ((x - start) / (end - start)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

// Four depth samples between the detached paraboloids. Stagger each
// octagon by half a side to form broad triangular faces around the nose.
pub(super) fn mesh() -> Mesh {
    const SHEETS: usize = 4;
    const SIDES: usize = 8;
    const RINGS: usize = 6;
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uv = Vec::new();
    let mut indices = Vec::new();
    for sheet in 0..SHEETS {
        let u = (sheet as f32 + 0.5) / SHEETS as f32;
        let weight = 6. * u * (1. - u) / SHEETS as f32;
        let mut face = |a: Vec3, b: Vec3, c: Vec3| {
            // Sample the radial falloff once per face. Shared edges meet
            // exactly, but their normals and emission stay discontinuous.
            let center = (a + b + c) / 3.;
            // Keep the broad outer triangles translucent over the rock.
            let emission = weight * (-1.95 * center.truncate().length_squared()).exp();
            let normal = (b - a).cross(c - a).normalize();
            let i = positions.len() as u32;
            positions.extend([a.to_array(), b.to_array(), c.to_array()]);
            normals.extend([normal.to_array(); 3]);
            uv.extend([[u, emission]; 3]);
            // Opposite windings emit from both sides with normal backface culling.
            indices.extend([i, i + 1, i + 2, i, i + 2, i + 1]);
        };
        let mut inner = [Vec3::Z; SIDES];
        for ring in 1..=RINGS {
            let radius = 0.48 * ring as f32;
            let outer: [Vec3; SIDES] = std::array::from_fn(|side| {
                let angle =
                    std::f32::consts::TAU * (side as f32 + 0.5 * ring as f32) / SIDES as f32;
                let (sin, cos) = angle.sin_cos();
                Vec3::new(radius * cos, radius * sin, 1. - 0.44 * radius * radius)
            });
            for j in 0..SIDES {
                let k = (j + 1) % SIDES;
                face(inner[k], outer[j], outer[k]);
                if ring > 1 {
                    face(inner[j], outer[j], inner[k]);
                }
            }
            inner = outer;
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
    use crate::{meteor::effects::SHOCK, simulation::entry::Timeline};
    use apsinaut_physics::meteor_entry::ThermalModel;

    #[test]
    fn visibility_requires_both_dense_air_and_speed() {
        let mut p = Timeline::new(false, ThermalModel::Ablation).point(6.65625);
        let peak = Shock::new(p.into(), SHOCK);
        assert_eq!(peak.visibility, 1.);
        // Unit-vector roundoff after normalization in f64.
        assert!((peak.nose.dot(p.air_relative_velocity_m_s.normalize()) - 1.).abs() < 1e-14);

        // Keep the optical proxy bright to test the independent display gates.
        p.density_kg_m3 = 0.;
        assert_eq!(Shock::new(p.into(), SHOCK).visibility, 0.);
        p.density_kg_m3 = 5e-5;
        let thin = Shock::new(p.into(), SHOCK);
        assert!(thin.visibility > 0. && thin.visibility < 1.);
        assert!(thin.gap_r > peak.gap_r && thin.thickness_r > peak.thickness_r);
        p.density_kg_m3 = 1.225;
        p.air_relative_velocity_m_s = DVec3::Y * 775.;
        // Exact midpoint of the cubic speed ramp.
        assert_eq!(Shock::new(p.into(), SHOCK).visibility, 0.5);
        assert_eq!(Shock::new(p.into(), SHOCK).nose, DVec3::Y);
        for speed in [350., 140., 0.] {
            p.air_relative_velocity_m_s = DVec3::X * speed;
            let slow = Shock::new(p.into(), SHOCK);
            assert_eq!(slow.visibility, 0.);
            assert!(slow.nose.is_normalized());
        }
    }

    #[test]
    fn each_shock_triangle_has_one_normal_and_emission_weight() {
        let cap = mesh();
        let normals = cap
            .attribute(Mesh::ATTRIBUTE_NORMAL)
            .unwrap()
            .as_float3()
            .unwrap();
        let bevy::mesh::VertexAttributeValues::Float32x2(uv) =
            cap.attribute(Mesh::ATTRIBUTE_UV_0).unwrap()
        else {
            unreachable!()
        };
        let indices: Vec<_> = cap.indices().unwrap().iter().collect();
        for &[a, b, c] in indices.as_chunks::<3>().0 {
            // The same values must reach all three vertices bit for bit.
            assert_eq!([normals[a]; 2], [normals[b], normals[c]]);
            assert_eq!([uv[a]; 2], [uv[b], uv[c]]);
            assert!(normals[a][2] > 0. && uv[a][1] > 0.);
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
        let gap = Shock::new(p.into(), SHOCK).gap_r as f32;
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
