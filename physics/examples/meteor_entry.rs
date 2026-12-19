//! Stream the synthetic entry trajectory as CSV. The default includes heating and ablation.
use apsinaut_physics::meteor_entry::{
    Atmosphere, Event, LightModel, Sample, ThermalModel, trajectory_with_thermal,
};
use std::io::{self, Write};
use std::process::ExitCode;

fn main() -> io::Result<ExitCode> {
    let mut atmosphere = Atmosphere::Exponential;
    let mut model = ThermalModel::Ablation;
    let mut light_model = None;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--vacuum" if matches!(atmosphere, Atmosphere::Exponential) => {
                atmosphere = Atmosphere::Vacuum
            }
            "--two-temperature" if model == ThermalModel::Ablation => {
                model = ThermalModel::TwoTemperature
            }
            "--no-thermal" if model == ThermalModel::Ablation => model = ThermalModel::Disabled,
            "--heating-only" if model == ThermalModel::Ablation => {
                model = ThermalModel::HeatingOnly
            }
            "--light-curve" if light_model.is_none() => light_model = Some(LightModel::BASELINE),
            "--light-curve=speed" if light_model.is_none() => {
                light_model = Some(LightModel::SpeedDependent)
            }
            _ => {
                eprintln!(
                    "Usage: meteor_entry [--vacuum] [--no-thermal | --heating-only | --two-temperature] [--light-curve[=speed]]"
                );
                return Ok(ExitCode::FAILURE);
            }
        }
    }

    let mut out = io::BufWriter::new(io::stdout().lock());
    write!(
        out,
        "elapsed_s,height_m,earth_relative_speed_m_s,airspeed_m_s,density_kg_m3,dynamic_pressure_pa,drag_acceleration_m_s2,mass_kg,heat_flux_w_m2,absorbed_power_w,temperature_k,radius_m,mass_loss_rate_kg_s,event"
    )?;
    if light_model.is_some() {
        write!(
            out,
            ",drag_power_w,ejecta_power_w,loss_proxy_w,efficiency,optical_proxy_w,optical_energy_j,peak_elapsed_s,peak_height_m"
        )?;
    }
    if model == ThermalModel::TwoTemperature {
        write!(
            out,
            ",core_temperature_k,shell_mass_kg,core_mass_kg,shell_energy_j,core_energy_j,conduction_w,air_exchange_w"
        )?;
    }
    writeln!(out)?;
    let mut light = None;
    let mut peak: Option<Sample> = None;
    let mut hottest: Option<Sample> = None;
    for sample in trajectory_with_thermal(atmosphere, model) {
        if hottest.is_none_or(|p| sample.temperature_k > p.temperature_k) {
            hottest = Some(sample);
        }
        if peak.is_none_or(|p| sample.dynamic_pressure_pa > p.dynamic_pressure_pa) {
            peak = Some(sample);
        }
        let event = match sample.event {
            None => "",
            Some(Event::SphereCrossing) => "sphere_crossing",
            Some(Event::OutwardCrossing) => "outward_crossing",
            Some(Event::MinimumMass) => "minimum_mass",
            Some(Event::Timeout) => "timeout",
        };
        write!(
            out,
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{event}",
            sample.elapsed_s,
            sample.height_m,
            sample.earth_relative_speed_m_s,
            sample.airspeed_m_s,
            sample.density_kg_m3,
            sample.dynamic_pressure_pa,
            sample.drag_acceleration_m_s2,
            sample.mass_kg,
            sample.heat_flux_w_m2,
            sample.absorbed_power_w,
            sample.temperature_k,
            sample.radius_m,
            sample.mass_loss_rate_kg_s
        )?;
        if let Some(model) = light_model {
            let p = model
                .sample(&sample, light.as_ref())
                .map_err(io::Error::other)?;
            write!(
                out,
                ",{},{},{},{},{},{},{},{}",
                p.drag_power_w,
                p.ejecta_power_w,
                p.loss_proxy_w,
                p.efficiency,
                p.optical_proxy_w,
                p.optical_energy_j,
                p.peak.elapsed_s,
                p.peak.height_m,
            )?;
            light = Some(p);
        }
        if model == ThermalModel::TwoTemperature {
            write!(
                out,
                ",{},{},{},{},{},{},{}",
                sample.core_temperature_k,
                sample.shell_mass_kg,
                sample.core_mass_kg,
                sample.shell_energy_j,
                sample.core_energy_j,
                sample.conduction_w,
                sample.air_exchange_w
            )?;
        }
        writeln!(out)?;
        if sample.event.is_some() {
            out.flush()?;
            let peak = peak.unwrap();
            eprintln!(
                "Peak dynamic pressure: {} Pa at {} s, height {} m",
                peak.dynamic_pressure_pa, peak.elapsed_s, peak.height_m
            );
            let hottest = hottest.unwrap();
            eprintln!(
                "Peak temperature: {} K at {} s, height {} m",
                hottest.temperature_k, hottest.elapsed_s, hottest.height_m
            );
            if let Some(p) = light {
                eprintln!(
                    "Peak optical proxy: {} W at {} s, height {} m. Integrated optical energy: {} J",
                    p.peak.optical_proxy_w, p.peak.elapsed_s, p.peak.height_m, p.optical_energy_j
                );
            }
            eprintln!(
                "Outcome: {event} at {} s, mass {} kg",
                sample.elapsed_s, sample.mass_kg
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}
