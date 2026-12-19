use bevy::{
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit},
    prelude::*,
    reflect::TypePath,
    render::render_resource::AsBindGroup,
    render::view::{DebandDither, Tonemapping},
    shader::ShaderRef,
};

use crate::body::Body;

pub struct ViewPlugin;

impl Plugin for ViewPlugin {
    fn build(&self, app: &mut App) {
        let home = Orbit::home(app.world().resource::<Body>());
        app.add_plugins(MaterialPlugin::<Space>::default())
            .insert_resource(home)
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
}

impl Material for Space {
    fn fragment_shader() -> ShaderRef {
        "shaders/space.wesl".into()
    }
}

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
}

impl Orbit {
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
            tilt: 82_f32.to_radians(),
            orientation: None,
        }
    }
    pub(crate) fn eye_m(&self, body: &Body) -> bevy::math::DVec3 {
        body.position_m(self.lon, self.lat, self.altitude_m)
    }

    pub fn subpoint_m(&self, body: &Body) -> bevy::math::DVec3 {
        body.position_m(self.lon, self.lat, 0.)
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
            fov: 42_f32.to_radians(),
            near: (0.05 / body.radius_m) as f32,
            ..default()
        }),
        orbit.transform(&body),
    ));
    let sky = Sphere::new(100.0)
        .mesh()
        .ico(2)
        .unwrap()
        .with_inverted_winding()
        .unwrap();
    commands.spawn((
        Mesh3d(meshes.add(sky)),
        MeshMaterial3d(materials.add(Space {
            atmosphere: u32::from(body.atmosphere),
            lighting: lighting.0.clone(),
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
    if mouse.pressed(MouseButton::Left) && motion.delta != Vec2::ZERO {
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
        // Leave room to frame larger bodies and stay inside the sky sphere.
        let limit = (body.home[2] * 2.)
            .max(40_000_000.)
            .min(80. * body.radius_m);
        orbit.altitude_m = (orbit.altitude_m * zoom).clamp(crate::landing::EYE_M, limit);
    }
    if keys.just_pressed(KeyCode::KeyR) {
        *orbit = Orbit::home(&body);
    }
    if orbit.is_changed() {
        **camera = orbit.transform(&body);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
