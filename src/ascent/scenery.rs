//! Unindexed, flat-shaded scenery. All dimensions in local meters.
use super::{Layer, Paint};
use crate::earth::{RADIUS_M, indices, terrain_lift_m, terrain_lighting};
use bevy::{
    asset::RenderAssetUsages,
    math::DVec3,
    prelude::*,
    render::{render_resource::PrimitiveTopology, storage::ShaderBuffer},
};

// The patch origin is on the coast. Measure elevation along Earth's radius
// so the tangent plane's drop with distance cannot hide distant peaks.
fn terrain_vertex(local: Vec3) -> Vec3 {
    let radial = local.as_dvec3() + DVec3::Y * RADIUS_M;
    let radius = radial.length();
    let lift = terrain_lift_m(radius - RADIUS_M);
    (local.as_dvec3() + radial * (lift / radius)).as_vec3()
}

const FACETS: &[u8] = include_bytes!("../../assets/earth/wenchang-facets.bin");

fn terrain() -> Mesh {
    let data = include_bytes!("../../assets/earth/wenchang.bin");
    let count = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
    let (vertices, faces) = data[4..].split_at(count * 16);
    let (points, coast): (Vec<_>, Vec<_>) = vertices
        .as_chunks::<16>()
        .0
        .iter()
        .map(|v| {
            let [x, y, z, shore] =
                [0, 4, 8, 12].map(|i| f32::from_le_bytes(v[i..i + 4].try_into().unwrap()));
            (terrain_vertex(Vec3::new(x, y, z)), shore)
        })
        .unzip();
    let (faces, remainder) = faces.as_chunks::<11>();
    assert!(remainder.is_empty());
    let mut positions = Vec::with_capacity(faces.len() * 3);
    let mut shore_and_size = Vec::with_capacity(faces.len() * 3);
    let mut colors = Vec::with_capacity(faces.len() * 3);
    for face in faces {
        let corners = indices(face);
        let mut color = Color::srgb_u8(face[6], face[7], face[8])
            .to_linear()
            .to_f32_array();
        // Regional elevation in meters, or -1 for water.
        color[3] = -f32::from(i16::from_le_bytes([face[9], face[10]]));
        let [a, b, c] = corners.map(|i| points[i]);
        let size = (b - a).cross(c - a).length().sqrt();
        shore_and_size.extend(corners.map(|i| [coast[i], size]));
        positions.extend([a.to_array(), b.to_array(), c.to_array()]);
        colors.extend([color; 3]);
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, shore_and_size)
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_UV_1,
        terrain_lighting(
            &points,
            DVec3::Y * RADIUS_M,
            1.,
            faces.iter().map(|f| indices(f)),
        ),
    )
    .with_computed_flat_normals()
}

pub(super) fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Paint>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    let paint = materials.add(Paint {
        planet: Vec4::ZERO,
        facets: buffers.add(ShaderBuffer::new(
            FACETS.to_vec(),
            RenderAssetUsages::RENDER_WORLD,
        )),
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
    for (layer, mesh) in [(Layer::Sky, sky), (Layer::Terrain, terrain())] {
        commands.spawn((
            layer,
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(paint.clone()),
            Visibility::Hidden,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn distant_peaks_use_radial_elevation() {
        let origin = DVec3::Y * RADIUS_M;
        let up = DVec3::new(0.3, 0.95, 0.).normalize();
        let local = |height| up * (RADIUS_M + height) - origin;
        let lowland = local(500.).as_vec3();
        // Unmodified terrain should round-trip exactly.
        assert_eq!(terrain_vertex(lowland), lowland);
        let peak = terrain_vertex(local(4_000.).as_vec3());
        // Allow 25 cm for two f32 roundings about 1,920 km from Wenchang.
        assert!(peak.as_dvec3().distance(local(6_000.)) < 0.25);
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
