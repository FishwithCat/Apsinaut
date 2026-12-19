//! Vertical visual approach above a chosen subpoint. This moves the observer,
//! independently of orbital dynamics. All heights are in meters.
use crate::{
    body::{Body, SurfaceState},
    view::{Orbit, navigate, select_body},
};
use bevy::{
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll},
    math::DVec3,
    prelude::*,
};

pub const EYE_M: f64 = 1.8;
pub const DURATION: f64 = 16.;

#[derive(Clone, Copy)]
pub struct Destination {
    lon: f64,
    lat: f64,
}

impl Destination {
    pub fn parse(values: &[String]) -> Result<Self, &'static str> {
        let parse = |i| values.get(i).and_then(|v: &String| v.parse::<f64>().ok());
        if let (Some(lon), Some(lat)) = (parse(0), parse(1))
            && (-180.0..=180.0).contains(&lon)
            && (-90.0..=90.0).contains(&lat)
        {
            Ok(Self { lon, lat })
        } else {
            Err("Expected longitude (-180..180) and latitude (-90..90) in degrees")
        }
    }

    pub fn view(self, clearance_m: f64) -> Orbit {
        Orbit::from_degrees(self.lon, self.lat, clearance_m)
    }

    pub fn at(self, seconds: f64) -> Orbit {
        let t = (seconds / DURATION).clamp(0., 1.);
        let u = t * t * (3. - 2. * t);
        self.view(if t == 1. {
            EYE_M
        } else {
            400_000. * (EYE_M / 400_000.).powf(u)
        })
    }

    fn from_direction(v: DVec3) -> Self {
        Self {
            lon: v.x.atan2(v.z).to_degrees(),
            lat: v.y.atan2(v.x.hypot(v.z)).to_degrees(),
        }
    }

    // The globe picker intersects the reference sphere. Terrain correction
    // happens vertically along the selected radius, without sliding the site.
    fn pick(radius_m: f64, origin: DVec3, dir: DVec3) -> Option<Self> {
        let mid = -origin.dot(dir);
        let disc = radius_m * radius_m - origin.cross(dir).length_squared();
        if disc < 0. || mid <= 0. {
            return None;
        }
        let hit = origin + dir * (mid - disc.sqrt()).max(0.);
        Some(Self::from_direction(hit))
    }
}

#[derive(Resource, Default)]
pub(crate) enum Approach {
    #[default]
    Idle,
    Start(Destination),
    Descending(Destination, f64),
}

pub struct LandingPlugin(pub Option<Destination>);

impl Plugin for LandingPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(self.0.map_or(Approach::Idle, Approach::Start))
            .add_systems(PostUpdate, title)
            .add_systems(
                Update,
                (
                    select_body.before(crate::celestial::sample_sky),
                    drive.before(navigate),
                )
                    .chain(),
            );
    }
}

#[derive(bevy::ecs::system::SystemParam)]
struct Controls<'w, 's> {
    keys: Res<'w, ButtonInput<KeyCode>>,
    mouse: Res<'w, ButtonInput<MouseButton>>,
    scroll: Res<'w, AccumulatedMouseScroll>,
    motion: Res<'w, AccumulatedMouseMotion>,
    window: Single<'w, 's, &'static Window>,
    camera: Single<'w, 's, (&'static Camera, &'static GlobalTransform), With<Camera3d>>,
}

fn drive(
    mut approach: ResMut<Approach>,
    mut orbit: ResMut<Orbit>,
    time: Res<Time>,
    body: Res<Body>,
    surface: Res<SurfaceState>,
    input: Controls,
) {
    if body.is_star() {
        return;
    }
    let axis = |a, b| i32::from(input.keys.pressed(a)) - i32::from(input.keys.pressed(b));
    let yaw = axis(KeyCode::ArrowRight, KeyCode::ArrowLeft);
    let pitch = axis(KeyCode::ArrowUp, KeyCode::ArrowDown);
    if yaw != 0 || pitch != 0 {
        let step = time.delta_secs() * 70_f32.to_radians();
        orbit.take_control();
        orbit.heading += yaw as f32 * step;
        orbit.tilt = (orbit.tilt + pitch as f32 * step).clamp(0., Orbit::MAX_TILT);
        *approach = Approach::Idle;
        return;
    }
    if input
        .keys
        .any_just_pressed([KeyCode::KeyR, KeyCode::Escape])
        || input.scroll.delta.y != 0.
        || (input.mouse.pressed(MouseButton::Left) && input.motion.delta != Vec2::ZERO)
    {
        *approach = Approach::Idle;
        return;
    }
    if input.keys.just_pressed(KeyCode::KeyG) {
        *approach = Approach::Start(Destination::from_direction(orbit.eye_m(&body)));
    }
    if input.mouse.just_pressed(MouseButton::Right)
        && let Some(pos) = input.window.cursor_position()
    {
        let (camera, transform) = *input.camera;
        if let Ok(ray) = camera.viewport_to_world(transform, pos)
            && let Some(destination) = Destination::pick(
                body.radius_m,
                transform.translation().as_dvec3() * body.radius_m,
                ray.direction.as_dvec3().normalize(),
            )
        {
            *approach = Approach::Start(destination);
        }
    }
    match *approach {
        // Advance only after the stream has seen the new destination.
        Approach::Start(target) => {
            *orbit = target.at(0.);
            *approach = Approach::Descending(target, 0.);
        }
        // Once the local footprint is available, blend it during descent.
        // Distant overview downloads must not pause the camera.
        Approach::Descending(target, elapsed) if !surface.waiting => {
            let seconds = (elapsed + time.delta_secs_f64()).min(DURATION);
            *orbit = target.at(seconds);
            *approach = if seconds == DURATION {
                Approach::Idle
            } else {
                Approach::Descending(target, seconds)
            };
        }
        _ => {}
    }
}

fn title(
    clock: Res<crate::simulation::SimulationClock>,
    sky: Res<crate::celestial::SkyState>,
    mut window: Single<&mut Window>,
    orbit: Res<Orbit>,
    body: Res<Body>,
    surface: Res<SurfaceState>,
    approach: Res<Approach>,
) {
    let dest = Destination::from_direction(orbit.eye_m(&body));
    let mode = if !matches!(*approach, Approach::Idle) {
        "Descending"
    } else if orbit.altitude_m <= EYE_M {
        "Landed"
    } else {
        "Orbit"
    };
    let status = surface.status;
    let clearance = if orbit.altitude_m > 20000. {
        format!("{:.1} km", orbit.altitude_m / 1000.)
    } else {
        format!(
            "{:.1} m AGL · ground {:.0} m",
            orbit.altitude_m - EYE_M,
            surface.ground_m
        )
    };
    let text = format!(
        "Apsinaut · {} · {mode} · {:+.5}°, {:+.5}° · {clearance} · {status}",
        body.name, dest.lon, dest.lat
    );
    let text = format!("{text} · {} · M Moon · S Sun · E Earth", sky.label(&clock));
    if window.title != text {
        window.title = text;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn approach_ends_at_eye_height_and_rejects_invalid_sites() {
        let site = Destination::parse(&["-180".into(), "90".into()]).unwrap();
        assert!(Destination::parse(&["NaN".into(), "0".into()]).is_err());
        assert!(Destination::parse(&["0".into(), "91".into()]).is_err());
        let mut previous = f64::INFINITY;
        for tick in 0..=960 {
            let height = site.at(tick as f64 / 60.).altitude_m;
            assert!(height < previous);
            previous = height;
        }
        assert_eq!(previous, EYE_M);
    }

    fn interactive(body: Body, target: Option<Destination>) -> (App, Entity) {
        let mut app = App::new();
        app.insert_resource(body)
            .insert_resource(
                crate::simulation::SimulationClock::at("2026-03-20T07:00:00Z", true).unwrap(),
            )
            .init_resource::<Time<Fixed>>()
            .add_plugins(crate::celestial::CelestialPlugin {
                studio: false,
                interactive: true,
            })
            .init_resource::<Time>()
            .insert_resource(Orbit::home(&body))
            .init_resource::<SurfaceState>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<AccumulatedMouseScroll>()
            .add_plugins(LandingPlugin(target))
            .add_systems(Update, navigate);
        app.world_mut().spawn(Window::default());
        let camera = app.world_mut().spawn(Camera3d::default()).id();
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(250));
        (app, camera)
    }

    fn press(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }

    fn scroll(app: &mut App, unit: bevy::input::mouse::MouseScrollUnit, delta: f32) {
        let mut wheel = app.world_mut().resource_mut::<AccumulatedMouseScroll>();
        wheel.unit = unit;
        wheel.delta.y = delta;
        app.update();
        app.world_mut()
            .resource_mut::<AccumulatedMouseScroll>()
            .delta = Vec2::ZERO;
    }

    #[test]
    fn manual_zoom_preserves_nadir_and_user_angles_across_the_entire_descent() {
        use bevy::input::mouse::MouseScrollUnit::{Line, Pixel};

        for body in [crate::earth::BODY, crate::moon::BODY] {
            let (mut app, camera) = interactive(body, None);
            let rotation = |app: &App| app.world().get::<Transform>(camera).unwrap().rotation;
            app.update();
            let nadir = rotation(&app);
            scroll(&mut app, Line, 200.);
            // Both height limits are exact clamps. At a fixed subpoint the
            // rotation has no height-dependent inputs, so require exact equality.
            assert_eq!(app.world().resource::<Orbit>().altitude_m, EYE_M);
            assert_eq!(rotation(&app), nadir);
            press(&mut app, KeyCode::ArrowUp);
            press(&mut app, KeyCode::ArrowRight);
            let oblique = rotation(&app);
            assert_ne!(oblique, nadir);
            for delta in [-3500., -6000., 3000., 6500.] {
                scroll(&mut app, Pixel, delta);
                assert_eq!(rotation(&app), oblique);
            }
            assert_eq!(app.world().resource::<Orbit>().altitude_m, EYE_M);
        }
    }

    #[test]
    fn scrolling_away_from_copernicus_keeps_the_slope_adjusted_view() {
        use crate::{
            moon::{BODY, Lola},
            terrain::Terrain,
        };
        use bevy::input::mouse::MouseScrollUnit::Line;

        let (mut app, camera) = interactive(BODY, None);
        let field = Lola::default();
        let mut orbit = Orbit::from_degrees(-20.08, 9.62, EYE_M);
        let tilt = orbit
            .slope_tilt(&BODY, |point, distance| {
                field
                    .elevation(point, distance, Lola::REFINEMENT.spacing_m(EYE_M, distance))
                    .0
            })
            .unwrap();
        assert!(tilt > orbit.tilt);
        orbit.tilt = tilt;
        app.insert_resource(orbit);
        app.update();
        let rotation = app.world().get::<Transform>(camera).unwrap().rotation;

        scroll(&mut app, Line, -20.);
        let orbit = app.world().resource::<Orbit>();
        assert!(orbit.altitude_m > EYE_M && orbit.altitude_m < 1000.);
        // A terrain update in the slope-following range must leave the
        // displayed angle untouched, even if the sampled skyline changes.
        assert_eq!(orbit.slope_tilt(&BODY, |_, _| unreachable!()), None);
        assert_eq!(
            app.world().get::<Transform>(camera).unwrap().rotation,
            rotation
        );
    }

    #[test]
    fn wheel_interrupts_at_the_displayed_angle_and_g_restarts_the_transition() {
        use bevy::input::mouse::MouseScrollUnit::Line;

        let target = Destination::parse(&["86.925".into(), "27.9881".into()]).unwrap();
        let (mut app, camera) = interactive(crate::earth::BODY, Some(target));
        let rotation = |app: &App| app.world().get::<Transform>(camera).unwrap().rotation;
        app.update();
        let nadir = rotation(&app);
        // The test clock advances in exact quarter seconds.
        for _ in 0..32 {
            app.update();
        }
        let midway = rotation(&app);
        let orbit = app.world().resource::<Orbit>();
        assert!(orbit.heading > 0. && orbit.heading < 46_f32.to_radians());
        assert!(orbit.tilt > 0. && orbit.tilt < 82_f32.to_radians());
        assert_ne!(midway, nadir);
        scroll(&mut app, Line, 200.);
        app.update();
        assert!(matches!(app.world().resource::<Approach>(), Approach::Idle));
        assert_eq!(app.world().resource::<Orbit>().altitude_m, EYE_M);
        assert_eq!(rotation(&app), midway);

        press(&mut app, KeyCode::KeyG);
        assert_eq!(rotation(&app), nadir);
        for _ in 0..64 {
            app.update();
        }
        let orbit = app.world().resource::<Orbit>();
        // At touchdown the blend is exactly one, preserving both target angles.
        assert_eq!(orbit.altitude_m, EYE_M);
        assert_eq!(orbit.heading, 46_f32.to_radians());
        assert_eq!(orbit.tilt, 82_f32.to_radians());
        let landed = rotation(&app);
        scroll(&mut app, Line, -200.);
        assert_eq!(rotation(&app), landed);
    }

    #[test]
    fn switching_while_paused_moves_the_observer_and_keeps_zoom_on_the_new_body() {
        use crate::{body::BODIES, celestial::SkyState, earth, moon, sun};
        let (mut app, camera) = interactive(earth::BODY, None);
        app.update();
        press(&mut app, KeyCode::KeyL);
        let start = app.world().resource::<SkyState>().seconds;
        for (key, next) in [
            (KeyCode::KeyM, moon::BODY),
            (KeyCode::KeyS, sun::BODY),
            (KeyCode::KeyE, earth::BODY),
            (KeyCode::KeyM, moon::BODY),
        ] {
            press(&mut app, key);
            let sky = app.world().resource::<SkyState>();
            assert!(sky.studio);
            assert_eq!(sky.seconds, start);
            assert_eq!(BODIES[sky.active].id, next.id);
            assert_eq!(sky.poses[sky.active].center_m, DVec3::ZERO);
            assert_eq!(app.world().resource::<Orbit>().altitude_m, next.home[2]);
            let Projection::Perspective(lens) = app.world().get::<Projection>(camera).unwrap()
            else {
                panic!()
            };
            // Exact f32 conversion of the same 5 cm clip distance in each frame.
            assert_eq!(lens.near, (0.05 / next.radius_m) as f32);
            let mut scroll = app.world_mut().resource_mut::<AccumulatedMouseScroll>();
            scroll.unit = bevy::input::mouse::MouseScrollUnit::Line;
            scroll.delta.y = 1.;
            app.update();
            app.update();
            app.world_mut()
                .resource_mut::<AccumulatedMouseScroll>()
                .delta = Vec2::ZERO;
            assert_eq!(app.world().resource::<Body>().id, next.id);
            let orbit = app.world().resource::<Orbit>();
            assert!(orbit.altitude_m < next.home[2]);
            let transform = app.world().get::<Transform>(camera).unwrap();
            assert_eq!(
                transform.translation,
                next.render_position(orbit.eye_m(&next))
            );
            press(&mut app, KeyCode::KeyR);
            assert_eq!(app.world().resource::<Orbit>().altitude_m, next.home[2]);
        }
    }

    #[test]
    fn switching_cancels_descent_and_landing_only_runs_on_solid_bodies() {
        let (mut app, _) = interactive(crate::sun::BODY, None);
        press(&mut app, KeyCode::KeyM);
        press(&mut app, KeyCode::KeyG);
        assert!(matches!(
            app.world().resource::<Approach>(),
            Approach::Descending(..)
        ));
        let mut surface = app.world_mut().resource_mut::<SurfaceState>();
        surface.waiting = true;
        surface.ground_m = 500.;
        press(&mut app, KeyCode::KeyS);
        press(&mut app, KeyCode::KeyG);
        let surface = app.world().resource::<SurfaceState>();
        assert!(!surface.waiting);
        assert_eq!(surface.ground_m, 0.);
        assert_eq!(
            app.world().resource::<Orbit>().altitude_m,
            crate::sun::BODY.home[2]
        );
        assert!(matches!(app.world().resource::<Approach>(), Approach::Idle));
        press(&mut app, KeyCode::KeyE);
        app.update();
        assert_eq!(
            app.world().resource::<Orbit>().altitude_m,
            crate::earth::BODY.home[2]
        );
    }

    #[test]
    fn interactive_approach_waits_and_can_be_interrupted() {
        let target = Destination::parse(&["86.925".into(), "27.9881".into()]).unwrap();
        let (mut app, _) = interactive(crate::earth::BODY, Some(target));
        app.world_mut().resource_mut::<SurfaceState>().waiting = true;
        for _ in 0..15 {
            app.update();
        }
        // The first pose must hold at the exact orbital altitude.
        assert_eq!(
            app.world().resource::<Orbit>().altitude_m,
            target.at(0.).altitude_m
        );
        // Former demo bindings must never redirect or cancel a landing.
        for key in [KeyCode::Space, KeyCode::Digit1, KeyCode::KeyW] {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key);
        }
        app.world_mut().resource_mut::<SurfaceState>().waiting = false;
        app.update();
        let orbit = app.world().resource::<Orbit>();
        let (height, heading) = (orbit.altitude_m, orbit.heading);
        assert!(height < target.at(0.).altitude_m);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowRight);
        app.update();
        let orbit = app.world().resource::<Orbit>();
        assert!(matches!(
            *app.world().resource::<Approach>(),
            Approach::Idle
        ));
        assert_eq!(orbit.altitude_m, height);
        assert!(orbit.heading > heading);
    }

    #[test]
    fn pick_rejects_space_and_uses_visible_hemisphere() {
        let radius = crate::moon::BODY.radius_m;
        let eye = DVec3::Z * (radius + 400000.);
        assert!(Destination::pick(radius, eye, DVec3::X).is_none());
        let site = Destination::pick(radius, eye, DVec3::NEG_Z).unwrap();
        assert_eq!((site.lon, site.lat), (0., 0.));
    }
}
