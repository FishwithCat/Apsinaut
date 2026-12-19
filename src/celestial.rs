//! Simulation seconds relative to J2000 noon (2000-01-01 12:00 UTC).
//! UTC approximates UT1 here. Each calendar day has 86,400 seconds.
use bevy::{math::DVec3, prelude::*};
use chrono::{DateTime, Utc};

const J2000_UNIX: i64 = 946_728_000;
const DAY: f64 = 86_400.;
const RATES: [u32; 5] = [1, 10, 60, 600, 3600];

/// Previous and current fixed tick, in simulated seconds since J2000.
/// The Sun is evaluated analytically at the interpolated instant. No orbital
/// integration step is scaled up by the clock rate.
#[derive(Resource)]
pub struct SimulationClock {
    previous: f64,
    current: f64,
    rate: usize,
    paused: bool,
}

impl SimulationClock {
    pub fn at(utc: &str, paused: bool) -> Result<Self, String> {
        let date = DateTime::parse_from_rfc3339(utc)
            .map_err(|_| "Expected an ISO timestamp such as 2026-03-20T07:00:00Z")?;
        let seconds = (date.timestamp() - J2000_UNIX) as f64
            + f64::from(date.timestamp_subsec_nanos()) * 1e-9;
        Ok(Self {
            previous: seconds,
            current: seconds,
            rate: 0,
            paused,
        })
    }

    /// Current fixed tick in seconds since 2000-01-01 12:00 UTC.
    pub fn seconds(&self) -> f64 {
        self.current
    }

    fn seek(&mut self, seconds: f64) {
        self.previous = seconds;
        self.current = seconds;
    }

    fn advance(&mut self, step: f64) {
        if !self.paused {
            self.previous = self.current;
            self.current += step * f64::from(RATES[self.rate]);
        }
    }

    fn sample(&self, fraction: f64) -> f64 {
        self.previous + (self.current - self.previous) * fraction
    }

    pub fn label(&self, sun: &SunState) -> String {
        let date = DateTime::<Utc>::from_timestamp(J2000_UNIX + sun.seconds.floor() as i64, 0)
            .expect("simulation date out of range");
        let mode = if sun.studio { "Studio" } else { "Sun" };
        let rate = if self.paused { 0 } else { RATES[self.rate] };
        format!(
            "{mode} · {} UTC · {rate}×",
            date.format("%Y-%m-%d %H:%M:%S")
        )
    }
}

/// Unit vector toward the Sun in Earth's fixed frame (+Y north, +Z at
/// Greenwich's equator, +X at 90° E). The camera never enters this model.
/// USNO approximate solar coordinates and equation of time, with the
/// right ascension and mean longitude expressed in radians for subtraction.
/// https://aa.usno.navy.mil/faq/sun_approx
pub fn direction(seconds: f64) -> DVec3 {
    let days = seconds / DAY;
    let g = (357.529 + 0.98560028 * days).to_radians();
    let q = (280.459 + 0.98564736 * days).to_radians();
    let longitude = q + (1.915 * g.sin() + 0.020 * (2. * g).sin()).to_radians();
    let obliquity = (23.439 - 0.00000036 * days).to_radians();
    let (sin_l, cos_l) = longitude.sin_cos();
    let (sin_e, cos_e) = obliquity.sin_cos();
    let ra = (cos_e * sin_l).atan2(cos_l);
    let subsolar_lon = ra - q - std::f64::consts::TAU * days.fract();
    let north = sin_e * sin_l;
    let radius = (1. - north * north).sqrt();
    DVec3::new(
        radius * subsolar_lon.sin(),
        north,
        radius * subsolar_lon.cos(),
    )
}

#[derive(Resource)]
pub struct SunState {
    pub body_fixed: DVec3,
    pub studio: bool,
    seconds: f64,
}

pub struct CelestialPlugin {
    pub studio: bool,
    pub interactive: bool,
}

impl Plugin for CelestialPlugin {
    fn build(&self, app: &mut App) {
        let seconds = app.world().resource::<SimulationClock>().seconds();
        let model = app.world().resource::<crate::body::Body>().sun;
        app.insert_resource(SunState {
            body_fixed: model(seconds),
            studio: self.studio,
            seconds,
        })
        .add_systems(FixedUpdate, tick)
        .add_systems(Update, sample_sun);
        if self.interactive {
            app.add_systems(Update, controls.before(sample_sun));
        }
    }
}

fn tick(time: Res<Time<Fixed>>, mut clock: ResMut<SimulationClock>) {
    clock.advance(time.delta_secs_f64());
}

pub fn sample_sun(
    body: Res<crate::body::Body>,
    time: Res<Time<Fixed>>,
    clock: Res<SimulationClock>,
    mut sun: ResMut<SunState>,
) {
    let seconds = clock.sample(time.overstep_fraction_f64());
    if seconds != sun.seconds {
        sun.seconds = seconds;
        sun.body_fixed = (body.sun)(seconds);
    }
}

fn controls(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time<Fixed>>,
    mut clock: ResMut<SimulationClock>,
    mut sun: ResMut<SunState>,
) {
    if keys.just_pressed(KeyCode::KeyL) {
        sun.studio = !sun.studio;
    }
    if keys.just_pressed(KeyCode::Equal) {
        clock.rate = (clock.rate + 1).min(RATES.len() - 1);
    }
    if keys.just_pressed(KeyCode::Minus) {
        clock.rate = clock.rate.saturating_sub(1);
    }
    let hours = i32::from(keys.just_pressed(KeyCode::BracketRight))
        - i32::from(keys.just_pressed(KeyCode::BracketLeft));
    if keys.just_pressed(KeyCode::KeyP) || hours != 0 {
        let now = clock.sample(time.overstep_fraction_f64());
        clock.seek(now + f64::from(hours) * 3600.);
        if keys.just_pressed(KeyCode::KeyP) {
            clock.paused = !clock.paused;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sun(utc: &str) -> DVec3 {
        direction(SimulationClock::at(utc, true).unwrap().current)
    }

    #[test]
    fn epoch_and_utc_offsets() {
        // Both instants and the half second are exact binary values.
        assert_eq!(
            SimulationClock::at("2000-01-01T20:00:00+08:00", true)
                .unwrap()
                .current,
            0.
        );
        assert_eq!(
            SimulationClock::at("1999-12-31T12:00:00.500Z", true)
                .unwrap()
                .current,
            -DAY + 0.5
        );
        assert!(SimulationClock::at("2026-02-29T00:00:00Z", true).is_err());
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
            // Unit length to a few rounding errors in sin, cos and sqrt.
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
    fn rates_reach_the_same_instant_and_interpolate() {
        let mut clock = SimulationClock::at("2026-03-20T00:00:00Z", false).unwrap();
        let start = clock.current;
        for (index, rate) in RATES.into_iter().enumerate() {
            clock.seek(start);
            clock.rate = index;
            for _ in 0..3600 * 64 / rate {
                clock.advance(1. / 64.);
            }
            // Whole seconds and tick fractions are exact in binary at this epoch.
            assert_eq!(clock.current, start + 3600.);
            assert_eq!(clock.sample(0.5), clock.current - f64::from(rate) / 128.);
            assert_eq!(direction(clock.current), direction(start + 3600.));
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
            clock.rate = RATES.len() - 1;
            app.add_plugins(TimePlugin)
                .insert_resource(Time::<Fixed>::from_hz(64.))
                .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_nanos(
                    70_312_500 / frames,
                )))
                .insert_resource(clock)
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
            assert_eq!(app.world().resource::<SimulationClock>().seconds(), 225.);
            assert_eq!(app.world().resource::<SunState>().seconds, 196.875);
        }
    }

    #[test]
    fn paused_clock_seeks_and_studio_switch_preserves_solar_direction() {
        let mut app = App::new();
        app.insert_resource(crate::earth::BODY);
        app.init_resource::<Time<Fixed>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(SimulationClock::at("2026-03-20T00:00:00Z", false).unwrap())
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
        let clock = app.world_mut().resource_mut::<SimulationClock>();
        assert!(clock.paused);
        assert_eq!(RATES[clock.rate], 10);
        app.world_mut().run_schedule(FixedUpdate);
        press(&mut app, KeyCode::KeyL);
        let state = app.world().resource::<SunState>();
        assert!(state.studio);
        // Both paths evaluate the exact same whole-second timestamp.
        assert_eq!(state.body_fixed, sun("2026-03-20T01:00:00Z"));
        press(&mut app, KeyCode::BracketLeft);
        press(&mut app, KeyCode::KeyP);
        assert!(!app.world().resource::<SimulationClock>().paused);
        assert_eq!(
            app.world().resource::<SunState>().body_fixed,
            sun("2026-03-20T00:00:00Z")
        );
    }
}
