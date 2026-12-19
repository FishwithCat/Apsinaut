//! Display distances measured downstream from the trailing pole in meters.
//! The deposited energy, parcel lifetime and flight telemetry stay unchanged.
use super::{AtmosphericSample, FlightHistory, WakeConfig};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Profile {
    pub length_m: f64,
    pub gain: f64,
    pub grain_gain: f64,
}

// Short drag glow, then a longer plume fed by ablation. All powers are wake-only.
fn extent_m(config: WakeConfig, power_w: f64, loss_kg_s: f64, speed_m_s: f64) -> f64 {
    let glow = config.glow_m * power_w / (power_w + config.glow_power_w);
    let plume =
        config.plume_m * ((power_w / config.plume_power_w) * (loss_kg_s / config.loss_kg_s)).sqrt();
    (glow + plume) * (speed_m_s / config.speed_m_s)
}

impl Profile {
    pub fn sample(entry: &impl FlightHistory, head: AtmosphericSample, config: WakeConfig) -> Self {
        // Reconstruct from simulated time, including after a seek. Average
        // log distance over 0.5 s so ignition first grows through the close
        // view. Respond to changes in brightness faster (the last 125 ms).
        let mut log_length = 0.;
        let mut power = 0.;
        let mut loss = 0.;
        for i in 0..64 {
            let p = entry.sample(head.elapsed_s - (f64::from(i) + 0.5) / 128.);
            log_length += extent_m(
                config,
                p.wake_power_w,
                p.mass_loss_rate_kg_s,
                p.air_relative_velocity_m_s.length(),
            )
            .ln_1p();
            if i < 16 {
                power += p.wake_power_w;
                loss += p.mass_loss_rate_kg_s;
            }
        }
        let speed = head.air_relative_velocity_m_s.length();
        // Stay inside the available parcel history even under deceleration.
        let length_m = (log_length / 64.)
            .exp_m1()
            .min(config.max_length_m)
            .min(speed * config.lifetime_s * 0.75);
        // Clear the last trace of the plume in dark flight.
        let visibility = ramp(speed, 350., 1_200.)
            * ramp(
                head.wake_power_w,
                config.visibility_w[0],
                config.visibility_w[1],
            );
        let length_m = length_m * visibility;
        // Fade out a very short wake before its rings collapse into a disk.
        let visibility = visibility * ramp(length_m, 0.05, 0.3);
        let gain = (power / 16. / head.wake_power_w.max(1.)).min(1.);
        let grain_gain = (loss / 16. / head.mass_loss_rate_kg_s.max(1e-6)).min(1.);
        Self {
            length_m: if visibility > 0. { length_m } else { 0. },
            gain: gain * visibility,
            grain_gain,
        }
    }
}

fn ramp(x: f64, start: f64, end: f64) -> f64 {
    let t = ((x - start) / (end - start)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// Radius and intensity multipliers for the same normalized distance
/// in both levels of detail. Carry intermittent wisps past the solid core.
pub(super) fn tip(x: f64, time_s: f64, layer_end: f64) -> (f64, f64) {
    // Align gaps across the three shells even though they end at different distances.
    let radius = 1. - ramp(x, 0.32, layer_end);
    let fade = 1. - ramp(x, 0.46, layer_end);
    let phase = 35. * x - 6. * time_s;
    let gaps = ramp(phase.sin() + 0.42 * (1.7 * phase + 1.).sin(), -0.4, 0.86);
    let breakup = ramp(x, 0.42, 0.68) * gaps;
    (radius * (1. - 0.6 * breakup), fade * (1. - breakup))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{meteor::effects::WAKE, simulation::entry::Timeline};
    use apsinaut_physics::meteor_entry::{STEP_S, ThermalModel};

    #[test]
    fn brighter_faster_and_more_ablative_entries_extend_the_wake() {
        let baseline = extent_m(WAKE, 100e6, 10., 12_000.);
        assert!(extent_m(WAKE, 200e6, 10., 12_000.) > baseline);
        assert!(extent_m(WAKE, 100e6, 20., 12_000.) > baseline);
        assert!(extent_m(WAKE, 100e6, 10., 18_000.) > baseline);
        assert!(extent_m(WAKE, 100e6, 0., 12_000.) < baseline);
        assert_eq!(extent_m(WAKE, 0., 10., 12_000.), 0.);
    }

    #[test]
    fn wake_grows_through_ignition_and_contracts_before_dark_flight() {
        for model in [ThermalModel::Ablation, ThermalModel::TwoTemperature] {
            let entry = Timeline::new(false, model);
            let onset = entry
                .sample_times()
                .find(|&t| entry.point(t).mass_loss_rate_kg_s > 0.)
                .unwrap();
            let length = |t| Profile::sample(&entry, entry.sample(t), WAKE).length_m;
            assert_eq!(length(0.), 0.);
            // Over two physics steps (about one 60 Hz frame) the tip should
            // advance less than one initial body diameter, even at ignition.
            let before = length(onset - STEP_S);
            let after = length(onset + STEP_S);
            assert!(before > 0. && after > before && after - before < 1.);
            let growing = length(onset + 0.4);
            let peak = length(6.6875);
            assert!(growing > after && growing < peak);
            // The wide shot should show a long plume at peak and the close
            // tracking view should contain the whole remnant by 9 s.
            assert!((100.0..=200.).contains(&peak));
            assert!((0.0..9.).contains(&length(9.)));
            assert_eq!(length(12.), 0.);
        }
    }

    #[test]
    fn the_tip_has_dark_gaps_and_fades_to_a_point() {
        let time = 6.65625;
        assert_eq!(tip(0.3, time, 1.), (1., 1.));
        let mut gap = false;
        let mut wisp = false;
        for i in 68..100 {
            let (radius, gain) = tip(f64::from(i) / 100., time, 1.);
            // Past 68% of the length even intact wisps are under half width.
            assert!((0.0..0.5).contains(&radius));
            gap |= gain == 0.;
            wisp |= gap && gain > 0.;
        }
        assert!(wisp);
        assert_eq!(tip(1., time, 1.), (0., 0.));
    }
}
