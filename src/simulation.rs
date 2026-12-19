//! Fixed-time driver. No camera, terrain, lighting or window resources.
pub mod entry;
use apsinaut_physics::{SolarSystem, meteor_entry::ThermalModel};
use bevy::prelude::*;
use chrono::DateTime;

pub const J2000_UNIX: i64 = 946_728_000;
pub const RATES: [u32; 7] = [1, 10, 60, 600, 3600, 36_000, 360_000];

pub struct DynamicsPlugin;

impl Plugin for DynamicsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(FixedUpdate, tick);
    }
}

fn tick(time: Res<Time<Fixed>>, mut clock: ResMut<SimulationClock>) {
    if !clock.paused {
        clock.advance(time.delta_secs_f64());
    }
}

#[derive(Resource)]
pub struct SimulationClock {
    previous: SolarSystem,
    current: SolarSystem,
    entry: Option<Box<entry::Timeline>>,
    rate: usize,
    paused: bool,
}

impl SimulationClock {
    pub fn at(utc: &str, paused: bool) -> Result<Self, String> {
        let date = DateTime::parse_from_rfc3339(utc)
            .map_err(|_| "Expected an ISO timestamp such as 2026-03-20T07:00:00Z")?;
        let seconds = (date.timestamp() - J2000_UNIX) as f64
            + f64::from(date.timestamp_subsec_nanos()) * 1e-9;
        let current = SolarSystem::at(seconds);
        Ok(Self {
            previous: current,
            current,
            entry: None,
            rate: 0,
            paused,
        })
    }

    pub fn start_entry(&mut self, live: bool, model: ThermalModel) {
        let entry = entry::Timeline::new(live, model);
        self.current = entry.system(1.);
        self.previous = self.current;
        self.entry = Some(Box::new(entry));
    }

    /// Replay the final half second of approach at normal speed, even
    /// after a fast-forward or an automatic pause at the end of the scene.
    pub fn replay_impact(&mut self) {
        if let Some(entry) = &mut self.entry {
            entry.seek(f64::INFINITY);
            if let Some(hit) = entry.impact() {
                entry.seek(hit.elapsed_s - 0.5);
                self.rate = 0;
                self.paused = false;
            }
            self.current = entry.system(1.);
            self.previous = self.current;
        }
    }

    pub fn entry(&self) -> Option<&entry::Timeline> {
        self.entry.as_deref()
    }

    pub fn current(&self) -> &SolarSystem {
        &self.current
    }

    pub fn rate(&self) -> u32 {
        if self.paused { 0 } else { RATES[self.rate] }
    }

    pub fn change_rate(&mut self, delta: isize) {
        self.rate = self.rate.saturating_add_signed(delta).min(RATES.len() - 1);
    }

    fn advance(&mut self, step: f64) {
        self.previous = self.current;
        let dt = step * f64::from(self.rate());
        if let Some(entry) = &mut self.entry {
            self.paused = entry.advance(dt);
            self.current = entry.system(1.);
        } else {
            self.current.advance(dt);
        }
    }

    pub fn sample(&self, fraction: f64) -> SolarSystem {
        if let Some(entry) = &self.entry {
            return entry.system(fraction);
        }
        self.previous.interpolate(&self.current, fraction)
    }

    /// Start from the displayed instant, integrating the partial tick rather
    /// than feeding the interpolated trajectory back into simulation.
    pub fn retime(&mut self, fraction: f64, offset_s: f64, toggle_pause: bool) {
        if let Some(entry) = &mut self.entry {
            entry.seek(entry.time(fraction) + offset_s);
            self.current = entry.system(1.);
            self.previous = self.current;
            self.paused ^= toggle_pause;
            return;
        }
        let partial = (self.current.seconds() - self.previous.seconds()) * fraction;
        self.current = self.previous;
        self.current.advance(partial);
        self.current.advance(offset_s);
        self.previous = self.current;
        self.paused ^= toggle_pause;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use apsinaut_physics::BodyId;

    #[test]
    fn epoch_and_utc_offsets() {
        // Both instants and the half second are exact binary values.
        assert_eq!(
            SimulationClock::at("2000-01-01T20:00:00+08:00", true)
                .unwrap()
                .current
                .seconds(),
            0.
        );
        assert_eq!(
            SimulationClock::at("1999-12-31T12:00:00.500Z", true)
                .unwrap()
                .current
                .seconds(),
            -86_400. + 0.5
        );
        assert!(SimulationClock::at("2026-02-29T00:00:00Z", true).is_err());
    }

    #[test]
    fn headless_pause_integrates_the_partial_tick_and_resets_history() {
        use std::time::Duration;

        let mut app = App::new();
        let mut time = Time::<Fixed>::from_hz(64.);
        time.advance_by(Duration::from_nanos(15_625_000));
        let mut clock = SimulationClock::at("2026-03-20T00:00:00Z", false).unwrap();
        let mut expected = clock.current;
        clock.change_rate(4);
        app.insert_resource(time)
            .insert_resource(clock)
            .add_plugins(DynamicsPlugin);
        app.world_mut().run_schedule(FixedUpdate);
        let mut clock = app.world_mut().resource_mut::<SimulationClock>();
        let display = clock.sample(0.5);
        clock.retime(0.5, 0., true);

        // Half a 3600× tick is exact. The two integrations use identical
        // substeps. Linear interpolation follows a chord of the orbit.
        expected.advance(28.125);
        assert_eq!(display.seconds(), expected.seconds());
        assert_ne!(display.state(BodyId::Earth), expected.state(BodyId::Earth));
        assert_eq!(clock.current, expected);
        app.world_mut().run_schedule(FixedUpdate);
        let clock = app.world().resource::<SimulationClock>();
        assert_eq!(clock.current, expected);
        assert_eq!(clock.sample(0.), expected);
    }

    #[test]
    fn impact_shortcut_restarts_normal_speed_and_pause_holds_the_splash() {
        for live in [true, false] {
            let mut clock = SimulationClock::at(crate::earth::BODY.start_utc, true).unwrap();
            clock.start_entry(live, ThermalModel::Ablation);
            clock.change_rate(3);
            clock.replay_impact();
            assert_eq!(clock.rate(), 1);
            let start = clock.entry().unwrap().time(1.);
            // Binary 1/64 s ticks and the half-second lead are exact.
            for _ in 0..64 {
                clock.advance(1. / 64.);
            }
            clock.retime(1., 0., true);
            let entry = clock.entry().unwrap();
            let hit = entry.impact().unwrap();
            assert_eq!(hit.elapsed_s, start + 0.5);
            assert_eq!(entry.splash(entry.time(0.)), Some((hit, 0.5)));
            assert_eq!(clock.rate(), 0);
            assert_eq!(clock.sample(0.), clock.sample(1.));
            clock.retime(1., 10., false);
            clock.replay_impact();
            assert_eq!(clock.entry().unwrap().time(0.), start);
        }
    }

    #[test]
    fn rate_controls_stop_at_360000_and_step_back_down() {
        let mut clock = SimulationClock::at("2000-01-01T12:00:00Z", false).unwrap();
        for expected in [10, 60, 600, 3600, 36_000, 360_000, 360_000] {
            clock.change_rate(1);
            assert_eq!(clock.rate(), expected);
        }
        for _ in 0..64 {
            clock.advance(1. / 64.);
        }
        // Each tick spans exactly 5625 whole seconds at the maximum rate.
        assert_eq!(clock.current.seconds(), 360_000.);
        clock.change_rate(-1);
        assert_eq!(clock.rate(), 36_000);
    }

    #[test]
    fn rates_reach_the_same_trajectory_and_interpolate() {
        // One 360000× tick is an integral number of ticks at every rate.
        const INTERVAL_S: u32 = 5625;
        let mut clock = SimulationClock::at("2026-03-20T00:00:00Z", false).unwrap();
        let start = clock.current;
        let mut reference = start;
        reference.advance(f64::from(INTERVAL_S));
        for (index, rate) in RATES.into_iter().enumerate() {
            clock.current = start;
            clock.rate = index;
            for _ in 0..INTERVAL_S * 64 / rate {
                clock.advance(1. / 64.);
            }
            // Whole seconds and these tick fractions are exact in binary.
            assert_eq!(clock.current.seconds(), reference.seconds());
            let half = clock.sample(0.5);
            assert_eq!(half.seconds(), reference.seconds() - f64::from(rate) / 128.);
            for body in [BodyId::Sun, BodyId::Earth, BodyId::Moon] {
                let end = clock.current.state(body);
                let expected = reference.state(body);
                // Allow accumulation of ~30 µm position roundoff at 1 au
                // over 360000 ticks, and substep truncation in velocity.
                assert!(end.position_m.distance(expected.position_m) < 0.1);
                assert!(end.velocity_m_s.distance(expected.velocity_m_s) < 1e-6);
                let first = clock.previous.state(body);
                assert_eq!(
                    half.state(body).position_m,
                    (first.position_m + end.position_m) * 0.5
                );
            }
        }
    }
}
