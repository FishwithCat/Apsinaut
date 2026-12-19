//! Stream the synthetic entry trajectory as CSV. The default includes heating and ablation.
use apsinaut_physics::meteor_entry::{
    Atmosphere, Event, Sample, ThermalModel, trajectory_with_thermal,
};
use std::io::{self, Write};
use std::process::ExitCode;

fn main() -> io::Result<ExitCode> {
    let mut atmosphere = Atmosphere::Exponential;
    let mut model = ThermalModel::Ablation;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--vacuum" if matches!(atmosphere, Atmosphere::Exponential) => {
                atmosphere = Atmosphere::Vacuum
            }
            "--no-thermal" if model == ThermalModel::Ablation => model = ThermalModel::Disabled,
            "--heating-only" if model == ThermalModel::Ablation => {
                model = ThermalModel::HeatingOnly
            }
            _ => {
                eprintln!("Usage: meteor_entry [--vacuum] [--no-thermal | --heating-only]");
                return Ok(ExitCode::FAILURE);
            }
        }
    }

    let mut out = io::BufWriter::new(io::stdout().lock());
    writeln!(
        out,
        "elapsed_s,height_m,earth_relative_speed_m_s,airspeed_m_s,density_kg_m3,dynamic_pressure_pa,drag_acceleration_m_s2,mass_kg,heat_flux_w_m2,absorbed_power_w,temperature_k,radius_m,mass_loss_rate_kg_s,event"
    )?;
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
        writeln!(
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
            eprintln!(
                "Outcome: {event} at {} s, mass {} kg",
                sample.elapsed_s, sample.mass_kg
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}
