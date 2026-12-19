//! The playhead uses time since entry to avoid losing fractional
//! seconds against the J2000 epoch. Only accepted frames enter the history.
use apsinaut_physics::{
    BodyId, SolarSystem, SurfaceFrame,
    meteor_entry::{Atmosphere, Entry, Event, Frame, LightModel, LightSample, ThermalModel},
};
use bevy::math::DVec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplayPoint {
    /// Earth-centered, Earth-fixed meters (+X east at Greenwich, +Y north).
    pub position_m: DVec3,
    /// Body velocity through the air in the same Earth-fixed axes (m/s).
    pub air_relative_velocity_m_s: DVec3,
    pub density_kg_m3: f64,
    pub elapsed_s: f64,
    pub height_m: f64,
    pub pressure_pa: f64,
    pub surface_temperature_k: f64,
    pub core_temperature_k: f64,
    pub mass_kg: f64,
    pub mass_loss_rate_kg_s: f64,
    pub radius_m: f64,
    pub flux_w_m2: f64,
    pub light: LightSample,
    pub event: Option<Event>,
}

/// Seconds of surface motion after first contact in the open-ocean scene.
pub const SPLASH_S: f64 = 5.;

struct Record {
    frame: Frame,
    position_m: DVec3,
    air_relative_velocity_m_s: DVec3,
    light: LightSample,
}

impl Record {
    fn append(records: &mut Vec<Self>, frame: Frame) {
        let earth = frame.system.state(BodyId::Earth);
        let fixed = SurfaceFrame::Earth.rotation(frame.system.seconds());
        // Rewinding truncates both the flight and its light integral.
        let light = LightModel::BASELINE
            .sample(&frame.sample, records.last().map(|r| &r.light))
            .expect("valid, time-ordered entry frames");
        records.push(Self {
            position_m: fixed * (frame.particle.position_m - earth.position_m),
            air_relative_velocity_m_s: fixed * frame.sample.air_relative_velocity_m_s,
            frame,
            light,
        });
    }
}

struct Live {
    flight: Entry,
    // Index into records and the full state at that exact frame.
    checkpoints: Vec<(usize, Entry)>,
}

pub struct Timeline {
    pub model: ThermalModel,
    records: Vec<Record>,
    live: Option<Live>,
    previous_s: f64,
    tick_s: f64,
    current_s: f64,
}

impl Timeline {
    pub fn new(live: bool, model: ThermalModel) -> Self {
        let flight = Entry::new(Atmosphere::Exponential, model);
        let mut records = Vec::new();
        let live = if live {
            Record::append(&mut records, flight.frame());
            Some(Live {
                checkpoints: vec![(0, flight.clone())],
                flight,
            })
        } else {
            for frame in flight.frames() {
                Record::append(&mut records, frame);
            }
            None
        };
        Self {
            model,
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

    /// Accepted sample times, including the fractional terminal step.
    pub fn sample_times(&self) -> impl DoubleEndedIterator<Item = f64> + '_ {
        self.records.iter().map(|r| r.frame.sample.elapsed_s)
    }

    /// Accepted segments intersecting [start_s, end_s], indexed from entry.
    /// Keep both original endpoints so display subdivisions stay anchored
    /// to the integration grid as the playhead moves within a step.
    pub fn segments(
        &self,
        start_s: f64,
        end_s: f64,
    ) -> impl Iterator<Item = (usize, DisplayPoint, DisplayPoint)> + '_ {
        let first = self
            .records
            .partition_point(|r| r.frame.sample.elapsed_s <= start_s)
            .saturating_sub(1);
        let accepted = |r: &Record| Self::interpolate(r, r, 0., r.frame.sample.elapsed_s);
        self.records[first..]
            .windows(2)
            .take_while(move |pair| pair[0].frame.sample.elapsed_s < end_s)
            .enumerate()
            .map(move |(i, pair)| (first + i, accepted(&pair[0]), accepted(&pair[1])))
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

    /// First contact of the finite remnant with the co-rotating, zero-height
    /// sea at the equatorial entry site. Keep the center crossing and all
    /// accepted atmospheric samples intact for the headless comparisons.
    pub fn impact(&self) -> Option<DisplayPoint> {
        if self.records.last()?.frame.sample.event != Some(Event::SphereCrossing) {
            return None;
        }
        let clearance = |r: &Record| r.frame.sample.height_m - r.frame.sample.radius_m;
        // Both entry presets descend monotonically. Solve on the same
        // piecewise linear height and radius curves that the camera sees.
        let i = self.records.partition_point(|r| clearance(r) > 0.);
        let (a, b) = (&self.records[i - 1], &self.records[i]);
        let f = clearance(a) / (clearance(a) - clearance(b));
        let start = a.frame.sample.elapsed_s;
        Some(Self::interpolate(
            a,
            b,
            f,
            start + f * (b.frame.sample.elapsed_s - start),
        ))
    }

    pub fn splash(&self, seconds: f64) -> Option<(DisplayPoint, f64)> {
        let contact = self.impact()?;
        let age = seconds - contact.elapsed_s;
        (0.0..SPLASH_S).contains(&age).then_some((contact, age))
    }

    fn end_s(&self) -> f64 {
        self.impact()
            .map_or(self.last_s(), |p| p.elapsed_s + SPLASH_S)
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
                Record::append(&mut self.records, frame);
            }
        }
        self.current_s = seconds.min(self.end_s());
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
        let seconds = self.time(fraction);
        let (a, b, f) = self.bracket(seconds);
        let mut system = a.frame.system.interpolate(&b.frame.system, f);
        // The planet clock continues while the flight telemetry stays at
        // the final accepted sample. Always start from the same epoch on seek.
        if seconds > self.last_s() {
            system.advance(seconds - self.last_s());
        }
        system
    }

    pub fn point(&self, seconds: f64) -> DisplayPoint {
        let seconds = seconds.clamp(0., self.last_s());
        let (a, b, f) = self.bracket(seconds);
        Self::interpolate(a, b, f, seconds)
    }

    fn interpolate(a: &Record, b: &Record, f: f64, seconds: f64) -> DisplayPoint {
        let (s, t) = (a.frame.sample, b.frame.sample);
        let mix = |x: f64, y: f64| x + f * (y - x);
        let (left, right) = (a.light, b.light);
        let optical_proxy_w = mix(left.optical_proxy_w, right.optical_proxy_w);
        DisplayPoint {
            position_m: a.position_m + (b.position_m - a.position_m) * f,
            air_relative_velocity_m_s: a
                .air_relative_velocity_m_s
                .lerp(b.air_relative_velocity_m_s, f),
            density_kg_m3: mix(s.density_kg_m3, t.density_kg_m3),
            elapsed_s: seconds,
            height_m: mix(s.height_m, t.height_m),
            pressure_pa: mix(s.dynamic_pressure_pa, t.dynamic_pressure_pa),
            surface_temperature_k: mix(s.temperature_k, t.temperature_k),
            core_temperature_k: mix(s.core_temperature_k, t.core_temperature_k),
            mass_kg: mix(s.mass_kg, t.mass_kg),
            mass_loss_rate_kg_s: mix(s.mass_loss_rate_kg_s, t.mass_loss_rate_kg_s),
            radius_m: mix(s.radius_m, t.radius_m),
            flux_w_m2: mix(s.heat_flux_w_m2, t.heat_flux_w_m2),
            light: LightSample {
                elapsed_s: seconds,
                drag_power_w: mix(left.drag_power_w, right.drag_power_w),
                ejecta_power_w: mix(left.ejecta_power_w, right.ejecta_power_w),
                loss_proxy_w: mix(left.loss_proxy_w, right.loss_proxy_w),
                efficiency: mix(left.efficiency, right.efficiency),
                optical_proxy_w,
                // Integrate the partial trapezoid without looking ahead to a future peak.
                optical_energy_j: left.optical_energy_j
                    + 0.5 * (left.optical_proxy_w + optical_proxy_w) * (seconds - s.elapsed_s),
                peak: left.peak,
            },
            event: s.event,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::{DynamicsPlugin, RATES, SimulationClock};
    use apsinaut_physics::meteor_entry::{STEP_S, trajectory};
    use bevy::prelude::{App, Fixed, FixedUpdate, Time};

    #[test]
    fn recording_matches_every_telemetry_row_and_refined_endpoint() {
        let replay = Timeline::new(false, ThermalModel::Ablation);
        let mut max_error = 0_f64;
        let mut count = 0;
        let mut light = None;
        for (i, s) in trajectory(Atmosphere::Exponential).enumerate() {
            count += 1;
            let p = replay.point(s.elapsed_s);
            // At sample times there is no interpolation or conversion of SI values.
            assert_eq!(s, replay.records[i].frame.sample);
            assert_eq!(p.pressure_pa, s.dynamic_pressure_pa);
            assert_eq!(p.density_kg_m3, s.density_kg_m3);
            // Rotate back at this frame's epoch. 1e-9 m/s covers two
            // f64 matrix products at up to 20 km/s, including the last step.
            let fixed = SurfaceFrame::Earth.rotation(replay.records[i].frame.system.seconds());
            let velocity = fixed.transpose() * p.air_relative_velocity_m_s;
            assert!(velocity.distance(s.air_relative_velocity_m_s) < 1e-9);
            assert_eq!(p.height_m, s.height_m);
            assert_eq!(p.mass_kg, s.mass_kg);
            assert_eq!(p.mass_loss_rate_kg_s, s.mass_loss_rate_kg_s);
            assert_eq!(p.surface_temperature_k, s.temperature_k);
            assert_eq!(p.core_temperature_k, s.core_temperature_k);
            assert_eq!(p.event, s.event);
            assert_eq!(p.radius_m, s.radius_m);
            assert_eq!(p.flux_w_m2, s.heat_flux_w_m2);
            light = Some(LightModel::BASELINE.sample(&s, light.as_ref()).unwrap());
            assert_eq!(Some(p.light), light);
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
        let (a, b) = (replay.point(before), replay.point(last));
        let velocity = (a.air_relative_velocity_m_s + b.air_relative_velocity_m_s) / 2.;
        // The binary midpoint has exact weight 1/2. Allow f64 arithmetic
        // roundoff at 140 m/s and near sea-level density.
        assert!(mid.air_relative_velocity_m_s.distance(velocity) < 1e-12);
        assert!((mid.density_kg_m3 - (a.density_kg_m3 + b.density_kg_m3) / 2.).abs() < 1e-14);
    }

    #[test]
    fn fractional_seek_integrates_only_the_visible_part_of_the_interval() {
        let mut live = Timeline::new(true, ThermalModel::Ablation);
        live.seek(9.);
        let peak = live.point(9.).light.peak;
        let left = live.point(peak.elapsed_s - STEP_S).light;
        let mid = peak.elapsed_s - STEP_S / 2.;
        live.seek(mid);
        let p = live.point(mid).light;
        // The next accepted frame brackets the playhead but its peak
        // must not survive a rewind. All times here are exact binary fractions.
        assert_eq!(p.peak, left.peak);
        assert_eq!(p.peak.elapsed_s, left.elapsed_s);
        let expected_power = (left.optical_proxy_w + peak.optical_proxy_w) / 2.;
        let expected_energy =
            left.optical_energy_j + (left.optical_proxy_w + expected_power) * STEP_S / 4.;
        // Allow 1e-12 relative rounding for equivalent forms of the midpoint.
        assert!((p.optical_proxy_w / expected_power - 1.).abs() < 1e-12);
        assert!((p.optical_energy_j / expected_energy - 1.).abs() < 1e-12);
        live.seek(peak.elapsed_s);
        assert_eq!(live.point(peak.elapsed_s).light.peak, peak);
    }

    #[test]
    fn fixed_clock_live_rates_pause_and_rewind_reproduce_recording() {
        for model in [ThermalModel::Ablation, ThermalModel::TwoTemperature] {
            check_live_rates(model);
        }
    }

    fn check_live_rates(model: ThermalModel) {
        let reference = Timeline::new(false, model);
        let mut app = App::new();
        let mut fixed = Time::<Fixed>::from_hz(64.);
        fixed.advance_by(fixed.timestep());
        app.insert_resource(fixed).add_plugins(DynamicsPlugin);
        // The target at 9.375 s is exactly 600 ticks at 1×.
        for (index, rate) in RATES.into_iter().enumerate() {
            let mut clock = SimulationClock::at(crate::earth::BODY.start_utc, false).unwrap();
            clock.start_entry(true, model);
            clock.change_rate(index as isize);
            app.insert_resource(clock);
            for _ in 0..600_u32.div_ceil(rate) {
                app.world_mut().run_schedule(FixedUpdate);
            }
            let mut clock = app.world_mut().resource_mut::<SimulationClock>();
            if rate > 600 {
                // The first tick overshoots the target. Seek from its displayed fraction.
                clock.retime(600. / f64::from(rate), 0., false);
            }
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
            check(&clock, reference.end_s());
            clock.retime(1., -100., false);
            check(&clock, 0.);
        }
    }

    #[test]
    fn water_contact_precedes_center_crossing_and_survives_live_rewind() {
        for model in [ThermalModel::Ablation, ThermalModel::TwoTemperature] {
            let reference = Timeline::new(false, model);
            let hit = reference.impact().unwrap();
            let t = hit.elapsed_s;
            // The fractional crossing lies in the final accepted interval.
            assert!(t < reference.last_s() && reference.last_s() - t < STEP_S);
            // 1 µm covers chord curvature and Earth-radius subtraction over
            // the sub-meter final interval. Time interpolation costs < 1 nm.
            let surface = hit.position_m.normalize() * crate::earth::RADIUS_M;
            assert!((hit.position_m.distance(surface) - hit.radius_m).abs() < 1e-6);
            assert!((reference.point(t).height_m - hit.radius_m).abs() < 1e-9);
            assert!(hit.air_relative_velocity_m_s.dot(surface) < 0.);
            assert_eq!(reference.splash(t), Some((hit, 0.)));
            assert!(reference.splash(t - 1e-6).is_none());
            assert!(reference.splash(reference.end_s()).is_none());
            let mut live = Timeline::new(true, model);
            for _ in 0..2 {
                live.seek(t + 0.5);
                assert_eq!(live.splash(live.time(1.)), Some((hit, 0.5)));
                // Two f64 epoch roundings near 8.3e8 s.
                assert!((live.system(1.).seconds() - 827_506_800. - t - 0.5).abs() < 3e-7);
                live.seek(t - 1.);
                assert!(live.impact().is_none());
            }
        }
    }

    #[test]
    fn overshooting_tick_stops_at_the_same_endpoint_and_interpolates_in_history() {
        let mut replay = Timeline::new(false, ThermalModel::Ablation);
        let mut live = Timeline::new(true, ThermalModel::Ablation);
        for timeline in [&mut replay, &mut live] {
            // One 3600× tick spans the entire flight. The next tick holds
            // the final frame so overstep interpolation cannot loop it.
            assert!(!timeline.advance(3600. / 64.));
            let peak = timeline.capture_times()[1];
            let fraction = peak / (3600. / 64.);
            assert_eq!(timeline.time(0.5), 28.125); // Half a tick is exactly representable.
            assert_eq!(timeline.time(0.8), timeline.end_s());
            let (a, _, _) = timeline.bracket(peak);
            assert_eq!(timeline.system(fraction), a.frame.system);
            assert!(timeline.advance(3600. / 64.));
            assert_eq!(timeline.time(0.), timeline.end_s());
        }
        assert_eq!(replay.system(0.), live.system(0.));
        for seconds in [5., 6.65625, 9., 9.375] {
            assert_eq!(replay.point(seconds), live.point(seconds));
        }
        assert_eq!(replay.point(replay.last_s()), live.point(live.last_s()));
    }
}
