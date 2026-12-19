use bevy::{
    asset::RenderAssetUsages,
    math::DVec3,
    prelude::*,
    reflect::TypePath,
    render::render_resource::{AsBindGroup, PrimitiveTopology},
    shader::ShaderRef,
};

use crate::view::Orbit;

pub const RADIUS_M: f64 = 6_371_000.0;

/// Earth-fixed Cartesian position in meters. Angles in radians, positive east and
/// north. +Y is north, +Z crosses Greenwich at the equator, +X crosses 90° E.
pub fn position_m(lon: f64, lat: f64, height_m: f64) -> DVec3 {
    let (east, greenwich) = lon.sin_cos();
    let (north, equatorial) = lat.sin_cos();
    DVec3::new(equatorial * east, north, equatorial * greenwich) * (RADIUS_M + height_m)
}

/// The globe viewer uses Earth's center as render origin and one radius per unit.
pub fn render_position(position_m: DVec3) -> Vec3 {
    (position_m / RADIUS_M).as_vec3()
}

pub struct EarthPlugin;

impl Plugin for EarthPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<Surface>::default())
            .add_systems(Startup, spawn_earth)
            .add_systems(Update, select_detail.after(crate::view::navigate));
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct Surface {}

impl Material for Surface {
    fn vertex_shader() -> ShaderRef {
        "shaders/earth.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/earth.wesl".into()
    }
}

#[derive(Component)]
struct Earth {
    orbit: Handle<Mesh>,
    regional: Handle<Mesh>,
}

const ORBIT: &[u8] = include_bytes!("../assets/earth/orbit.bin");
const REGIONAL: &[u8] = include_bytes!("../assets/earth/regional.bin");

fn spawn_earth(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Surface>>,
) {
    let earth = Earth {
        orbit: meshes.add(globe_mesh(ORBIT)),
        regional: meshes.add(globe_mesh(REGIONAL)),
    };
    commands.spawn((
        Name::new("Earth"),
        Mesh3d(earth.orbit.clone()),
        MeshMaterial3d(materials.add(Surface {})),
        earth,
    ));
}

fn select_detail(orbit: Res<Orbit>, mut earth: Single<(&Earth, &mut Mesh3d)>) {
    let (levels, mesh) = &mut *earth;
    // Hysteresis prevents repeated switches at the boundary.
    if orbit.altitude_m < 5_000_000.0 && mesh.0 != levels.regional {
        mesh.0 = levels.regional.clone();
    } else if orbit.altitude_m > 5_500_000.0 && mesh.0 != levels.orbit {
        mesh.0 = levels.orbit.clone();
    }
}

// The baked mesh is little-endian. Both vertex (lon, lat, meters) and face
// (three u16 indices, RGB, water flag) records occupy ten bytes.
fn records(data: &[u8]) -> (&[[u8; 10]], &[[u8; 10]]) {
    let count = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
    let (items, remainder) = data[4..].as_chunks::<10>();
    assert!(remainder.is_empty());
    items.split_at(count)
}

fn indices(face: &[u8; 10]) -> [usize; 3] {
    [0, 2, 4].map(|i| u16::from_le_bytes([face[i], face[i + 1]]) as usize)
}

fn globe_mesh(data: &[u8]) -> Mesh {
    let (vertices, faces) = records(data);
    let points: Vec<_> = vertices
        .iter()
        .map(|v| {
            let lon = f32::from_le_bytes(v[..4].try_into().unwrap());
            let lat = f32::from_le_bytes(v[4..8].try_into().unwrap());
            let height = i16::from_le_bytes([v[8], v[9]]);
            render_position(position_m(lon.into(), lat.into(), height.into())).to_array()
        })
        .collect();

    // Duplicate corners so adjacent triangles can have distinct colors.
    let mut positions = Vec::with_capacity(faces.len() * 3);
    let mut colors = Vec::with_capacity(faces.len() * 3);
    for face in faces {
        let mut color = Color::srgb_u8(face[6], face[7], face[8])
            .to_linear()
            .to_f32_array();
        color[3] = face[9] as f32;
        positions.extend(indices(face).map(|i| points[i]));
        colors.extend([color; 3]);
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::HashSet,
        f64::consts::{FRAC_PI_2, PI},
    };

    #[test]
    fn earth_fixed_axes_and_date_line() {
        for (lon, lat, direction) in [
            (0.0, 0.0, DVec3::Z),
            (FRAC_PI_2, 0.0, DVec3::X),
            (0.0, FRAC_PI_2, DVec3::Y),
            (0.0, -FRAC_PI_2, DVec3::NEG_Y),
            (PI, 0.0, DVec3::NEG_Z),
            (-PI, 0.0, DVec3::NEG_Z),
        ] {
            let point = position_m(lon, lat, 1000.0);
            // 10 nm allows for f64 trig rounding at an Earth radius.
            assert!(point.distance(direction * 6_372_000.0) < 1e-8);
        }
    }

    #[test]
    fn both_globes_are_closed_and_outward_facing() {
        for data in [ORBIT, REGIONAL] {
            let (vertices, faces) = records(data);
            let mut edges = HashSet::new();
            let mesh = globe_mesh(data);
            let points = mesh
                .attribute(Mesh::ATTRIBUTE_POSITION)
                .unwrap()
                .as_float3()
                .unwrap();
            for (face, triangle) in faces.iter().zip(points.as_chunks::<3>().0) {
                let [a, b, c] = indices(face);
                for (i, j) in [(a, b), (b, c), (c, a)] {
                    assert!(edges.insert((i, j)));
                }
                let [p, q, r] = [0, 1, 2].map(|i| Vec3::from_array(triangle[i]).as_dvec3());
                assert!((q - p).cross(r - p).dot(p) > 0.0);
            }
            assert!(edges.iter().all(|&(i, j)| edges.contains(&(j, i))));
            assert_eq!(vertices.len() + faces.len(), edges.len() / 2 + 2);
        }
    }
}
