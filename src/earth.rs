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

/// Extra radial displacement in meters for rendering, evaluated once per
/// terrain vertex from its source elevation above sea level in meters.
pub(crate) fn terrain_lift_m(elevation_m: f64) -> f64 {
    let t = ((elevation_m - 1_000.0) / 2_000.0).clamp(0.0, 1.0);
    let weight = t * t * (3.0 - 2.0 * t);
    0.5 * weight * elevation_m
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
        crate::view::GlobeLayer,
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

pub(crate) fn indices(face: &[u8]) -> [usize; 3] {
    [0, 2, 4].map(|i| u16::from_le_bytes([face[i], face[i + 1]]) as usize)
}

/// Per-corner elevation in meters and local shelter for orbital hillshading.
/// Positions are in mesh units, with the mesh origin given relative to Earth's
/// center in meters. Evaluate before duplicating corners for flat shading.
pub(crate) fn terrain_lighting(
    points: &[Vec3],
    origin_m: DVec3,
    unit_m: f64,
    faces: impl Iterator<Item = [usize; 3]> + Clone,
) -> Vec<[f32; 2]> {
    let height: Vec<_> = points
        .iter()
        .map(|p| ((origin_m + p.as_dvec3() * unit_m).length() - RADIUS_M).max(0.) as f32)
        .collect();
    let mut shelter = vec![[0.0_f32; 2]; points.len()];
    // Each interior vertex has one outgoing edge per neighbor. Average
    // signed grades so a valley darkens more than an open planar slope.
    for [a, b, c] in faces.clone() {
        for (i, j) in [(a, b), (b, c), (c, a)] {
            let run = points[i].distance(points[j]) * unit_m as f32;
            let grade = (height[j] - height[i]) / run.max(1.);
            shelter[i][0] += grade.clamp(-0.05, 0.05);
            shelter[i][1] += 1.;
        }
    }
    faces
        .flat_map(|face| {
            // Share one value across the face to keep the cut edges sharp.
            let occlusion = face
                .map(|i| {
                    let [sum, count] = shelter[i];
                    (sum / count).max(0.)
                })
                .iter()
                .sum::<f32>()
                / 3.;
            face.map(|i| [height[i], occlusion])
        })
        .collect()
}

fn globe_mesh(data: &[u8]) -> Mesh {
    let (vertices, faces) = records(data);
    let points: Vec<_> = vertices
        .iter()
        .map(|v| {
            let lon = f32::from_le_bytes(v[..4].try_into().unwrap());
            let lat = f32::from_le_bytes(v[4..8].try_into().unwrap());
            let height = f64::from(i16::from_le_bytes([v[8], v[9]]));
            let display_height = height + terrain_lift_m(height);
            render_position(position_m(lon.into(), lat.into(), display_height))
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
        positions.extend(indices(face).map(|i| points[i].to_array()));
        colors.extend([color; 3]);
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_UV_1,
        terrain_lighting(
            &points,
            DVec3::ZERO,
            RADIUS_M,
            faces.iter().map(|f| indices(f)),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::HashSet,
        f64::consts::{FRAC_PI_2, PI},
    };

    #[test]
    fn valleys_receive_more_occlusion_than_open_slopes() {
        let sample = |east: f32, west: f32, sides: f32| {
            let points = [
                Vec3::Y * 500.,
                Vec3::new(1000., 500. + east, 0.),
                Vec3::new(0., 500. + sides, -1000.),
                Vec3::new(-1000., 500. + west, 0.),
                Vec3::new(0., 500. + sides, 1000.),
            ];
            let faces = [[0, 1, 2], [0, 2, 3], [0, 3, 4], [0, 4, 1]];
            terrain_lighting(&points, DVec3::Y * RADIUS_M, 1., faces.into_iter())
        };
        let valley = sample(20., 20., 20.);
        let slope = sample(20., -20., 0.);
        // The bowl rises 20 m over 1 km in all four directions. On the
        // plane the east and west grades cancel. Allow 0.0001 for sphere
        // curvature and edge length rounding. The first face averages
        // this center with two exposed vertices.
        assert!((3. * valley[0][1] - 0.02).abs() < 0.0001);
        assert!(3. * slope[0][1] < 0.0001);
        assert_eq!(valley[0][1], valley[1][1]);
        assert_eq!(valley[0][1], valley[2][1]);
    }

    #[test]
    fn only_high_terrain_receives_a_bounded_lift() {
        // The endpoints and midpoint of the cubic are exact binary fractions.
        for h in [0., 8., 260., 1_000.] {
            assert_eq!(terrain_lift_m(h), 0.);
        }
        assert_eq!(terrain_lift_m(2_000.), 500.);
        assert_eq!(terrain_lift_m(3_000.), 1_500.);
        assert_eq!(terrain_lift_m(8_000.), 4_000.);
        // Across Earth's elevation range, preserve the ordering of peaks
        // and never add more than half the original elevation.
        let mut previous = 0.;
        for h in (1..=9_000).map(f64::from) {
            let lift = terrain_lift_m(h);
            assert!(lift >= previous && lift <= 0.5 * h);
            previous = lift;
        }
    }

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
