use bevy::{
    image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit},
    math::DVec3,
    prelude::*,
    reflect::TypePath,
    render::render_resource::AsBindGroup,
    render::view::{DebandDither, Tonemapping},
    shader::ShaderRef,
};

use crate::{
    body::{BODIES, Body, RenderSurface, SurfaceState},
    celestial::{SkyState, sample_sky},
};

pub struct ViewPlugin;

impl Plugin for ViewPlugin {
    fn build(&self, app: &mut App) {
        let home = Orbit::home(app.world().resource::<Body>());
        app.add_plugins(MaterialPlugin::<Space>::default())
            .insert_resource(home)
            .add_systems(
                Update,
                aim.after(navigate).after(sample_sky).before(RenderSurface),
            )
            .add_systems(Startup, setup)
            .add_systems(Update, navigate);
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct Space {
    #[uniform(0)]
    atmosphere: u32,
    #[storage(2, read_only)]
    lighting: Handle<bevy::render::storage::ShaderBuffer>,
    #[texture(3)]
    #[sampler(4)]
    stars: Handle<Image>,
    #[texture(5)]
    milky_way: Handle<Image>,
}

impl Material for Space {
    fn vertex_shader() -> ShaderRef {
        "shaders/space.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/space.wesl".into()
    }
}

const FOV: f32 = 42_f32.to_radians();

/// Sub-camera longitude and latitude in radians. Zoom is measured in meters
/// above the reference sphere in orbit and above the local mesh near the ground.
#[derive(Resource)]
pub struct Orbit {
    lon: f64,
    lat: f64,
    pub altitude_m: f64,
    pub heading: f32,
    pub tilt: f32,
    /// Optional body-fixed camera orientation for prescribed camera paths.
    pub orientation: Option<Quat>,
    pub target: Option<usize>,
}

impl Orbit {
    const DEFAULT_TILT: f32 = 82_f32.to_radians();
    pub const MAX_TILT: f32 = 150_f32.to_radians();

    pub fn home(body: &Body) -> Self {
        let [lon, lat, altitude] = body.home;
        Self::from_degrees(lon, lat, altitude)
    }

    pub(crate) fn from_degrees(lon: f64, lat: f64, altitude_m: f64) -> Self {
        Self {
            lon: lon.to_radians(),
            lat: lat.to_radians(),
            altitude_m,
            heading: 46_f32.to_radians(),
            tilt: Self::DEFAULT_TILT,
            orientation: None,
            target: None,
        }
    }
    pub(crate) fn eye_m(&self, body: &Body) -> DVec3 {
        body.position_m(self.lon, self.lat, self.altitude_m)
    }

    pub fn observer_m(&self, body: &Body, surface: &SurfaceState) -> DVec3 {
        body.position_m(self.lon, self.lat, self.altitude_m + surface.ground_m)
    }

    pub fn subpoint_m(&self, body: &Body) -> DVec3 {
        body.position_m(self.lon, self.lat, 0.)
    }

    /// Elevation angles above the local horizontal, sampled along the
    /// actual bearing. Pitch input remains relative to this horizon. A
    /// prescribed camera or an orbital view always keeps its exact pose.
    pub fn slope_rotation(&self, body: &Body, height_m: impl Fn(DVec3, f64) -> f64) -> Quat {
        let mut camera = self.transform(body);
        if self.orientation.is_some() || self.altitude_m >= 1000. {
            return camera.rotation;
        }
        let center = self.subpoint_m(body);
        let up = center.normalize();
        let forward = up.cross(camera.right().as_dvec3()).normalize();
        let eye_h = height_m(center, 0.) + self.altitude_m;
        let mut grade = 0_f64;
        for distance in [8., 16., 32., 64., 128., 256., 512., 1024.] {
            let point = (center + distance * forward).normalize() * body.radius_m;
            let rise = height_m(point, distance) - eye_h;
            grade = grade.max(rise / distance);
        }
        let blend = 1. - crate::terrain::smooth(100., 1000., self.altitude_m);
        // Keep both manual pitch limits reachable, even facing a cliff.
        let manual = (self.tilt / Self::DEFAULT_TILT)
            .min((Self::MAX_TILT - self.tilt) / (Self::MAX_TILT - Self::DEFAULT_TILT));
        let lift = ((grade.atan() * blend) as f32).min(Self::MAX_TILT - Self::DEFAULT_TILT);
        camera.rotate_local_x(lift * manual);
        camera.rotation
    }

    fn transform(&self, body: &Body) -> Transform {
        let eye = body.render_position(self.eye_m(body));
        if let Some(rotation) = self.orientation {
            return Transform::from_translation(eye).with_rotation(rotation);
        }
        // The local north vector stays defined at both poles.
        let north = Vec3::new(
            (-self.lon.sin() * self.lat.sin()) as f32,
            self.lat.cos() as f32,
            (-self.lon.cos() * self.lat.sin()) as f32,
        );
        let mut camera = Transform::from_translation(eye).looking_at(Vec3::ZERO, north);
        // Ease from a north-up map to a low oblique view. At ground level
        // the horizon gives a useful view even on a broad, flat triangle.
        let k = ((300_000. / self.altitude_m).ln() / (300_000_f64 / 60.).ln()).clamp(0., 1.);
        let tilt = (k * k * (3. - 2. * k)) as f32;
        camera.rotate_local_z(-self.heading * tilt);
        camera.rotate_local_x(self.tilt * tilt);
        camera
    }
}

fn setup(
    body: Res<Body>,
    assets: Res<AssetServer>,
    lighting: Res<crate::lighting::Lighting>,
    mut commands: Commands,
    orbit: Res<Orbit>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Space>>,
) {
    commands.spawn((
        Camera3d::default(),
        Tonemapping::None,
        DebandDither::Disabled,
        Projection::Perspective(PerspectiveProjection {
            fov: FOV,
            near: (0.05 / body.radius_m) as f32,
            ..default()
        }),
        orbit.transform(&body),
    ));
    // Bilinear filtering crosses the 12h RA seam, but never wraps pole to pole.
    let stars = assets
        .load_builder()
        .with_settings(|settings: &mut ImageLoaderSettings| {
            settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: ImageAddressMode::Repeat,
                ..ImageSamplerDescriptor::linear()
            });
        })
        .load("sky/stars.png");
    // The sky shader places these directions at reverse-Z infinity.
    let sky = Sphere::new(1.0)
        .mesh()
        .ico(2)
        .unwrap()
        .with_inverted_winding()
        .unwrap();
    commands.spawn((
        bevy::camera::visibility::NoFrustumCulling,
        Mesh3d(meshes.add(sky)),
        MeshMaterial3d(materials.add(Space {
            atmosphere: u32::from(body.atmosphere),
            lighting: lighting.0.clone(),
            stars,
            milky_way: assets.load("sky/milkyway.png"),
        })),
    ));
}

pub fn navigate(
    body: Res<Body>,
    mut orbit: ResMut<Orbit>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    keys: Res<ButtonInput<KeyCode>>,
) {
    for (key, stars) in [(KeyCode::KeyM, false), (KeyCode::KeyS, true)] {
        if keys.just_pressed(key) {
            orbit.target = body.next_target(orbit.target, stars);
        }
    }
    let drag = mouse.pressed(MouseButton::Left) && motion.delta != Vec2::ZERO;
    if drag || scroll.delta.y != 0. || keys.just_pressed(KeyCode::Escape) {
        orbit.target = None;
    }
    if drag {
        let speed = 0.001 * orbit.altitude_m / body.radius_m;
        orbit.lon -= motion.delta.x as f64 * speed;
        orbit.lat = (orbit.lat + motion.delta.y as f64 * speed)
            .clamp(-std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
    }
    if scroll.delta.y != 0.0 {
        let rate = match scroll.unit {
            MouseScrollUnit::Line => 0.14,
            MouseScrollUnit::Pixel => 0.002,
        };
        let zoom = (-rate * scroll.delta.y as f64).exp();
        let (minimum, limit) = if body.is_star() {
            (0.5 * body.radius_m, 12. * body.radius_m)
        } else {
            (crate::landing::EYE_M, (body.home[2] * 2.).max(40_000_000.))
        };
        orbit.altitude_m = (orbit.altitude_m * zoom).clamp(minimum, limit);
    }
    if keys.just_pressed(KeyCode::KeyR) {
        *orbit = Orbit::home(&body);
    }
    if orbit.is_changed() {
        **camera = orbit.transform(&body);
    }
}

/// A telescope changes only the view direction and optical field of view.
/// The observer stays at the same site, including when the target is hidden.
pub(crate) fn aim(
    body: Res<Body>,
    sky: Res<SkyState>,
    surface: Res<SurfaceState>,
    orbit: Res<Orbit>,
    mut camera: Single<(&mut Transform, &mut Projection), With<Camera3d>>,
) {
    let (transform, projection) = &mut *camera;
    let fov = match orbit.target {
        None => FOV,
        Some(i) => {
            let line = sky.poses[i].center_m - orbit.observer_m(&body, &surface);
            transform.look_to(line.normalize().as_vec3(), Vec3::Y);
            // Use a tighter optical field for a planet viewed from stellar distances.
            let target = BODIES[i];
            let diameter = 2. * (target.radius_m / line.length()).asin() as f32;
            target.telescope_fov.min(4. * diameter)
        }
    };
    if let Projection::Perspective(lens) = projection.bypass_change_detection()
        && lens.fov != fov
    {
        lens.fov = fov;
        projection.set_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slope_following_keeps_manual_limits_and_prescribed_poses() {
        let body = crate::moon::BODY;
        let mut orbit = Orbit::from_degrees(-20.08, 9.62, 1.8);
        let uphill = |_: DVec3, distance: f64| distance * 0.6;
        let base = orbit.transform(&body).rotation;
        assert_eq!(orbit.slope_rotation(&body, |_, _| 0.), base);
        let up = orbit.subpoint_m(&body).normalize().as_vec3();
        assert!((orbit.slope_rotation(&body, uphill) * Vec3::NEG_Z).dot(up) > 0.);
        for tilt in [0., Orbit::MAX_TILT] {
            orbit.tilt = tilt;
            assert_eq!(
                orbit.slope_rotation(&body, uphill),
                orbit.transform(&body).rotation
            );
        }
        orbit.orientation = Some(base);
        assert_eq!(orbit.slope_rotation(&body, |_, _| unreachable!()), base);
    }

    #[test]
    fn optical_tracking_changes_only_the_lens_and_orientation() {
        use crate::{celestial::CelestialPlugin, simulation::SimulationClock};
        for &body in BODIES {
            let mut app = App::new();
            app.insert_resource(body)
                .insert_resource(Orbit::home(&body))
                .init_resource::<SurfaceState>()
                .init_resource::<Time<Fixed>>()
                .init_resource::<ButtonInput<MouseButton>>()
                .init_resource::<ButtonInput<KeyCode>>()
                .init_resource::<AccumulatedMouseMotion>()
                .init_resource::<AccumulatedMouseScroll>()
                .insert_resource(SimulationClock::at(body.start_utc, true).unwrap())
                .add_plugins(CelestialPlugin {
                    studio: false,
                    interactive: true,
                })
                .add_systems(Update, (navigate, aim.after(navigate).after(sample_sky)));
            let camera = app.world_mut().spawn(Camera3d::default()).id();
            let start = Orbit::home(&body).transform(&body);
            let press = |app: &mut App, key| {
                app.world_mut()
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .press(key);
                app.update();
                app.world_mut()
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .reset_all();
            };
            let targets = [false, true].into_iter().flat_map(|stars| {
                let key = if stars { KeyCode::KeyS } else { KeyCode::KeyM };
                body.targets()
                    .filter(move |(_, b)| b.is_star() == stars)
                    .map(move |(i, _)| (key, Some(i)))
                    .chain([(KeyCode::Escape, None)])
            });
            for (key, expected) in targets {
                press(&mut app, key);
                let transform = app.world().get::<Transform>(camera).unwrap();
                let Projection::Perspective(lens) = app.world().get::<Projection>(camera).unwrap()
                else {
                    panic!()
                };
                assert_eq!(transform.translation, start.translation);
                let sky = app.world().resource::<SkyState>();
                assert_eq!(app.world().resource::<Orbit>().target, expected);
                let Some(i) = expected else {
                    assert_eq!(lens.fov, FOV);
                    assert_eq!(transform.rotation, start.rotation);
                    continue;
                };
                let center = sky.poses[i].center_m;
                let sight = center - Orbit::home(&body).eye_m(&body);
                // A few f32 quaternion operations should center the body
                // within 1 µrad, including at stellar distances.
                assert!(transform.forward().as_dvec3().angle_between(sight) < 1e-6);
                assert!(lens.fov < FOV);
            }
        }
    }

    #[test]
    fn drag_zoom_and_reset_without_a_renderer() {
        let mut app = App::new();
        let body = crate::earth::BODY;
        app.insert_resource(body)
            .insert_resource(Orbit::home(&body))
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<AccumulatedMouseScroll>()
            .add_systems(Update, navigate);
        let camera = app.world_mut().spawn(Camera3d::default()).id();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.world_mut()
            .resource_mut::<AccumulatedMouseMotion>()
            .delta = Vec2::new(70.0, 80.0);
        app.world_mut()
            .resource_mut::<AccumulatedMouseScroll>()
            .delta
            .y = 200.0;
        app.update();

        let orbit = app.world().resource::<Orbit>();
        assert!(orbit.lon < Orbit::home(&body).lon && orbit.lat > Orbit::home(&body).lat);
        // Clamping and resetting assign exact constants, so no tolerance is needed.
        assert_eq!(orbit.altitude_m, crate::landing::EYE_M);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyR);
        app.update();
        assert_eq!(
            *app.world().get::<Transform>(camera).unwrap(),
            Orbit::home(&body).transform(&body)
        );
    }
}
