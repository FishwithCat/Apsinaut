//! Fixed visual reference track, independent of flight dynamics.
mod scenery;

use bevy::{
    math::DVec3,
    prelude::*,
    reflect::TypePath,
    render::{render_resource::AsBindGroup, storage::ShaderBuffer},
    shader::ShaderRef,
};

use crate::{
    earth::RADIUS_M,
    view::{GlobeLayer, navigate},
};

pub struct AscentPlugin {
    pub capture: bool,
}

impl Plugin for AscentPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<Paint>::default())
            .init_resource::<Track>()
            .add_systems(Startup, scenery::spawn)
            .add_systems(Update, place.after(navigate));
        if !self.capture {
            app.add_systems(Update, control.before(navigate));
        }
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct Paint {
    #[storage(2, read_only)]
    lighting: Handle<ShaderBuffer>,

    // Earth center relative to the camera, and altitude in meters.
    #[uniform(0)]
    planet: Vec4,
    #[storage(1, read_only)]
    facets: Handle<ShaderBuffer>,
}

impl Material for Paint {
    fn vertex_shader() -> ShaderRef {
        "shaders/ascent.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/ascent.wesl".into()
    }
}

#[derive(Component)]
enum Layer {
    Terrain,
    Sky,
}

#[derive(Resource, Default)]
pub struct Track {
    phase: Option<f64>,
    playing: bool,
}

impl Track {
    /// Camera in launch-frame east/up/south meters from Earth's center.
    pub(crate) fn eye_m(&self) -> Option<DVec3> {
        self.phase.map(|t| Shot::at(t).origin + DVec3::Y * RADIUS_M)
    }

    pub(crate) fn seek(&mut self, seconds: f64) {
        self.phase = Some(seconds / 6.);
        self.playing = false;
    }

    pub fn active(&self) -> bool {
        self.phase.is_some()
    }
}

fn control(
    mut track: ResMut<Track>,
    keys: Res<ButtonInput<KeyCode>>,
    scroll: Res<bevy::input::mouse::AccumulatedMouseScroll>,
    time: Res<Time>,
) {
    if keys.just_pressed(KeyCode::KeyR) || keys.just_pressed(KeyCode::KeyW) {
        *track = Track::default();
        return;
    }
    for (i, key) in [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
    ]
    .into_iter()
    .enumerate()
    {
        if keys.just_pressed(key) {
            track.phase = Some(i as f64);
            track.playing = false;
        }
    }
    if keys.just_pressed(KeyCode::Space) {
        if track.phase.is_none_or(|t| t >= 3.0) {
            track.phase = Some(0.0);
        }
        track.playing = !track.playing;
    }
    if let Some(t) = track.phase {
        if scroll.delta.y != 0.0 {
            track.phase = Some((t + f64::from(scroll.delta.y) * 0.05).clamp(0.0, 3.0));
            track.playing = false;
        } else if track.playing {
            let t = (t + time.delta_secs_f64() / 6.0).min(3.0);
            track.phase = Some(t);
            track.playing = t < 3.0;
        }
    }
}

struct Shot {
    origin: DVec3,
    camera: Transform,
    altitude_m: f64,
}

impl Shot {
    // Origin follows the camera. Terrain axes are east, up and south in meters
    // from sea level on the Wenchang coast. Bearings run clockwise from north.
    fn at(phase: f64) -> Self {
        let i = (phase as usize).min(2);
        let t = phase - i as f64;
        // Cubic Hermite interpolation keeps the camera moving through each
        // checkpoint with matching velocities and eases into the endpoints.
        let curve = |values: [f64; 4], slopes: [f64; 4]| {
            let u = 1. - t;
            values[i]
                + (values[i + 1] - values[i]) * t * t * (3. - 2. * t)
                + u * t * (u * slopes[i] - t * slopes[i + 1])
        };
        let altitude_m = curve(
            [8_f64, 2_000., 40_000., 400_000.].map(f64::ln),
            [0., 4., 2.65, 0.],
        )
        .exp();
        // Use a short initial vertical climb before heading east over the sea.
        let range_m = curve(
            [0_f64, 1400., 54_000., 510_000.].map(f64::ln_1p),
            [0., 4.8, 2.7, 0.],
        )
        .exp_m1();
        let downrange = range_m / RADIUS_M;
        let course = DVec3::new(1., 0., 0.22).normalize();
        let up = DVec3::Y * downrange.cos() + course * downrange.sin();
        let origin = up * (RADIUS_M + altitude_m) - DVec3::Y * RADIUS_M;
        let local = Quat::from_rotation_arc(Vec3::Y, up.as_vec3());
        let bearing = curve([46., 27., -75., -83.], [0.; 4]).to_radians();
        let pitch = curve([-4., -21., -20., -23.], [0.; 4]).to_radians();
        let roll = curve([0., 0., -6., -22.], [0., 0., -9., 0.]).to_radians();
        let forward = local
            * DVec3::new(
                bearing.sin() * pitch.cos(),
                pitch.sin(),
                -bearing.cos() * pitch.cos(),
            )
            .as_vec3();
        let mut camera = Transform::IDENTITY.looking_to(forward, up.as_vec3());
        camera.rotate_local_z(roll as f32);
        Self {
            origin,
            camera,
            altitude_m,
        }
    }
}

fn place(
    track: Res<Track>,
    mut camera: Single<(&mut Transform, &mut Projection), With<Camera3d>>,
    mut globe: Query<&mut Visibility, With<GlobeLayer>>,
    mut layers: Query<&mut Visibility, (With<Layer>, Without<GlobeLayer>)>,
    mut paints: ResMut<Assets<Paint>>,
) {
    if !track.is_changed() {
        return;
    }
    for mut visible in &mut globe {
        *visible = if track.active() {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
    }
    let (transform, projection) = &mut *camera;
    let Projection::Perspective(lens) = &mut **projection else {
        return;
    };
    let Some(phase) = track.phase else {
        for mut visible in &mut layers {
            *visible = Visibility::Hidden;
        }
        lens.near = crate::view::NEAR;
        lens.far = PerspectiveProjection::default().far;
        return;
    };
    let shot = Shot::at(phase);
    **transform = shot.camera;
    lens.near = 0.5;
    lens.far = 16_000_000.;
    let center = -DVec3::Y * RADIUS_M - shot.origin;
    for (_, paint) in paints.iter_mut() {
        paint.planet = center.as_vec3().extend(shot.altitude_m as f32);
    }
    for mut visible in &mut layers {
        *visible = Visibility::Inherited;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};

    #[test]
    fn track_altitude_and_clearance() {
        // 10 nm covers f64 rounding from adding and subtracting Earth's radius.
        for (i, altitude) in [8., 2000., 40_000., 400_000.].into_iter().enumerate() {
            let shot = Shot::at(i as f64);
            let radius = (shot.origin + DVec3::Y * RADIUS_M).length();
            assert!((radius - RADIUS_M - altitude).abs() < 1e-8);
        }
        let mut previous = 0.;
        for i in 0..=300 {
            let shot = Shot::at(f64::from(i) / 100.);
            assert!(shot.altitude_m > previous);
            previous = shot.altitude_m;
            assert_eq!(shot.camera.translation, Vec3::ZERO);
            // Horizon at LEO plus the downrange offset must fit inside the
            // 3,000 km inner disk of the baked patch, even when looking aft.
            let horizon = ((RADIUS_M + shot.altitude_m).powi(2) - RADIUS_M.powi(2)).sqrt();
            assert!(shot.origin.xz().length() + horizon < 3_000_000.);
        }
    }

    #[test]
    fn playback_pauses_scrubs_and_restarts_at_the_coast() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Track>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<AccumulatedMouseScroll>()
            .add_systems(Update, control);
        let mut step = |seconds, space, scroll| {
            let world = app.world_mut();
            world
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs(seconds));
            let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            if space {
                keys.press(KeyCode::Space);
            }
            world.resource_mut::<AccumulatedMouseScroll>().delta.y = scroll;
            app.update();
            let track = app.world().resource::<Track>();
            (track.phase.unwrap(), track.playing)
        };
        // Whole six-second segments, half steps and clamped endpoints are exact.
        assert_eq!(step(6, true, 0.), (1., true));
        assert_eq!(step(1, true, 0.), (1., false));
        assert_eq!(step(1, false, -10.), (0.5, false));
        assert_eq!(step(15, true, 0.), (3., false));
        assert_eq!(step(0, true, 0.), (0., true));
    }

    #[test]
    fn presets_switch_layers_and_reset_globe_projection() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<crate::view::Orbit>()
            .init_resource::<Track>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<Assets<Paint>>()
            .add_systems(Update, (control, navigate, place).chain());
        let camera = app.world_mut().spawn(Camera3d::default()).id();
        let globe = app
            .world_mut()
            .spawn((GlobeLayer, Visibility::Inherited))
            .id();
        let terrain = app
            .world_mut()
            .spawn((Layer::Terrain, Visibility::Hidden, Transform::default()))
            .id();
        app.update();
        let initial = *app.world().get::<Transform>(camera).unwrap();
        for (i, key) in [
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
            KeyCode::KeyR,
        ]
        .into_iter()
        .enumerate()
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(key);
            app.update();
            let world = app.world();
            let expected = if i == 4 {
                initial
            } else {
                Shot::at(i as f64).camera
            };
            // Both paths assign the same preset values, so exact equality is expected.
            assert_eq!(*world.get::<Transform>(camera).unwrap(), expected);
            assert_eq!(
                *world.get::<Visibility>(globe).unwrap() == Visibility::Hidden,
                i < 4
            );
            assert_eq!(
                *world.get::<Visibility>(terrain).unwrap() == Visibility::Inherited,
                i < 4
            );
            let Projection::Perspective(lens) = world.get::<Projection>(camera).unwrap() else {
                panic!()
            };
            assert_eq!(lens.near, if i == 4 { crate::view::NEAR } else { 0.5 });
        }
    }
}
