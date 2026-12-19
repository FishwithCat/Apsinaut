pub(crate) mod dem;
mod lod;
use bevy::{
    camera::visibility::NoFrustumCulling,
    math::DVec3,
    prelude::*,
    reflect::TypePath,
    render::{render_resource::AsBindGroup, storage::ShaderBuffer},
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

/// The same periodic wave lattice covers both poles and the date line.
fn ocean_origin(eye: DVec3) -> Vec3 {
    eye.rem_euclid(DVec3::splat(4096.)).as_vec3()
}

/// Globe transforms and camera-relative offsets use one radius per unit.
pub fn render_position(position_m: DVec3) -> Vec3 {
    (position_m / RADIUS_M).as_vec3()
}

/// Maximum extra radial displacement in meters for distant terrain.
pub(crate) fn terrain_lift_m(elevation_m: f64) -> f64 {
    let t = ((elevation_m - 1_000.0) / 2_000.0).clamp(0.0, 1.0);
    let weight = t * t * (3.0 - 2.0 * t);
    0.5 * weight * elevation_m
}

pub struct EarthPlugin;

impl Plugin for EarthPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<Surface>::default())
            .init_resource::<Earth>()
            .init_resource::<dem::Stream>()
            .add_systems(Startup, spawn_earth)
            .add_systems(
                Update,
                (stream_detail, select_detail)
                    .chain()
                    .after(crate::view::navigate),
            );
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct Surface {
    #[storage(2, read_only)]
    lighting: Handle<ShaderBuffer>,

    #[uniform(0)]
    terrain: Vec4,
    #[uniform(0)]
    ocean: Vec4,
}

impl Material for Surface {
    fn vertex_shader() -> ShaderRef {
        "shaders/earth.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/earth.wesl".into()
    }
}

#[derive(Resource)]
struct Earth {
    planet: lod::Planet,
    material: Handle<Surface>,
}

impl FromWorld for Earth {
    fn from_world(world: &mut World) -> Self {
        dem::overview_cells();
        Self {
            planet: lod::Planet::load(),
            material: world.resource::<Assets<Surface>>().reserve_handle(),
        }
    }
}

fn spawn_earth(
    lighting: Res<crate::lighting::Lighting>,
    earth: Res<Earth>,
    mut materials: ResMut<Assets<Surface>>,
) {
    materials
        .insert(
            earth.material.id(),
            Surface {
                lighting: lighting.0.clone(),
                terrain: Vec4::ZERO,
                ocean: Vec4::ZERO,
            },
        )
        .unwrap();
}

pub(crate) fn stream_detail(orbit: Res<Orbit>, time: Res<Time>, mut stream: ResMut<dem::Stream>) {
    let requested =
        orbit.altitude_m < dem::MAX_ZOOM_M && std::env::var_os("APSINAUT_BASE_GLOBE").is_none();
    stream.update(orbit.subpoint_m(), requested, time.delta_secs_f64());
}

#[derive(Default)]
struct TerrainView {
    previous: Option<(lod::View, u64)>,
    cache: lod::PatchCache,
    drawn: std::collections::HashMap<usize, (Entity, Handle<Mesh>)>,
}

fn select_detail(
    mut commands: Commands,
    orbit: Res<Orbit>,
    earth: Res<Earth>,
    mut camera: Single<(&Camera, &Projection, &mut Transform), With<Camera3d>>,
    (mut meshes, mut surfaces): (ResMut<Assets<Mesh>>, ResMut<Assets<Surface>>),
    mut state: Local<TerrainView>,
    mut stream: ResMut<dem::Stream>,
) {
    let (camera, projection, transform) = &mut *camera;
    let Projection::Perspective(lens) = &**projection else {
        return;
    };
    let viewport = camera
        .physical_viewport_size()
        .unwrap_or(UVec2::new(1280, 800));
    let half_height = 0.5 * f64::from(viewport.y.max(1));
    let focal_px = half_height / (0.5 * f64::from(lens.fov)).tan();
    let view = lod::View {
        center: orbit.subpoint_m(),
        zoom: orbit.altitude_m,
        focal_px,
        forward: transform.forward().as_dvec3(),
        half_angle: (half_height.hypot(0.5 * f64::from(viewport.x)) / focal_px).atan(),
    };
    let key = (view, stream.revision);
    if state.previous == Some(key) {
        if orbit.is_changed() {
            let eye = orbit.eye_m();
            transform.translation = render_position(eye + eye.normalize() * stream.ground_m);
        }
        return;
    }
    let frame = state.cache.update(&earth.planet, view, &stream);
    transform.translation = render_position(frame.eye);
    stream.ground_m = frame.eye.length() - RADIUS_M - view.zoom;
    let mut surface = surfaces.get_mut(&earth.material).unwrap();
    surface.terrain = render_position(state.cache.origin - frame.eye).extend(0.);
    surface.ocean = ocean_origin(frame.eye).extend(0.);
    for (id, mesh) in frame.changes {
        if let Some(mesh) = mesh {
            if let Some((_, handle)) = state.drawn.get(&id) {
                meshes.insert(handle.id(), mesh).unwrap();
            } else {
                let handle = meshes.add(mesh);
                // PatchCache culls in f64 before allocating any GPU asset.
                let entity = commands
                    .spawn((
                        NoFrustumCulling,
                        Mesh3d(handle.clone()),
                        MeshMaterial3d(earth.material.clone()),
                    ))
                    .id();
                state.drawn.insert(id, (entity, handle));
            }
        } else if let Some((entity, _)) = state.drawn.remove(&id) {
            commands.entity(entity).despawn();
        }
    }
    state.previous = Some(key);
}

/// Mean signed neighbor grade in meters per meter for orbital hillshading.
fn shelter(
    height: &[f32],
    faces: impl Iterator<Item = [usize; 3]>,
    distance: impl Fn(usize, usize) -> f32,
) -> Vec<f32> {
    let mut sums = vec![[0_f32; 2]; height.len()];
    for [a, b, c] in faces {
        for (i, j) in [(a, b), (b, c), (c, a)] {
            let grade = (height[j] - height[i]) / distance(i, j).max(1.);
            sums[i][0] += grade.clamp(-0.05, 0.05);
            sums[i][1] += 1.;
        }
    }
    sums.into_iter()
        .map(|[sum, count]| (sum / count).max(0.))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{FRAC_PI_2, PI};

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
            let heights = points.map(|p| p.y);
            shelter(&heights, faces.into_iter(), |i, j| {
                points[i].distance(points[j])
            })
        };
        let valley = sample(20., 20., 20.);
        let slope = sample(20., -20., 0.);
        // The bowl rises 20 m over 1 km. Allow 0.0001 for the
        // sloped edge length. Opposite grades cancel on the plane.
        assert!((valley[0] - 0.02).abs() < 0.0001);
        assert_eq!(slope[0], 0.);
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
}
