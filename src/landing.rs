//! Vertical visual approach above a chosen subpoint. This moves the observer,
//! independently of orbital dynamics. All heights are in meters.
use crate::{
    body::{Body, SurfaceState},
    view::{Orbit, navigate},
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
enum Approach {
    #[default]
    Idle,
    Start(Destination),
    Descending(Destination, f64),
}

pub struct LandingPlugin(pub Option<Destination>);

impl Plugin for LandingPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(self.0.map_or(Approach::Idle, Approach::Start))
            .add_systems(PostUpdate, title);
        if !app.world().resource::<Body>().is_star() {
            app.add_systems(Update, drive.before(navigate));
        }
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
    let axis = |a, b| i32::from(input.keys.pressed(a)) - i32::from(input.keys.pressed(b));
    let yaw = axis(KeyCode::ArrowRight, KeyCode::ArrowLeft);
    let pitch = axis(KeyCode::ArrowUp, KeyCode::ArrowDown);
    if yaw != 0 || pitch != 0 {
        let step = time.delta_secs() * 70_f32.to_radians();
        orbit.target = None;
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
    let hint = match orbit.target {
        None => body
            .targets()
            .map(|(_, b)| format!("{} {}", if b.is_star() { "S" } else { "M" }, b.name))
            .collect::<Vec<_>>()
            .join(" · "),
        Some(i) => {
            let target = crate::body::BODIES[i];
            let center = sky.poses[i].center_m;
            let line = center - orbit.observer_m(&body, &surface);
            let km = line.length() / 1000.;
            let phase = if target.is_star() {
                String::new()
            } else {
                let light = (sky.light_m() - center).normalize();
                let lit = 50. * (1. - line.normalize().dot(light));
                format!(" · {lit:.0}% lit")
            };
            format!("{} · {km:.0} km{phase} · Esc", target.name)
        }
    };
    let text = format!("{text} · {} · {hint}", sky.label(&clock));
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
    #[test]
    fn interactive_approach_waits_and_can_be_interrupted() {
        let target = Destination::parse(&["86.925".into(), "27.9881".into()]).unwrap();
        let mut app = App::new();
        app.insert_resource(crate::earth::BODY)
            .insert_resource(
                crate::simulation::SimulationClock::at("2026-03-20T07:00:00Z", true).unwrap(),
            )
            .init_resource::<Time<Fixed>>()
            .add_plugins(crate::celestial::CelestialPlugin {
                studio: false,
                interactive: false,
            })
            .init_resource::<Time>()
            .insert_resource(Orbit::home(&crate::earth::BODY))
            .init_resource::<SurfaceState>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<AccumulatedMouseScroll>()
            .add_plugins(LandingPlugin(Some(target)))
            .add_systems(Update, navigate);
        app.world_mut().spawn(Window::default());
        app.world_mut().spawn(Camera3d::default());
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(250));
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
