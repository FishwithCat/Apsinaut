//! Adapter from the meteor solver's accepted records to the shared renderer.
use crate::{
    atmospheric_effects::{
        AtmosphericSample, EffectConfig, FlightHistory, ShockConfig, WakeConfig,
    },
    simulation::entry::{DisplayPoint, Timeline},
};

pub const WAKE_FRACTION: f64 = 0.25;

pub const SHOCK: ShockConfig = ShockConfig {
    gap_r: 0.10,
    thickness_r: 0.32,
};

// Power thresholds refer to the wake's share of the 1 m entry light curve.
pub const WAKE: WakeConfig = WakeConfig {
    grains: true,
    lifetime_s: 0.016,
    glow_m: 6.,
    glow_power_w: 50e6 * WAKE_FRACTION,
    plume_m: 195.,
    plume_power_w: 1.6e9 * WAKE_FRACTION,
    loss_kg_s: 650.,
    speed_m_s: 17_000.,
    max_length_m: 200.,
    visibility_w: [0.1e6 * WAKE_FRACTION, 1e6 * WAKE_FRACTION],
    lod_r: [120., 300.],
};

pub const METEOR: EffectConfig = EffectConfig {
    shock: Some(SHOCK),
    wake: Some(WAKE),
    gain: 1.,
};

impl From<DisplayPoint> for AtmosphericSample {
    fn from(p: DisplayPoint) -> Self {
        Self {
            elapsed_s: p.elapsed_s,
            position_m: p.position_m,
            air_relative_velocity_m_s: p.air_relative_velocity_m_s,
            density_kg_m3: p.density_kg_m3,
            radius_m: p.radius_m,
            head_power_w: (1. - WAKE_FRACTION) * p.light.optical_proxy_w,
            wake_power_w: WAKE_FRACTION * p.light.optical_proxy_w,
            loss_proxy_w: p.light.loss_proxy_w,
            ejecta_power_w: p.light.ejecta_power_w,
            mass_loss_rate_kg_s: p.mass_loss_rate_kg_s,
        }
    }
}

impl FlightHistory for Timeline {
    fn sample(&self, seconds: f64) -> AtmosphericSample {
        self.point(seconds).into()
    }

    fn segments(
        &self,
        start_s: f64,
        end_s: f64,
    ) -> impl Iterator<Item = (usize, AtmosphericSample, AtmosphericSample)> + '_ {
        self.segments(start_s, end_s)
            .map(|(i, a, b)| (i, a.into(), b.into()))
    }
}
