//! Synthetic single-body energy budget. See doc/METEOR_REALISM_PLAN.md for
//! the moving boundary, the low-speed law and the limits of the comparison.
use super::{Flow, MASS_KG, RADIUS_M};
use std::f64::consts::PI;

const HEAT_TRANSFER: f64 = 0.1;
/// Constant specific heat shared by both layers and the uniform controls.
pub const SPECIFIC_HEAT_J_KG_K: f64 = 1_000.;
/// Synthetic graybody emissivity shared by cooling and visible surface emission.
pub const EMISSIVITY: f64 = 0.9;
const STEFAN_BOLTZMANN_W_M2_K4: f64 = 5.670_374_419e-8;
const BACKGROUND_K: f64 = 220.;
const ABLATION_K: f64 = 2_000.;
const ABLATION_ENERGY_J_KG: f64 = 8_000_000.;
pub(super) const MIN_MASS_KG: f64 = 0.001;

/// Synthetic depth of the layer heated directly by the flow, in meters.
pub const SHELL_DEPTH_M: f64 = 0.002;
/// Synthetic conductivity across the shell in W/(m K).
pub const CONDUCTIVITY_W_M_K: f64 = 2.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThermalModel {
    /// Phase 1 control. No heat exchange or mass loss.
    Disabled,
    /// Absorb heat and radiate at fixed mass, with no temperature cap.
    HeatingOnly,
    /// Spend surplus heat at 2,000 K on removing material at constant density.
    Ablation,
    /// Ablate a receding hot shell, conduct heat into a well-mixed core
    /// and exchange heat with ambient air at low speed.
    TwoTemperature,
}

#[derive(Clone, Copy)]
pub(super) struct Sphere {
    pub mass_kg: f64,
    pub temperature_k: f64,
    pub core_temperature_k: f64,
    model: ThermalModel,
    depth_m: f64,
    conductivity_w_m_k: f64,
}

pub(super) struct Heat {
    pub flux_w_m2: f64,
    pub absorbed_w: f64,
    pub air_exchange_w: f64,
    /// Total external power before ablation, excluding internal transfer.
    pub net_w: f64,
}

impl Sphere {
    pub fn initial(model: ThermalModel) -> Self {
        Self {
            mass_kg: MASS_KG,
            temperature_k: 250.,
            core_temperature_k: 250.,
            model,
            depth_m: SHELL_DEPTH_M,
            conductivity_w_m_k: CONDUCTIVITY_W_M_K,
        }
    }

    pub fn radius_m(self) -> f64 {
        // At fixed density the volume ratio is the mass ratio.
        RADIUS_M * (self.mass_kg / MASS_KG).cbrt()
    }

    pub fn area_m2(self) -> f64 {
        PI * self.radius_m().powi(2)
    }

    fn core_radius_m(self) -> f64 {
        if self.model == ThermalModel::TwoTemperature {
            (self.radius_m() - self.depth_m).max(0.)
        } else {
            0.
        }
    }

    pub fn core_mass_kg(self) -> f64 {
        MASS_KG * (self.core_radius_m() / RADIUS_M).powi(3)
    }

    fn conductance_w_k(self) -> f64 {
        let r = self.core_radius_m();
        // Taper with the remaining volume for a core smaller than one
        // shell depth, keeping G / C_core finite through disappearance.
        self.conductivity_w_m_k * 4. * PI * r.powi(2) / self.depth_m * (r / self.depth_m).min(1.)
    }

    pub fn conduction_w(self) -> f64 {
        self.conductance_w_k() * (self.temperature_k - self.core_temperature_k)
    }

    pub fn core_rate_k_s(self) -> f64 {
        let core = self.core_mass_kg();
        if core > 0. {
            // Material crossing the interface leaves at the core temperature,
            // so only conduction changes the temperature of what remains.
            self.conduction_w() / (core * SPECIFIC_HEAT_J_KG_K)
        } else {
            0.
        }
    }

    pub fn heat(self, flow: &Flow) -> Heat {
        if self.model == ThermalModel::Disabled {
            return Heat {
                flux_w_m2: 0.,
                absorbed_w: 0.,
                air_exchange_w: 0.,
                net_w: 0.,
            };
        }
        let speed = flow.velocity_m_s.length();
        let mut flux_w_m2 = 0.5 * HEAT_TRANSFER * flow.density_kg_m3 * speed.powi(3);
        let disk = self.area_m2();
        let mut air_exchange_w = 0.;
        if self.model == ThermalModel::TwoTemperature {
            // Synthetic smoothstep between Newton cooling and kinetic heating.
            let t = ((speed - 350.) / (1200. - 350.)).clamp(0., 1.);
            let fast = t * t * (3. - 2. * t);
            let density_ratio = flow.density_kg_m3 / 1.225;
            let ambient_k = BACKGROUND_K + 68. * density_ratio.min(1.);
            let h_w_m2_k = 200. * (density_ratio * (1. + speed / 100.)).sqrt();
            air_exchange_w = (1. - fast) * 4. * disk * h_w_m2_k * (ambient_k - self.temperature_k);
            flux_w_m2 *= fast;
        }
        let absorbed_w = flux_w_m2 * disk;
        let radiated_w = EMISSIVITY
            * STEFAN_BOLTZMANN_W_M2_K4
            * (4. * disk)
            * (self.temperature_k.powi(4) - BACKGROUND_K.powi(4));
        Heat {
            flux_w_m2,
            absorbed_w,
            air_exchange_w,
            net_w: absorbed_w - radiated_w + air_exchange_w,
        }
    }

    pub fn mass_loss_kg_s(self, net_w: f64) -> f64 {
        if !matches!(
            self.model,
            ThermalModel::Ablation | ThermalModel::TwoTemperature
        ) || self.temperature_k < ABLATION_K
        {
            return 0.;
        }
        // dm_core / dm is the ratio of the two moving surface areas.
        let fraction = (self.core_radius_m() / self.radius_m()).powi(2);
        let warming = SPECIFIC_HEAT_J_KG_K * (ABLATION_K - self.core_temperature_k);
        (net_w - self.conduction_w()).max(0.) / (ABLATION_ENERGY_J_KG + fraction * warming)
    }

    // Apply the integrated external energy and core temperature increment
    // once from the accepted state, including partial warmup in an RK stage.
    pub fn with_energy(mut self, net_j: f64, core_delta_k: f64) -> Self {
        if self.model == ThermalModel::Disabled {
            return self;
        }
        let core = self.core_mass_kg();
        let capacity_j_k = (self.mass_kg - core) * SPECIFIC_HEAT_J_KG_K;
        self.core_temperature_k += core_delta_k;
        // First charge the original core for its temperature change. The
        // recession solve below then transfers mass at that updated temperature.
        let shell_j = net_j - core * SPECIFIC_HEAT_J_KG_K * core_delta_k;
        let warmup_j = capacity_j_k * (ABLATION_K - self.temperature_k);
        if self.model != ThermalModel::HeatingOnly && shell_j >= warmup_j {
            self.temperature_k = ABLATION_K;
            self.mass_kg = self.remaining_mass(shell_j - warmup_j, core);
        } else {
            self.temperature_k += shell_j / capacity_j_k;
        }
        if self.core_mass_kg() == 0. {
            self.core_temperature_k = self.temperature_k;
        }
        self
    }

    fn remaining_mass(self, surplus_j: f64, core_kg: f64) -> f64 {
        // Removing hot shell mass already subtracts its sensible energy
        // c T_ablation dm. Pay latent heat plus the cost of bringing newly
        // exposed core material up to the cap. Solve the finite recession
        // balance by Newton iteration, bounded even for trial stages.
        let warming = SPECIFIC_HEAT_J_KG_K * (ABLATION_K - self.core_temperature_k);
        let mut next = self;
        next.mass_kg = (self.mass_kg - surplus_j / ABLATION_ENERGY_J_KG).max(MIN_MASS_KG);
        if core_kg == 0. {
            return next.mass_kg;
        }
        // The slope magnitude is at least the latent heat and varies
        // by at most c * T_ablation (25%) over the physical range.
        for _ in 0..8 {
            let spent = (self.mass_kg - next.mass_kg) * ABLATION_ENERGY_J_KG
                + (core_kg - next.core_mass_kg()) * warming;
            let fraction = (next.core_radius_m() / next.radius_m()).powi(2);
            let correction = (spent - surplus_j) / (ABLATION_ENERGY_J_KG + fraction * warming);
            next.mass_kg = (next.mass_kg + correction).clamp(MIN_MASS_KG, self.mass_kg);
            if correction.abs() <= 4. * f64::EPSILON * self.mass_kg {
                break;
            }
        }
        next.mass_kg
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meteor_entry::{Atmosphere, Flight, STEP_S};
    use glam::DVec3;

    fn energy(s: Sphere) -> f64 {
        let core = s.core_mass_kg();
        SPECIFIC_HEAT_J_KG_K * (core * s.core_temperature_k + (s.mass_kg - core) * s.temperature_k)
    }

    #[test]
    fn isolated_conduction_conserves_energy_and_relaxes_exponentially() {
        let mut flight = Flight::initial(ThermalModel::TwoTemperature);
        flight.sphere.temperature_k = 1800.;
        let start = flight.sphere;
        let core = start.core_mass_kg();
        let tau = SPECIFIC_HEAT_J_KG_K
            / (start.conductance_w_k() * (1. / core + 1. / (start.mass_kg - core)));
        let steps = (tau / STEP_S).ceil();
        for _ in 0..steps as usize {
            flight = flight.rk4(tau / steps, |_, _, _| (DVec3::ZERO, 0.));
        }
        let end = flight.sphere;
        let drift = (energy(end) / energy(start) - 1.).abs();
        let expected = (start.temperature_k - start.core_temperature_k) / std::f64::consts::E;
        let error = ((end.temperature_k - end.core_temperature_k) / expected - 1.).abs();
        eprintln!(
            "conduction: tau {tau} s, relative drift {drift:e}, relative gap error {error:e}"
        );
        assert_eq!(start.mass_kg, end.mass_kg);
        assert!(end.core_temperature_k > start.core_temperature_k);
        // Phase 8 budgets for accumulated roundoff and RK integration over one e-fold.
        assert!(drift < 1e-10 && error < 1e-3);

        flight.sphere.conductivity_w_m_k = 0.;
        let isolated = flight.rk4(tau, |_, _, _| (DVec3::ZERO, 0.)).sphere;
        assert_eq!(isolated.temperature_k, end.temperature_k);
        assert_eq!(isolated.core_temperature_k, end.core_temperature_k);
    }

    #[test]
    fn recession_pays_for_cold_material_and_hot_ejecta_even_as_core_disappears() {
        let mut s = Sphere::initial(ThermalModel::TwoTemperature);
        s.temperature_k = ABLATION_K;
        // Move the boundary across the center above the numerical mass cutoff.
        for (depth, target) in [(SHELL_DEPTH_M, 0.4), (0.01, 0.009)] {
            s.depth_m = depth;
            s.mass_kg = MASS_KG * (1.2_f64 * target / RADIUS_M).powi(3);
            let mut expected = s;
            expected.mass_kg = MASS_KG * (target / RADIUS_M).powi(3);
            expected.core_temperature_k += 1.;
            let lost = s.mass_kg - expected.mass_kg;
            let ejecta = lost * (ABLATION_ENERGY_J_KG + SPECIFIC_HEAT_J_KG_K * ABLATION_K);
            let input = energy(expected) - energy(s) + ejecta;
            let end = s.with_energy(input, 1.);
            assert!(end.core_mass_kg() < s.core_mass_kg());
            // 1e-12 covers the finite recession solve, cube roots and energy subtraction.
            assert!((end.mass_kg / expected.mass_kg - 1.).abs() < 1e-12);
            assert!(((energy(end) + ejecta) / (energy(s) + input) - 1.).abs() < 1e-12);
            if depth > target {
                assert_eq!(end.core_mass_kg(), 0.);
                assert_eq!(end.core_rate_k_s(), 0.);
                assert_eq!(end.core_temperature_k, end.temperature_k);
            }
            let cool = end.with_energy(-end.mass_kg * 100., 0.);
            assert!(cool.temperature_k < ABLATION_K);
            assert_eq!(cool.mass_kg, end.mass_kg);
            assert_eq!(cool.mass_loss_kg_s(input), 0.);
        }
    }

    #[test]
    fn air_exchange_reverses_at_ambient_and_blends_out_at_speed() {
        let mut s = Sphere::initial(ThermalModel::TwoTemperature);
        let heat = |s: Sphere, speed| {
            s.heat(&Flow {
                velocity_m_s: DVec3::X * speed,
                density_kg_m3: 1.225,
            })
        };
        assert!(heat(s, 0.).air_exchange_w > 0.);
        s.temperature_k = 288.;
        assert_eq!(heat(s, 0.).air_exchange_w, 0.);
        s.temperature_k = 800.;
        assert_eq!(s.heat(&Flow::default()).air_exchange_w, 0.);
        assert!(heat(s, 350.).air_exchange_w < 0.);
        assert_eq!(heat(s, 350.).absorbed_w, 0.);
        assert_eq!(heat(s, 1200.).air_exchange_w, 0.);
        // At the exact midpoint both laws have half weight. Allow 1e-12 for area and flux rounding.
        let mid = heat(s, 775.);
        assert!((mid.flux_w_m2 / (0.025 * 1.225 * 775_f64.powi(3)) - 1.).abs() < 1e-12);
        let cooling = 0.5 * PI * 200. * 8.75_f64.sqrt() * (288. - 800.);
        assert!((mid.air_exchange_w / cooling - 1.).abs() < 1e-12);
    }

    #[test]
    fn shell_sensitivity_at_fixed_flow_and_in_flight() {
        // Compare the metre sphere at nominal PWK1 altitude/speed for
        // 0.5 s, then run the actual trajectory from entry for each pair.
        let air = Atmosphere::Exponential;
        let flow = Flow {
            density_kg_m3: air.density_kg_m3(78_800.),
            velocity_m_s: DVec3::X * 11_700.,
        };
        for (mm, k) in [(1., 2.), (2., 2.), (4., 2.), (2., 1.), (2., 4.)] {
            let mut flight = Flight::initial(ThermalModel::TwoTemperature);
            flight.sphere.depth_m = mm * 0.001;
            flight.sphere.conductivity_w_m_k = k;
            let mut bench = flight.clone();
            for _ in 0..64 {
                bench = bench.rk4(STEP_S, |_, _, s| (DVec3::ZERO, s.heat(&flow).net_w));
            }
            let mut onset = None;
            let mut event = None;
            while event.is_none() {
                event = flight.advance(air, STEP_S);
                if flight.sphere.temperature_k == ABLATION_K {
                    onset.get_or_insert(flight.elapsed_s);
                }
            }
            assert_eq!(event, Some(crate::meteor_entry::Event::SphereCrossing));
            let s = flight.sphere;
            eprintln!(
                "{mm} mm, k={k}, G={} W/K, fixed 0.5 s {} K, onset {} s, final {} K / {} K, {} kg at {} s",
                bench.sphere.conductance_w_k(),
                bench.sphere.temperature_k,
                onset.unwrap(),
                s.temperature_k,
                s.core_temperature_k,
                s.mass_kg,
                flight.elapsed_s
            );
            assert!(bench.sphere.temperature_k > bench.sphere.core_temperature_k);
            assert!(s.temperature_k < ABLATION_K && s.core_temperature_k > 250.);
        }
    }
}
