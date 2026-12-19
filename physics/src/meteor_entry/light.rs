//! Relative light curves derived only from accepted telemetry. Neither power
//! term is a new sink in the equations of motion or the thermal budget.
use super::Sample;

const SCALE: f64 = 0.01;

/// Synthetic, dimensionless efficiencies for comparing curve shapes.
/// Neither model assumes a passband or predicts observed brightness.
#[derive(Clone, Copy, Debug)]
pub enum LightModel {
    /// A fraction in [0, 1]. Reserve unity for normalization tests.
    Constant(f64),
    /// Approach 1% at high speed, falling to half that at 10 km/s.
    SpeedDependent,
}

/// Earliest sampled optical maximum so far, relative to entry and the Earth sphere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightPeak {
    pub elapsed_s: f64,
    pub height_m: f64,
    pub optical_proxy_w: f64,
}

/// Power in the co-rotating air frame and its integral since the first sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightSample {
    pub elapsed_s: f64,
    pub drag_power_w: f64,
    /// Kinetic energy leaving with the ejecta may be radiated downstream.
    pub ejecta_power_w: f64,
    pub loss_proxy_w: f64,
    pub efficiency: f64,
    pub optical_proxy_w: f64,
    pub optical_energy_j: f64,
    pub peak: LightPeak,
}

impl LightModel {
    /// Shared by the default light-curve export and playback.
    pub const BASELINE: Self = Self::Constant(SCALE);

    /// Pass the preceding result from the same curve, or None at entry.
    /// Only airspeed, drag and mass loss contribute, excluding gravity and
    /// Earth's translation. Integrate linear power over actual sample times.
    pub fn sample(
        self,
        sample: &Sample,
        previous: Option<&LightSample>,
    ) -> Result<LightSample, &'static str> {
        let v = sample.airspeed_m_s;
        let a = sample.drag_acceleration_m_s2;
        let m = sample.mass_kg;
        let mu = sample.mass_loss_rate_kg_s;
        let elapsed_s = sample.elapsed_s;
        if !sample.height_m.is_finite()
            || [elapsed_s, v, a, m, mu]
                .iter()
                .any(|x| !x.is_finite() || *x < 0.)
        {
            return Err("Invalid light curve telemetry");
        }
        let efficiency = match self {
            Self::Constant(tau) => tau,
            Self::SpeedDependent => SCALE * (v / v.hypot(10_000.)).powi(2),
        };
        if !(0.0..=1.0).contains(&efficiency) {
            return Err("Expected a finite efficiency in [0, 1]");
        }
        let drag_power_w = m * a * v;
        let ejecta_power_w = 0.5 * mu * v * v;
        let loss_proxy_w = drag_power_w + ejecta_power_w;
        if !loss_proxy_w.is_finite() {
            return Err("Kinetic power overflow");
        }
        let optical_proxy_w = efficiency * loss_proxy_w;
        let mut peak = LightPeak {
            elapsed_s,
            height_m: sample.height_m,
            optical_proxy_w,
        };
        let mut optical_energy_j = 0.;
        if let Some(prev) = previous {
            let dt = elapsed_s - prev.elapsed_s;
            if !dt.is_finite() || dt <= 0. {
                return Err("Light curve times must increase");
            }
            if !prev.peak.elapsed_s.is_finite()
                || !prev.peak.height_m.is_finite()
                || !prev.peak.optical_proxy_w.is_finite()
            {
                return Err("Invalid previous optical peak");
            }
            optical_energy_j =
                prev.optical_energy_j + 0.5 * (prev.optical_proxy_w + optical_proxy_w) * dt;
            if !optical_energy_j.is_finite() {
                return Err("Optical energy overflow");
            }
            if prev.peak.optical_proxy_w >= optical_proxy_w {
                peak = prev.peak;
            }
        }
        Ok(LightSample {
            elapsed_s,
            drag_power_w,
            ejecta_power_w,
            loss_proxy_w,
            efficiency,
            optical_proxy_w,
            optical_energy_j,
            peak,
        })
    }
}
