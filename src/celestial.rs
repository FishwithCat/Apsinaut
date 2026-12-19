//! Presentation of the interpolated orbital state in the selected surface frame.
use crate::body::{BODIES, Body};
use crate::simulation::{J2000_UNIX, SimulationClock};
use apsinaut_physics::SolarSystem;
use bevy::{
    math::{DMat3, DVec3},
    prelude::*,
};
use chrono::{DateTime, Utc};

pub struct Pose {
    /// Relative to the observer body's center, in meters and scene axes.
    pub center_m: DVec3,
    /// Local surface axes to scene axes.
    pub basis: DMat3,
}

#[derive(Resource)]
pub struct SkyState {
    pub poses: Vec<Pose>,
    pub active: usize,
    pub source: usize,
    pub fixed_to_inertial: DMat3,
    pub studio: bool,
    pub seconds: f64,
}

impl SkyState {
    fn new(body: &Body, system: &SolarSystem, studio: bool) -> Self {
        let seconds = system.seconds();
        let origin = system.state(body.id).position_m;
        // Terrain cameras turn with the surface. A stellar orbit uses fixed
        // axes so the rotating photosphere moves beneath the observer.
        let fixed = (body.rotation)(if body.is_star() { 0. } else { seconds });
        let poses = BODIES
            .iter()
            .map(|entry| Pose {
                center_m: fixed * (system.state(entry.id).position_m - origin),
                basis: fixed * (entry.rotation)(seconds).transpose(),
            })
            .collect();
        Self {
            poses,
            active: BODIES
                .iter()
                .position(|b| b.id == body.id)
                .expect("registered observer"),
            source: BODIES
                .iter()
                .position(Body::is_star)
                .expect("primary light source"),
            fixed_to_inertial: fixed.transpose(),
            studio,
            seconds,
        }
    }

    pub fn light_m(&self) -> DVec3 {
        self.poses[self.source].center_m
    }

    pub fn label(&self, clock: &SimulationClock) -> String {
        let date = DateTime::<Utc>::from_timestamp(J2000_UNIX + self.seconds.floor() as i64, 0)
            .expect("simulation date out of range");
        let mode = if self.studio {
            "Studio"
        } else {
            BODIES[self.source].name
        };
        let rate = clock.rate();
        format!(
            "{mode} · {} UTC · {rate}×",
            date.format("%Y-%m-%d %H:%M:%S")
        )
    }
}

pub struct CelestialPlugin {
    pub studio: bool,
    pub interactive: bool,
}

impl Plugin for CelestialPlugin {
    fn build(&self, app: &mut App) {
        let system = app.world().resource::<SimulationClock>().current();
        let body = app.world().resource::<Body>();
        app.insert_resource(SkyState::new(body, system, self.studio))
            .add_systems(Update, sample_sky);
        if self.interactive {
            app.add_systems(Update, controls.before(sample_sky));
        }
    }
}

pub fn sample_sky(
    body: Res<crate::body::Body>,
    time: Res<Time<Fixed>>,
    clock: Res<SimulationClock>,
    mut sky: ResMut<SkyState>,
) {
    let system = clock.sample(time.overstep_fraction_f64());
    let seconds = system.seconds();
    if body.is_changed() || seconds != sky.seconds || clock.is_changed() {
        *sky = SkyState::new(&body, &system, sky.studio);
    }
}

fn controls(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time<Fixed>>,
    mut clock: ResMut<SimulationClock>,
    mut sky: ResMut<SkyState>,
) {
    if keys.just_pressed(KeyCode::KeyL) {
        sky.studio = !sky.studio;
    }
    let rate = isize::from(keys.just_pressed(KeyCode::Equal))
        - isize::from(keys.just_pressed(KeyCode::Minus));
    if rate != 0 {
        clock.change_rate(rate);
    }
    let jumps = i32::from(keys.just_pressed(KeyCode::BracketRight))
        - i32::from(keys.just_pressed(KeyCode::BracketLeft));
    let toggle_pause = keys.just_pressed(KeyCode::KeyP);
    if let Some(entry) = clock.entry()
        && keys.just_pressed(KeyCode::KeyR)
    {
        let elapsed = entry.time(0.);
        clock.retime(0., -elapsed, toggle_pause);
    } else if clock.entry().is_some() && keys.just_pressed(KeyCode::KeyI) {
        clock.replay_impact();
    } else if toggle_pause || jumps != 0 {
        let interval = if clock.entry().is_some() { 1. } else { 3600. };
        clock.retime(
            time.overstep_fraction_f64(),
            f64::from(jumps) * interval,
            toggle_pause,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::DynamicsPlugin;

    fn sun(utc: &str) -> DVec3 {
        apsinaut_physics::SurfaceFrame::Earth
            .sun_direction(SimulationClock::at(utc, true).unwrap().current())
    }

    #[test]
    fn subsolar_longitude_moves_west_and_seasons_reverse() {
        // Near the March equinox the equation of time shifts solar noon
        // by about 2 degrees. Allow 3 degrees including the date offset.
        for (hour, expected) in [
            (0, -DVec3::Z),
            (6, DVec3::X),
            (12, DVec3::Z),
            (18, -DVec3::X),
        ] {
            let v = sun(&format!("2026-03-20T{hour:02}:00:00Z"));
            assert!(v.angle_between(expected) < 3_f64.to_radians());
            // Unit length to a few rounding errors in rotation and normalization.
            assert!((v.length() - 1.).abs() < 1e-14);
        }
        for (month, sign) in [(6, 1.), (12, -1.)] {
            for hour in [0, 12] {
                let v = sun(&format!("2026-{month:02}-21T{hour:02}:00:00Z"));
                // Within 0.1 degree of mean obliquity on the solstice date.
                assert!((v.y.asin().to_degrees() - sign * 23.44).abs() < 0.1);
            }
        }
    }

    #[test]
    fn fixed_schedule_interpolates_across_render_rates() {
        use bevy::time::{TimePlugin, TimeUpdateStrategy};
        use std::time::Duration;

        for frames in [1, 3, 9] {
            let mut app = App::new();
            app.insert_resource(crate::earth::BODY);
            let mut clock = SimulationClock::at("2000-01-01T12:00:00Z", false).unwrap();
            clock.change_rate(4);
            app.add_plugins(TimePlugin)
                .insert_resource(Time::<Fixed>::from_hz(64.))
                .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_nanos(
                    70_312_500 / frames,
                )))
                .insert_resource(clock)
                .add_plugins(DynamicsPlugin)
                .add_plugins(CelestialPlugin {
                    studio: false,
                    interactive: false,
                });
            app.update(); // Establish the real clock's origin.
            for _ in 0..frames {
                app.update();
            }
            // 70,312,500 ns is exactly 4.5 ticks. At 3600x each tick
            // spans 56.25 s. The displayed time trails by one tick.
            assert_eq!(
                app.world()
                    .resource::<SimulationClock>()
                    .current()
                    .seconds(),
                225.
            );
            assert_eq!(app.world().resource::<SkyState>().seconds, 196.875);
        }
    }

    #[test]
    fn paused_clock_seeks_and_studio_switch_preserves_solar_direction() {
        let mut app = App::new();
        app.insert_resource(crate::earth::BODY);
        app.init_resource::<Time<Fixed>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(SimulationClock::at("2026-03-20T00:00:00Z", false).unwrap())
            .add_plugins(DynamicsPlugin)
            .add_plugins(CelestialPlugin {
                studio: false,
                interactive: true,
            });
        let press = |app: &mut App, key| {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
        };
        press(&mut app, KeyCode::KeyP);
        press(&mut app, KeyCode::Equal);
        press(&mut app, KeyCode::BracketRight);
        assert_eq!(app.world().resource::<SimulationClock>().rate(), 0);
        app.world_mut().run_schedule(FixedUpdate);
        let before = app.world().resource::<SkyState>().light_m().normalize();
        press(&mut app, KeyCode::KeyL);
        let state = app.world().resource::<SkyState>();
        assert!(state.studio);
        assert_eq!(state.light_m().normalize(), before);
        // Integrated and independently seeded solar directions should agree
        // within 1 arcsecond after an hour despite omitted planetary forces.
        assert!(before.angle_between(sun("2026-03-20T01:00:00Z")) < 5e-6);
        press(&mut app, KeyCode::BracketLeft);
        press(&mut app, KeyCode::KeyP);
        assert_eq!(app.world().resource::<SimulationClock>().rate(), 10);
        // Time reversal leaves at most rounding error in the unit vector.
        assert!(
            app.world()
                .resource::<SkyState>()
                .light_m()
                .normalize()
                .distance(sun("2026-03-20T00:00:00Z"))
                < 1e-12
        );
    }
}
