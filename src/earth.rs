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

pub(crate) const FACETS: &[u8] = include_bytes!("../assets/earth/wenchang-facets.bin");

pub const RADIUS_M: f64 = 6_371_000.0;

/// Earth-fixed Cartesian position in meters. Angles in radians, positive east and
/// north. +Y is north, +Z crosses Greenwich at the equator, +X crosses 90° E.
pub fn position_m(lon: f64, lat: f64, height_m: f64) -> DVec3 {
    let (east, greenwich) = lon.sin_cos();
    let (north, equatorial) = lat.sin_cos();
    DVec3::new(equatorial * east, north, equatorial * greenwich) * (RADIUS_M + height_m)
}

/// Wenchang east, up and south unit axes expressed in Earth-fixed coordinates.
pub(crate) fn launch_frame() -> bevy::math::DMat3 {
    let lon = 110.95113_f64.to_radians();
    let up = position_m(lon, 19.60392_f64.to_radians(), 0.) / RADIUS_M;
    let east = DVec3::new(lon.cos(), 0., -lon.sin());
    bevy::math::DMat3::from_cols(east, up, east.cross(up))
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

    /// Earth-fixed offsets in meters to periodic launch-frame wave coordinates.
    #[uniform(0)]
    ocean_from_eye: Mat4,
    #[storage(1, read_only)]
    facets: Handle<ShaderBuffer>,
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
pub(crate) struct Earth {
    pub mesh: Handle<Mesh>,
    pub facets: Handle<ShaderBuffer>,
    planet: lod::Planet,
}

impl FromWorld for Earth {
    fn from_world(world: &mut World) -> Self {
        Self {
            mesh: world.resource::<Assets<Mesh>>().reserve_handle(),
            planet: lod::Planet::load(),
            facets: world
                .resource_mut::<Assets<ShaderBuffer>>()
                .add(ShaderBuffer::new(
                    FACETS.to_vec(),
                    bevy::asset::RenderAssetUsages::RENDER_WORLD,
                )),
        }
    }
}

fn spawn_earth(
    lighting: Res<crate::lighting::Lighting>,
    mut commands: Commands,
    earth: Res<Earth>,
    mut materials: ResMut<Assets<Surface>>,
) {
    commands.spawn((
        crate::view::GlobeLayer,
        Name::new("Earth"),
        NoFrustumCulling,
        Mesh3d(earth.mesh.clone()),
        MeshMaterial3d(materials.add(Surface {
            lighting: lighting.0.clone(),
            ocean_from_eye: Mat4::IDENTITY,
            facets: earth.facets.clone(),
        })),
    ));
}

pub(crate) fn stream_detail(
    orbit: Res<Orbit>,
    track: Res<crate::ascent::Track>,
    time: Res<Time>,
    mut stream: ResMut<dem::Stream>,
    capture: Option<Res<crate::capture::Capture>>,
) {
    use crate::capture::Capture;
    if std::env::var_os("APSINAUT_BASE_GLOBE").is_some() {
        return;
    }
    let focus = orbit.eye_m().normalize() * RADIUS_M;
    // Keep the original reference sequences offline and deterministic.
    let requested = match capture.as_deref() {
        Some(Capture::Landing(_) | Capture::LandingVideo(_)) => true,
        Some(_) => false,
        None => !track.active() && orbit.altitude_m <= dem::MAX_ZOOM_M,
    };
    stream.update(focus, requested, time.delta_secs_f64());
}

fn select_detail(
    orbit: Res<Orbit>,
    track: Res<crate::ascent::Track>,
    earth: Res<Earth>,
    mut camera: Single<(&Camera, &Projection, &mut Transform), With<Camera3d>>,
    (mut meshes, mut surfaces): (ResMut<Assets<Mesh>>, ResMut<Assets<Surface>>),
    mut previous: Local<Option<(DVec3, f64, bool, u64)>>,
    mut stream: ResMut<dem::Stream>,
) {
    let (camera, projection, transform) = &mut *camera;
    let Projection::Perspective(lens) = &**projection else {
        return;
    };
    let viewport = camera.physical_viewport_size().map_or(800, |size| size.y);
    let focal_px = 0.5 * f64::from(viewport) / (0.5 * f64::from(lens.fov)).tan();
    let eye = track.eye_m().unwrap_or_else(|| orbit.eye_m());
    let key = (eye, focal_px, track.active(), stream.revision);
    // Turning in place resets the transform to nominal altitude. Restore
    // the terrain correction without rebuilding the camera-relative mesh.
    if previous.as_ref() == Some(&key) {
        if !track.active() && orbit.is_changed() {
            transform.translation = render_position(eye + eye.normalize() * stream.ground_m);
        }
        return;
    }
    let eye = if track.active() {
        eye
    } else {
        earth.planet.orbit_eye(eye)
    };
    let (mesh, actual) =
        earth
            .planet
            .mesh(eye, focal_px, track.active(), &stream, orbit.altitude_m);
    if !track.active() {
        transform.translation = render_position(actual);
        for (_, surface) in surfaces.iter_mut() {
            surface.ocean_from_eye = earth.planet.ocean_from_eye(actual);
        }
        stream.ground_m = actual.length() - RADIUS_M - orbit.altitude_m;
    }
    meshes.insert(earth.mesh.id(), mesh).unwrap();
    *previous = Some(key);
}

#[cfg(test)]
pub(crate) fn full_patch() -> Mesh {
    lod::Planet::load().full_patch()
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
