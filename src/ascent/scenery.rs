//! The ascent and orbit share one progressive mesh and use different materials.
use super::{Layer, Paint};
use crate::earth::Earth;
use bevy::{camera::visibility::NoFrustumCulling, prelude::*};

pub(super) fn spawn(
    lighting: Res<crate::lighting::Lighting>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    earth: Res<Earth>,
    mut materials: ResMut<Assets<Paint>>,
) {
    let paint = materials.add(Paint {
        lighting: lighting.0.clone(),
        planet: Vec4::ZERO,
        facets: earth.facets.clone(),
    });
    let mut sky = Sphere::new(10_000_000.)
        .mesh()
        .ico(2)
        .unwrap()
        .with_inverted_winding()
        .unwrap();
    sky.insert_attribute(
        Mesh::ATTRIBUTE_COLOR,
        vec![[0., 0., 0., 2.]; sky.count_vertices()],
    );
    sky.insert_attribute(Mesh::ATTRIBUTE_UV_1, vec![[0., 0.]; sky.count_vertices()]);
    for (layer, mesh) in [
        (Layer::Sky, meshes.add(sky)),
        (Layer::Terrain, earth.mesh.clone()),
    ] {
        commands.spawn((
            layer,
            Mesh3d(mesh),
            NoFrustumCulling,
            MeshMaterial3d(paint.clone()),
            Visibility::Hidden,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::earth::{FACETS, full_patch as terrain};
    use bevy::mesh::VertexAttributeValues;
    use std::collections::HashSet;

    #[test]
    fn facet_tree_is_complete_and_within_shader_limits() {
        // Each GPU node consists of two little-endian vec4<f32> records.
        let (nodes, tail) = FACETS.as_chunks::<32>();
        assert!(tail.is_empty());
        let mut depth = vec![0; nodes.len()];
        depth[0] = 1;
        for (i, node) in nodes.iter().enumerate() {
            let data = node.as_chunks::<4>().0;
            let values = std::array::from_fn::<_, 8, _>(|j| f32::from_le_bytes(data[j]));
            assert!(values.iter().all(|v| v.is_finite()));
            let [x, y, _, first, land, _, _, depth_m] = values;
            assert!(x.hypot(y) > 0. && land >= 0. && depth_m >= 0.);
            assert!((1..=36).contains(&depth[i]));
            if first != 0. {
                let child = first as usize;
                // The baker restricts indices to exactly representable integers.
                assert_eq!(child as f32, first);
                assert!(child > i && child + 1 < nodes.len());
                assert_eq!(&depth[child..=child + 1], &[0, 0]);
                depth[child] = depth[i] + 1;
                depth[child + 1] = depth[i] + 1;
            }
        }
    }

    #[test]
    fn launch_site_blends_into_the_surrounding_mesh() {
        let mesh = terrain();
        let vertices = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let mut center = 0;
        let mut ring = 0;
        for tri in vertices.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(Vec3::from_array);
            let radius = ((a + b + c) / 3.).xz().length();
            if radius < 500. {
                center += 1;
            } else if radius < 1500. {
                ring += 1;
            }
        }
        // The annulus has eight times the disk area. Allow a 3x density
        // premium for shoreline cuts and gradual coarsening (previously 16.6x).
        assert!(center > 0 && center * 8 < ring * 3);
    }

    #[test]
    fn coastline_bends_and_the_headland_retains_relief() {
        let mesh = terrain();
        let vertices = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let Some(VertexAttributeValues::Float32x2(uv)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!("Missing coastal distances");
        };
        let mut shore = Vec::new();
        let mut peak = 0.0_f32;
        for (&position, &[distance, _]) in vertices.iter().zip(uv) {
            let p = Vec3::from_array(position);
            let radius = p.xz().length();
            if radius < 12_000. {
                peak = peak.max(p.y);
            }
            // Shore intersections are explicitly encoded with zero distance.
            if radius < 2000. && distance == 0. {
                shore.push(p.xz());
            }
        }
        // Leave room for resampling the ~260 m peak and sphere curvature.
        assert!(peak > 200.);
        let west = *shore.iter().min_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
        let east = *shore.iter().max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
        let chord = (east - west).normalize();
        // A 100 m bend is well above a few 10 m classification cells of noise.
        assert!(shore.iter().any(|&p| chord.perp_dot(p - west).abs() > 100.));
    }

    #[test]
    fn terrain_has_no_interior_boundary_or_inverted_face() {
        let mesh = terrain();
        let vertices = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let mut edges = HashSet::new();
        for tri in vertices.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|p| Vec3::from_array(p).as_dvec3());
            assert!((b - a).cross(c - a).y > 0.);
            for i in 0..3 {
                let p = tri[i];
                let q = tri[(i + 1) % 3];
                assert!(edges.insert((p.map(f32::to_bits), q.map(f32::to_bits))));
            }
        }
        // Unpaired edges are allowed only on the outer hull, beyond the
        // conservative 3,000 km visibility bound checked by the track test.
        for &(p, q) in &edges {
            if !edges.contains(&(q, p)) {
                let [x, _, z] = p.map(f32::from_bits);
                assert!(x.hypot(z) > 3_000_000.);
            }
        }
    }
}
