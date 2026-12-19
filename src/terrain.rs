//! Shared progressive globe renderer. All physical coordinates are in meters.
mod lod;
use crate::{
    body::{Body, RenderSurface, SurfaceState},
    lighting::Lighting,
    view::Orbit,
};
use bevy::{camera::visibility::NoFrustumCulling, math::DVec3, prelude::*};

pub const OVERVIEW_M: f64 = 600_000.;
pub const MAX_ZOOM_M: f64 = 650_000.;
pub fn smooth(a: f64, b: f64, value: f64) -> f64 {
    let t = ((value - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// Body-specific data and shading. Offline fields need no background work.
/// A revision of None disables refinement. Changes invalidate resident detail.
pub trait Terrain: Resource<Mutability = bevy::ecs::component::Mutable> + FromWorld {
    type Material: Material<Data = ()>;
    const GLOBE: &'static [u8];
    fn prepare(&mut self, center: DVec3, zoom: f64, delta: f64, state: &mut SurfaceState);
    fn revision(&self) -> Option<u64>;
    /// Return signed elevation and blend weight at a reference-sphere position.
    fn elevation(&self, point: DVec3, distance: f64) -> (f64, f64);
    fn lift_m(_height: f64) -> f64 {
        0.
    }
    fn water(_height: f64) -> f32 {
        0.
    }
    fn tint(base: [f32; 4], _height: f32, _weight: f32, _latitude: f32) -> [f32; 4] {
        base
    }
    /// Offset from the eye to the shared mesh origin, in reference radii.
    fn material(light: &Lighting, offset: Vec3, eye_m: DVec3) -> Self::Material;
}

pub fn install<T: Terrain>(app: &mut App) {
    let body = *app.world().resource::<Body>();
    app.add_plugins(MaterialPlugin::<T::Material>::default())
        .init_resource::<T>()
        .insert_resource(lod::Planet::load::<T>(body))
        .add_systems(Update, select_detail::<T>.in_set(RenderSurface));
}

struct TerrainView<M: Material> {
    previous: Option<(lod::View, Option<u64>)>,
    cache: lod::PatchCache,
    drawn: std::collections::HashMap<usize, (Entity, Handle<Mesh>)>,
    material: Option<Handle<M>>,
}

impl<M: Material> Default for TerrainView<M> {
    fn default() -> Self {
        Self {
            previous: None,
            cache: default(),
            drawn: default(),
            material: None,
        }
    }
}

#[derive(bevy::ecs::system::SystemParam)]
struct Scene<'w> {
    planet: Res<'w, lod::Planet>,
    orbit: Res<'w, Orbit>,
    time: Res<'w, Time>,
    light: Res<'w, Lighting>,
    surface: ResMut<'w, SurfaceState>,
}

fn select_detail<T: Terrain>(
    mut commands: Commands,
    mut scene: Scene,
    mut camera: Single<(&Camera, &Projection, &mut Transform), With<Camera3d>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<T::Material>>,
    mut state: Local<TerrainView<T::Material>>,
    mut field: ResMut<T>,
) {
    let body = &scene.planet.body;
    let orbit = &scene.orbit;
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
        center: orbit.subpoint_m(body),
        zoom: orbit.altitude_m,
        focal_px,
        forward: transform.forward().as_dvec3(),
        half_angle: (half_height.hypot(0.5 * f64::from(viewport.x)) / focal_px).atan(),
    };

    field.prepare(
        view.center,
        view.zoom,
        scene.time.delta_secs_f64(),
        &mut scene.surface,
    );
    let key = (view, field.revision());
    if state.previous == Some(key) {
        if orbit.is_changed() {
            let eye = orbit.eye_m(body);
            transform.translation =
                body.render_position(eye + eye.normalize() * scene.surface.ground_m);
        }
        return;
    }
    let frame = state.cache.update(&scene.planet, view, &*field);
    transform.translation = body.render_position(frame.eye);
    scene.surface.ground_m = frame.eye.length() - body.radius_m - view.zoom;
    let offset = body.render_position(state.cache.origin - frame.eye);
    let material = T::material(&scene.light, offset, frame.eye);
    let handle = state
        .material
        .get_or_insert_with(|| materials.reserve_handle())
        .clone();
    materials.insert(handle.id(), material).unwrap();
    for (id, mesh) in frame.changes {
        if let Some(mesh) = mesh {
            if let Some((_, handle)) = state.drawn.get(&id) {
                meshes.insert(handle.id(), mesh).unwrap();
            } else {
                let mesh_handle = meshes.add(mesh);
                // PatchCache culls in f64 before allocating any GPU asset.
                let entity = commands
                    .spawn((
                        NoFrustumCulling,
                        Mesh3d(mesh_handle.clone()),
                        MeshMaterial3d(handle.clone()),
                    ))
                    .id();
                state.drawn.insert(id, (entity, mesh_handle));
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
}
