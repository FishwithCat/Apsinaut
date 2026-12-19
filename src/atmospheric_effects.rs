//! Display-only, flow-aligned effects for bodies in the active planet's atmosphere.
//! Producers supply accepted trajectory segments, independent of the render clock.
mod material;
mod shock;
mod wake;

use bevy::{math::DVec3, prelude::*};
pub use material::{AtmosphericEffectsPlugin, DrawAtmosphericEffects};
pub use shock::{Shock, ShockConfig};
pub use wake::{WakeConfig, WakeLight};

/// One source in the active body's rotating frame, origin at the planet center.
/// +Y north, +Z at (0°, 0°), +X at (90° E, 0°). Time is relative to this
/// source's trajectory epoch. All powers are nonnegative, before exposure.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AtmosphericSample {
    pub elapsed_s: f64,
    pub position_m: DVec3,
    pub air_relative_velocity_m_s: DVec3,
    pub density_kg_m3: f64,
    /// Positive reference radius for the flow-aligned envelope.
    pub radius_m: f64,
    pub head_power_w: f64,
    pub wake_power_w: f64,
    /// Ejected material's share of the loss sets the vapor color and sparks.
    /// Set both to zero for gas alone.
    pub loss_proxy_w: f64,
    pub ejecta_power_w: f64,
    pub mass_loss_rate_kg_s: f64,
}

pub trait FlightHistory {
    /// Interpolate at simulated time, clamping to the available endpoints.
    fn sample(&self, seconds: f64) -> AtmosphericSample;
    /// Ordered, positive-duration intervals intersecting the requested window.
    /// Keep original endpoints and stable indices across seeks and buffer trims.
    fn segments(
        &self,
        start_s: f64,
        end_s: f64,
    ) -> impl Iterator<Item = (usize, AtmosphericSample, AtmosphericSample)> + '_;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectConfig {
    pub shock: Option<ShockConfig>,
    pub wake: Option<WakeConfig>,
    pub gain: f64,
}

/// Attach to the source entity. Replace before DrawAtmosphericEffects when
/// the playhead, trajectory or configuration changes. No global source registry.
#[derive(Component, Default)]
#[require(Transform, Visibility)]
pub struct AtmosphericEffects {
    head: AtmosphericSample,
    cap: Option<(Shock, Vec3)>,
    wake: Option<wake::WakeFrame>,
    gain: f32,
}

impl AtmosphericEffects {
    pub fn sample(history: &impl FlightHistory, seconds: f64, config: EffectConfig) -> Self {
        let head = history.sample(seconds);
        if head.radius_m <= 0. || config.gain <= 0. {
            return Self::default();
        }
        let cap = config.shock.and_then(|settings| {
            let shock = Shock::new(head, settings);
            let light = head.head_rgb(config.gain) * shock.visibility as f32;
            (light != Vec3::ZERO).then_some((shock, light))
        });
        Self {
            head,
            cap,
            wake: config
                .wake
                .and_then(|settings| wake::WakeFrame::sample(history, head, settings)),
            gain: config.gain as f32,
        }
    }
}

fn vapor_fraction(loss_w: f64, ejecta_w: f64) -> f64 {
    if loss_w > 0. {
        (ejecta_w / loss_w).clamp(0., 1.)
    } else {
        0.
    }
}

fn gas_tint(loss_w: f64, ejecta_w: f64) -> DVec3 {
    DVec3::new(0.48, 0.74, 1.).lerp(DVec3::new(1., 0.46, 0.14), vapor_fraction(loss_w, ejecta_w))
}

impl AtmosphericSample {
    pub fn head_rgb(self, gain: f64) -> Vec3 {
        const GAS_UNIT_W: f64 = 50e6;
        (gas_tint(self.loss_proxy_w, self.ejecta_power_w) * (self.head_power_w * gain / GAS_UNIT_W))
            .as_vec3()
    }

    pub fn relative_head(self, body: &crate::body::Body, eye_m: DVec3) -> Vec4 {
        body.render_position(self.position_m - eye_m)
            .extend((self.radius_m / body.radius_m) as f32)
    }
}
