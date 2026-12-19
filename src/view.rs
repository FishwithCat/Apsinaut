mod stars;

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

use crate::body::{BODIES, Body, SurfaceState};

/// Origin for camera-relative geometry in the active body's rotating frame.
/// Read after RenderSurface to include the current local ground offset.
#[derive(bevy::ecs::system::SystemParam)]
pub struct RenderOrigin<'w> {
    pub body: Res<'w, Body>,
    orbit: Res<'w, Orbit>,
    surface: Res<'w, SurfaceState>,
}

impl RenderOrigin<'_> {
    pub fn position_m(&self) -> DVec3 {
        self.orbit.observer_m(&self.body, &self.surface)
    }
}

pub struct ViewPlugin;

impl Plugin for ViewPlugin {
    fn build(&self, app: &mut App) {
        let home = Orbit::home(app.world().resource::<Body>());
        app.add_plugins((
            MaterialPlugin::<Space>::default(),
            MaterialPlugin::<stars::Stars>::default(),
        ))
        .insert_resource(home)
        .add_systems(Startup, (spawn_camera, spawn_space, stars::spawn))
        .add_systems(
            Update,
            navigate.run_if(not(resource_exists::<crate::meteor::MeteorView>)),
        );
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct Space {
    #[storage(2, read_only)]
    lighting: Handle<bevy::render::storage::ShaderBuffer>,
    #[texture(3)]
    #[sampler(4)]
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

pub(crate) const FOV: f32 = 42_f32.to_radians();

/// Sub-camera longitude and latitude in radians. Zoom is measured in meters
/// above the reference sphere in orbit and above the local mesh near the ground.
#[derive(Resource)]
pub struct Orbit {
    lon: f64,
    lat: f64,
    pub altitude_m: f64,
    /// Current bearing clockwise from north and tilt from nadir, in radians.
    pub heading: f32,
    pub tilt: f32,
    /// Uncorrected pitch for automatic terrain following. Manual input keeps
    /// the displayed tilt, including any lift already applied on a slope.
    approach_tilt: Option<f32>,
    /// Optional body-fixed camera orientation for prescribed camera paths.
    pub orientation: Option<Quat>,
}

impl Orbit {
    const DEFAULT_TILT: f32 = 82_f32.to_radians();
    pub const MAX_TILT: f32 = 150_f32.to_radians();

    pub fn home(body: &Body) -> Self {
        let [lon, lat, altitude] = body.home;
        Self::from_degrees(lon, lat, altitude)
    }

    pub(crate) fn from_degrees(lon: f64, lat: f64, altitude_m: f64) -> Self {
        Self::approach(
            lon,
            lat,
            altitude_m,
            46_f32.to_radians(),
            Self::DEFAULT_TILT,
        )
    }

    /// Sample the automatic camera path at a given height. Longitude and
    /// latitude are in degrees, final bearing and tilt in radians.
    pub(crate) fn approach(lon: f64, lat: f64, altitude_m: f64, heading: f32, tilt: f32) -> Self {
        let k = ((300_000. / altitude_m).ln() / (300_000_f64 / 60.).ln()).clamp(0., 1.);
        let blend = (k * k * (3. - 2. * k)) as f32;
        let tilt = tilt * blend;
        Self {
            lon: lon.to_radians(),
            lat: lat.to_radians(),
            altitude_m,
            heading: heading * blend,
            tilt,
            approach_tilt: Some(tilt),
            orientation: None,
        }
    }

    pub(crate) fn take_control(&mut self) {
        self.approach_tilt = None;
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

    /// Sample the skyline along the current bearing during automatic descent.
    pub fn slope_tilt(&self, body: &Body, height_m: impl Fn(DVec3, f64) -> f64) -> Option<f32> {
        let base = self.approach_tilt?;
        if self.orientation.is_some() || self.altitude_m >= 1000. {
            return None;
        }
        let camera = self.transform(body);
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
        let lift = ((grade.atan() * blend) as f32).min(Self::MAX_TILT - Self::DEFAULT_TILT);
        Some((base + lift).min(Self::MAX_TILT))
    }

    pub(crate) fn transform(&self, body: &Body) -> Transform {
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
        // Build the local frame from the surface normal so changing height
        // cannot change the rotation through f32 rounding of the eye position.
        let up = body.render_position(self.subpoint_m(body));
        let mut camera = Transform::from_translation(eye).looking_to(-up, north);
        camera.rotate_local_z(-self.heading);
        camera.rotate_local_x(self.tilt);
        camera
    }
}

/// Fixed log2 gain before the per-channel Reinhard curve.
pub const METEOR_EXPOSURE_EV: f32 = 0.;

fn spawn_camera(
    mut commands: Commands,
    body: Res<Body>,
    orbit: Res<Orbit>,
    meteor: Option<Res<crate::meteor::MeteorView>>,
) {
    let mut camera = commands.spawn((
        Camera3d::default(),
        bevy::camera::Hdr,
        Tonemapping::Reinhard,
        DebandDither::Disabled,
        Projection::Perspective(PerspectiveProjection {
            fov: FOV,
            near: (0.05 / body.radius_m) as f32,
            ..default()
        }),
        orbit.transform(&body),
    ));
    if let Some(view) = meteor {
        let mut grading = bevy::render::view::ColorGrading::default();
        grading.global.exposure = METEOR_EXPOSURE_EV;
        camera.insert((
            grading,
            Camera {
                clear_color: ClearColorConfig::Custom(Color::BLACK),
                ..default()
            },
            bevy::camera::visibility::RenderLayers::layer(0),
        ));
        if view.bloom {
            camera.insert(bevy::post_process::bloom::Bloom::NATURAL);
        }
    }
}

fn spawn_space(
    assets: Res<AssetServer>,
    lighting: Res<crate::lighting::Lighting>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Space>>,
) {
    // Bilinear filtering crosses the 12h RA seam, but never wraps pole to pole.
    let milky_way = assets
        .load_builder()
        .with_settings(|settings: &mut ImageLoaderSettings| {
            settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: ImageAddressMode::Repeat,
                ..ImageSamplerDescriptor::linear()
            });
        })
        .load("sky/milkyway.png");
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
            lighting: lighting.0.clone(),
            milky_way,
        })),
    ));
}

/// Switch the observer frame before sampling the sky or applying mouse input.
pub fn select_body(
    keys: Res<ButtonInput<KeyCode>>,
    mut body: ResMut<Body>,
    mut orbit: ResMut<Orbit>,
    mut surface: ResMut<SurfaceState>,
    mut approach: ResMut<crate::landing::Approach>,
) {
    let Some(next) = BODIES.iter().find(|b| keys.just_pressed(b.key)) else {
        return;
    };
    *approach = crate::landing::Approach::Idle;
    *orbit = Orbit::home(next);
    if body.id != next.id {
        *body = *next;
        *surface = SurfaceState::default();
    }
}

/// Shared pointer gestures. Wheel notches and trackpad pixels have
/// different sensitivities, independent of the camera's target.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct OrbitInput<'w> {
    mouse: Res<'w, ButtonInput<MouseButton>>,
    motion: Res<'w, AccumulatedMouseMotion>,
    scroll: Res<'w, AccumulatedMouseScroll>,
    pub keys: Res<'w, ButtonInput<KeyCode>>,
}

impl OrbitInput<'_> {
    pub fn drag(&self) -> Vec2 {
        if self.mouse.pressed(MouseButton::Left) {
            self.motion.delta
        } else {
            Vec2::ZERO
        }
    }

    pub fn zoom_factor(&self) -> f64 {
        let rate = match self.scroll.unit {
            MouseScrollUnit::Line => 0.14,
            MouseScrollUnit::Pixel => 0.002,
        };
        (-rate * f64::from(self.scroll.delta.y)).exp()
    }
}

pub fn navigate(
    body: Res<Body>,
    mut orbit: ResMut<Orbit>,
    mut camera: Single<(&mut Transform, &mut Projection), With<Camera3d>>,
    input: OrbitInput,
) {
    let drag = input.drag();
    if drag != Vec2::ZERO {
        let speed = 0.001 * orbit.altitude_m / body.radius_m;
        orbit.lon -= f64::from(drag.x) * speed;
        orbit.lat = (orbit.lat + f64::from(drag.y) * speed)
            .clamp(-std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
    }
    let zoom = input.zoom_factor();
    if zoom != 1. {
        orbit.take_control();
        let (minimum, limit) = if body.is_star() {
            (0.5 * body.radius_m, 12. * body.radius_m)
        } else {
            (crate::landing::EYE_M, (body.home[2] * 2.).max(40_000_000.))
        };
        orbit.altitude_m = (orbit.altitude_m * zoom).clamp(minimum, limit);
    }
    if input.keys.just_pressed(KeyCode::KeyR) {
        *orbit = Orbit::home(&body);
    }
    if body.is_changed()
        && let Projection::Perspective(lens) = &mut *camera.1
    {
        // Keep the clip plane 5 cm from the eye in the new render units.
        lens.near = (0.05 / body.radius_m) as f32;
    }
    if orbit.is_changed() {
        *camera.0 = orbit.transform(&body);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_views_use_hdr_and_only_meteors_opt_into_bloom() {
        use bevy::{camera::Hdr, post_process::bloom::Bloom, render::view::ColorGrading};
        for mode in [None, Some(false), Some(true)] {
            let mut app = App::new();
            let body = crate::earth::BODY;
            app.insert_resource(body)
                .insert_resource(Orbit::home(&body))
                .add_systems(Startup, spawn_camera);
            if let Some(bloom) = mode {
                app.insert_resource(crate::meteor::MeteorView { bloom, ..default() });
            }
            app.update();
            let world = app.world_mut();
            let camera = world
                .query_filtered::<EntityRef, With<Camera3d>>()
                .single(world)
                .unwrap();
            assert!(camera.contains::<Hdr>());
            assert_eq!(camera.contains::<Bloom>(), mode == Some(true));
            let tone = camera.get::<Tonemapping>().unwrap();
            assert_eq!(*tone, Tonemapping::Reinhard);
            if mode.is_some() {
                assert_eq!(
                    camera.get::<ColorGrading>().unwrap().global.exposure,
                    METEOR_EXPOSURE_EV
                );
            }
        }
    }

    #[test]
    fn slope_following_keeps_manual_limits_and_prescribed_poses() {
        let body = crate::moon::BODY;
        let mut orbit = Orbit::from_degrees(-20.08, 9.62, crate::landing::EYE_M);
        let uphill = |_: DVec3, distance: f64| distance * 0.6;
        assert_eq!(orbit.slope_tilt(&body, |_, _| 0.), Some(orbit.tilt));
        orbit.tilt = orbit.slope_tilt(&body, uphill).unwrap();
        let rotation = orbit.transform(&body).rotation;
        let up = orbit.subpoint_m(&body).normalize().as_vec3();
        assert!((rotation * Vec3::NEG_Z).dot(up) > 0.);
        // Re-sampling the same slope must not accumulate pitch.
        assert_eq!(orbit.slope_tilt(&body, uphill), Some(orbit.tilt));
        orbit.take_control();
        for tilt in [0., Orbit::MAX_TILT] {
            orbit.tilt = tilt;
            assert_eq!(orbit.slope_tilt(&body, |_, _| unreachable!()), None);
        }

        let mut prescribed = Orbit::from_degrees(-20.08, 9.62, 1.8);
        prescribed.orientation = Some(rotation);
        assert_eq!(prescribed.slope_tilt(&body, |_, _| unreachable!()), None);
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
