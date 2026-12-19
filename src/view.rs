use bevy::{
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit},
    prelude::*,
    reflect::TypePath,
    render::render_resource::AsBindGroup,
    render::view::{DebandDither, Tonemapping},
    shader::ShaderRef,
};

use crate::earth::{RADIUS_M, position_m, render_position};

/// Globe coordinates use one Earth radius per render unit.
pub const NEAR: f32 = (0.05 / RADIUS_M) as f32;

pub struct ViewPlugin;

impl Plugin for ViewPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<Space>::default())
            .init_resource::<Orbit>()
            .add_systems(Startup, setup)
            .add_systems(Update, navigate);
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct Space {
    #[storage(2, read_only)]
    lighting: Handle<bevy::render::storage::ShaderBuffer>,
}

impl Material for Space {
    fn fragment_shader() -> ShaderRef {
        "shaders/space.wesl".into()
    }
}

/// Sub-camera longitude and latitude in radians. Zoom is measured in meters
/// above sea level in orbit and above the local mesh near the ground.
#[derive(Resource)]
pub struct Orbit {
    lon: f64,
    lat: f64,
    pub altitude_m: f64,
    pub heading: f32,
    pub tilt: f32,
    /// Optional Earth-fixed camera orientation for prescribed camera paths.
    pub orientation: Option<Quat>,
}

impl Default for Orbit {
    fn default() -> Self {
        Self {
            lon: 23_f64.to_radians(),
            lat: 19_f64.to_radians(),
            altitude_m: 14_800_000.0,
            heading: 46_f32.to_radians(),
            tilt: 82_f32.to_radians(),
            orientation: None,
        }
    }
}

impl Orbit {
    pub(crate) fn from_degrees(lon: f64, lat: f64, altitude_m: f64) -> Self {
        Self {
            lon: lon.to_radians(),
            lat: lat.to_radians(),
            altitude_m,
            ..default()
        }
    }

    pub(crate) fn eye_m(&self) -> bevy::math::DVec3 {
        position_m(self.lon, self.lat, self.altitude_m)
    }

    pub fn subpoint_m(&self) -> bevy::math::DVec3 {
        position_m(self.lon, self.lat, 0.)
    }

    fn transform(&self) -> Transform {
        let eye = render_position(self.eye_m());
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
            near: NEAR,
            ..default()
        }),
        orbit.transform(),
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
            lighting: lighting.0.clone(),
        })),
    ));
}

pub fn navigate(
    mut orbit: ResMut<Orbit>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    keys: Res<ButtonInput<KeyCode>>,
) {
    if mouse.pressed(MouseButton::Left) && motion.delta != Vec2::ZERO {
        let speed = 0.001 * orbit.altitude_m / RADIUS_M;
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
        orbit.altitude_m = (orbit.altitude_m * zoom).clamp(crate::landing::EYE_M, 40_000_000.0);
    }
    if keys.just_pressed(KeyCode::KeyR) {
        *orbit = Orbit::default();
    }
    if orbit.is_changed() {
        **camera = orbit.transform();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_zoom_and_reset_without_a_renderer() {
        let mut app = App::new();
        app.init_resource::<Orbit>()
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
        assert!(orbit.lon < Orbit::default().lon && orbit.lat > Orbit::default().lat);
        // Clamping and resetting assign exact constants, so no tolerance is needed.
        assert_eq!(orbit.altitude_m, crate::landing::EYE_M);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyR);
        app.update();
        assert_eq!(
            *app.world().get::<Transform>(camera).unwrap(),
            Orbit::default().transform()
        );
    }
}
