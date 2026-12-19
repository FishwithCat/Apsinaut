//! Synthetic single-body energy budget. See doc/PLAN.md for sources and limits.
use super::{Flow, MASS_KG, RADIUS_M};
use std::f64::consts::PI;

const HEAT_TRANSFER: f64 = 0.1;
const SPECIFIC_HEAT_J_KG_K: f64 = 1_000.;
/// Synthetic graybody emissivity shared by cooling and visible surface emission.
pub const EMISSIVITY: f64 = 0.9;
const STEFAN_BOLTZMANN_W_M2_K4: f64 = 5.670_374_419e-8;
const BACKGROUND_K: f64 = 220.;
const ABLATION_K: f64 = 2_000.;
const ABLATION_ENERGY_J_KG: f64 = 8_000_000.;
pub(super) const MIN_MASS_KG: f64 = 0.001;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThermalModel {
    /// Phase 1 control. No heat exchange or mass loss.
    Disabled,
    /// Absorb heat and radiate at fixed mass, with no temperature cap.
    HeatingOnly,
    /// Spend surplus heat at 2,000 K on removing material at constant density.
    Ablation,
}

#[derive(Clone, Copy)]
pub(super) struct Sphere {
    pub mass_kg: f64,
    pub temperature_k: f64,
    model: ThermalModel,
}

pub(super) struct Heat {
    pub flux_w_m2: f64,
    pub absorbed_w: f64,
    pub net_w: f64,
}

impl Sphere {
    pub fn initial(model: ThermalModel) -> Self {
        Self {
            mass_kg: MASS_KG,
            temperature_k: 250.,
            model,
        }
    }

    pub fn radius_m(self) -> f64 {
        // At fixed density the volume ratio is the mass ratio.
        RADIUS_M * (self.mass_kg / MASS_KG).cbrt()
    }

    pub fn area_m2(self) -> f64 {
        PI * self.radius_m().powi(2)
    }

    pub fn heat(self, flow: &Flow) -> Heat {
        if self.model == ThermalModel::Disabled {
            return Heat {
                flux_w_m2: 0.,
                absorbed_w: 0.,
                net_w: 0.,
            };
        }
        let flux_w_m2 =
            0.5 * HEAT_TRANSFER * flow.density_kg_m3 * flow.velocity_m_s.length().powi(3);
        let disk = self.area_m2();
        let absorbed_w = flux_w_m2 * disk;
        let radiated_w = EMISSIVITY
            * STEFAN_BOLTZMANN_W_M2_K4
            * (4. * disk)
            * (self.temperature_k.powi(4) - BACKGROUND_K.powi(4));
        Heat {
            flux_w_m2,
            absorbed_w,
            net_w: absorbed_w - radiated_w,
        }
    }

    pub fn mass_loss_kg_s(self, net_w: f64) -> f64 {
        if self.model == ThermalModel::Ablation && self.temperature_k >= ABLATION_K {
            net_w.max(0.) / ABLATION_ENERGY_J_KG
        } else {
            0.
        }
    }

    // Apply the integrated net energy once from the accepted state, including
    // when the onset of ablation falls partway through an RK stage.
    pub fn with_energy(mut self, net_j: f64) -> Self {
        if self.model == ThermalModel::Disabled {
            return self;
        }
        let capacity_j_k = self.mass_kg * SPECIFIC_HEAT_J_KG_K;
        let warmup_j = capacity_j_k * (ABLATION_K - self.temperature_k);
        if self.model == ThermalModel::Ablation && net_j >= warmup_j {
            self.temperature_k = ABLATION_K;
            let loss_kg = (net_j - warmup_j) / ABLATION_ENERGY_J_KG;
            // Guard even trial stages. Flight refines the first hit in time.
            self.mass_kg = (self.mass_kg - loss_kg).max(MIN_MASS_KG);
        } else {
            self.temperature_k += net_j / capacity_j_k;
        }
        self
    }
}
