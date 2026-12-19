//! The playhead uses time since entry to avoid losing fractional
//! seconds against the J2000 epoch. Only accepted frames enter the history.
use apsinaut_physics::{
    BodyId, SolarSystem, SurfaceFrame,
    meteor_entry::{Atmosphere, Entry, Event, Frame, ThermalModel},
};
use bevy::math::DVec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplayPoint {
    /// Earth-centered, Earth-fixed meters (+X east at Greenwich, +Y north).
    pub position_m: DVec3,
    pub elapsed_s: f64,
    pub height_m: f64,
    pub pressure_pa: f64,
    pub temperature_k: f64,
    pub mass_kg: f64,
    pub radius_m: f64,
    pub flux_w_m2: f64,
    pub event: Option<Event>,
}

struct Record {
    frame: Frame,
    position_m: DVec3,
}

impl From<Frame> for Record {
    fn from(frame: Frame) -> Self {
        let earth = frame.system.state(BodyId::Earth);
        let fixed = SurfaceFrame::Earth.rotation(frame.system.seconds());
        Self {
            position_m: fixed * (frame.particle.position_m - earth.position_m),
            frame,
        }
    }
}

struct Live {
    flight: Entry,
    // Index into records and the full state at that exact frame.
    checkpoints: Vec<(usize, Entry)>,
}

pub struct Timeline {
    records: Vec<Record>,
    live: Option<Live>,
    previous_s: f64,
    tick_s: f64,
    current_s: f64,
}

impl Timeline {
    pub fn new(live: bool) -> Self {
        let flight = Entry::new(Atmosphere::Exponential, ThermalModel::Ablation);
        let (records, live) = if live {
            (
                vec![flight.frame().into()],
                Some(Live {
                    checkpoints: vec![(0, flight.clone())],
                    flight,
                }),
            )
        } else {
            (flight.frames().map(Record::from).collect(), None)
        };
        Self {
            records,
            live,
            previous_s: 0.,
            tick_s: 0.,
            current_s: 0.,
        }
    }

    pub fn is_live(&self) -> bool {
        self.live.is_some()
    }

    pub fn capture_times(&self) -> [f64; 3] {
        let peak = self
            .records
            .iter()
            .map(|r| r.frame.sample)
            .max_by(|a, b| a.dynamic_pressure_pa.total_cmp(&b.dynamic_pressure_pa))
            .unwrap();
        [0., peak.elapsed_s, self.last_s()]
    }

    fn last_s(&self) -> f64 {
        self.records.last().unwrap().frame.sample.elapsed_s
    }

    pub fn time(&self, fraction: f64) -> f64 {
        // A fast tick can overshoot the endpoint. Hold the last sample
        // for the remainder of that tick without stretching the flight.
        (self.previous_s + fraction * self.tick_s).min(self.current_s)
    }

    pub(super) fn advance(&mut self, dt: f64) -> bool {
        self.previous_s = self.current_s;
        self.tick_s = dt;
        self.move_to(self.current_s + dt);
        self.current_s == self.previous_s
            && self.records.last().unwrap().frame.sample.event.is_some()
    }

    pub(super) fn seek(&mut self, seconds: f64) {
        self.tick_s = 0.;
        self.move_to(seconds.max(0.));
        self.previous_s = self.current_s;
    }

    fn move_to(&mut self, seconds: f64) {
        if let Some(live) = &mut self.live {
            if seconds < self.current_s {
                let index = live
                    .checkpoints
                    .partition_point(|(i, _)| self.records[*i].frame.sample.elapsed_s <= seconds);
                live.checkpoints.truncate(index);
                let (i, checkpoint) = live.checkpoints.last().unwrap();
                live.flight = checkpoint.clone();
                self.records.truncate(i + 1);
            }
            // Keep the first sample at or beyond the playhead even on a
            // fractional seek. Resume from that grid, never from a display point.
            while self.records.last().unwrap().frame.sample.elapsed_s < seconds {
                let Some(frame) = live.flight.step() else {
                    break;
                };
                if frame.sample.elapsed_s.fract() == 0. {
                    live.checkpoints
                        .push((self.records.len(), live.flight.clone()));
                }
                self.records.push(frame.into());
            }
        }
        self.current_s = seconds.min(self.last_s());
    }

    // A tick can span many RK steps. Locate adjacent samples by time, also
    // handling the shortened final step and exact endpoint without rounding.
    fn bracket(&self, seconds: f64) -> (&Record, &Record, f64) {
        let i = self
            .records
            .partition_point(|r| r.frame.sample.elapsed_s <= seconds);
        let a = &self.records[i.saturating_sub(1)];
        let Some(b) = self.records.get(i) else {
            return (a, a, 0.);
        };
        let start = a.frame.sample.elapsed_s;
        (a, b, (seconds - start) / (b.frame.sample.elapsed_s - start))
    }

    pub(super) fn system(&self, fraction: f64) -> SolarSystem {
        let (a, b, f) = self.bracket(self.time(fraction));
        a.frame.system.interpolate(&b.frame.system, f)
    }

    pub fn point(&self, seconds: f64) -> DisplayPoint {
        let seconds = seconds.clamp(0., self.last_s());
        let (a, b, f) = self.bracket(seconds);
        let (s, t) = (a.frame.sample, b.frame.sample);
        let mix = |x: f64, y: f64| x + f * (y - x);
        DisplayPoint {
            position_m: a.position_m + (b.position_m - a.position_m) * f,
            elapsed_s: seconds,
            height_m: mix(s.height_m, t.height_m),
            pressure_pa: mix(s.dynamic_pressure_pa, t.dynamic_pressure_pa),
            temperature_k: mix(s.temperature_k, t.temperature_k),
            mass_kg: mix(s.mass_kg, t.mass_kg),
            radius_m: mix(s.radius_m, t.radius_m),
            flux_w_m2: mix(s.heat_flux_w_m2, t.heat_flux_w_m2),
            event: s.event,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::{DynamicsPlugin, SimulationClock};
    use apsinaut_physics::meteor_entry::{STEP_S, trajectory};
    use bevy::prelude::{App, Fixed, FixedUpdate, Time};

    #[test]
    fn recording_matches_every_telemetry_row_and_refined_endpoint() {
        let replay = Timeline::new(false);
        let mut max_error = 0_f64;
        let mut count = 0;
        for (i, s) in trajectory(Atmosphere::Exponential).enumerate() {
            count += 1;
            let p = replay.point(s.elapsed_s);
            // At sample times there is no interpolation or conversion of SI values.
            assert_eq!(s, replay.records[i].frame.sample);
            assert_eq!(p.pressure_pa, s.dynamic_pressure_pa);
            assert_eq!(p.height_m, s.height_m);
            assert_eq!(p.mass_kg, s.mass_kg);
            assert_eq!(p.temperature_k, s.temperature_k);
            assert_eq!(p.event, s.event);
            assert_eq!(p.radius_m, s.radius_m);
            assert_eq!(p.flux_w_m2, s.heat_flux_w_m2);
            max_error =
                max_error.max((p.position_m.length() - crate::earth::RADIUS_M - s.height_m).abs());
        }
        eprintln!(
            "{} frames, max Earth-fixed radial error {max_error:e} m",
            count
        );
        assert_eq!(count, replay.records.len());
        // 10 nm covers a rotation and two norms at an Earth radius in f64.
        assert!(max_error < 1e-8);
        let [first, peak, last] = replay.capture_times();
        assert_eq!(first, 0.);
        assert_eq!(peak, 7.40625); // Baseline peak is on the exact binary grid.
        let before = replay.records[count - 2].frame.sample.elapsed_s;
        assert!(last - before < STEP_S);
        let mid = replay.point((before + last) / 2.);
        assert!(mid.event.is_none());
        assert_eq!(replay.point(last).event, Some(Event::SphereCrossing));
        assert_eq!(replay.point(last + 1.), replay.point(last));
        let midpoint = (replay.point(before).position_m + replay.point(last).position_m) / 2.;
        assert!(mid.position_m.distance(midpoint) < 1e-8); // Same 10 nm budget.
    }

    #[test]
    fn fixed_clock_live_rates_pause_and_rewind_reproduce_recording() {
        let reference = Timeline::new(false);
        let mut app = App::new();
        let mut fixed = Time::<Fixed>::from_hz(64.);
        fixed.advance_by(fixed.timestep());
        app.insert_resource(fixed).add_plugins(DynamicsPlugin);
        for (rate, ticks) in [(0, 600), (1, 60), (2, 10), (3, 1)] {
            let mut clock = SimulationClock::at(crate::earth::BODY.start_utc, false).unwrap();
            clock.start_entry(true);
            clock.change_rate(rate);
            app.insert_resource(clock);
            for _ in 0..ticks {
                app.world_mut().run_schedule(FixedUpdate);
            }
            let mut clock = app.world_mut().resource_mut::<SimulationClock>();
            let check = |clock: &SimulationClock, seconds: f64| {
                let live = clock.entry().unwrap();
                assert_eq!(live.time(1.), seconds);
                // Identical RK steps at every rate must be bit-for-bit equal.
                assert_eq!(live.point(seconds), reference.point(seconds));
                let i = live.records.len() - 1;
                assert_eq!(live.records[i].frame, reference.records[i].frame);
            };
            check(&clock, 9.375);
            let t = clock.entry().unwrap().time(0.5);
            clock.retime(0.5, -2.001, true);
            check(&clock, t - 2.001);
            assert_eq!(clock.rate(), 0);
            assert_eq!(clock.sample(0.), clock.sample(1.));
            clock.retime(0., 9.375 - (t - 2.001), true);
            check(&clock, 9.375);
            clock.retime(1., 60., false);
            check(&clock, reference.last_s());
            clock.retime(1., -100., false);
            check(&clock, 0.);
        }
    }

    #[test]
    fn fastest_tick_stops_at_the_same_endpoint_and_interpolates_in_history() {
        let mut replay = Timeline::new(false);
        let mut live = Timeline::new(true);
        for timeline in [&mut replay, &mut live] {
            // One 3600× tick spans the entire flight. The next tick holds
            // the final frame so overstep interpolation cannot loop it.
            assert!(!timeline.advance(3600. / 64.));
            let peak = timeline.capture_times()[1];
            let fraction = peak / (3600. / 64.);
            assert_eq!(timeline.time(0.5), 28.125); // Half a tick is exactly representable.
            assert_eq!(timeline.time(0.75), timeline.last_s());
            let (a, _, _) = timeline.bracket(peak);
            assert_eq!(timeline.system(fraction), a.frame.system);
            assert!(timeline.advance(3600. / 64.));
            assert_eq!(timeline.time(0.), timeline.last_s());
        }
        assert_eq!(replay.system(0.), live.system(0.));
        assert_eq!(replay.point(replay.last_s()), live.point(live.last_s()));
    }
}
