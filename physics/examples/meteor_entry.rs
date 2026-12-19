//! Stream the synthetic entry trajectory as CSV. Pass --vacuum to disable drag.
use apsinaut_physics::meteor_entry::{Atmosphere, Event, Sample, trajectory};
use std::io::{self, Write};
use std::process::ExitCode;

fn main() -> io::Result<ExitCode> {
    let mut args = std::env::args().skip(1);
    let atmosphere = match (args.next().as_deref(), args.next()) {
        (None, None) => Atmosphere::Exponential,
        (Some("--vacuum"), None) => Atmosphere::Vacuum,
        _ => {
            eprintln!("Usage: meteor_entry [--vacuum]");
            return Ok(ExitCode::FAILURE);
        }
    };

    let mut out = io::BufWriter::new(io::stdout().lock());
    writeln!(
        out,
        "elapsed_s,height_m,earth_relative_speed_m_s,airspeed_m_s,density_kg_m3,dynamic_pressure_pa,drag_acceleration_m_s2,mass_kg,event"
    )?;
    let mut peak: Option<Sample> = None;
    for sample in trajectory(atmosphere) {
        if peak.is_none_or(|p| sample.dynamic_pressure_pa > p.dynamic_pressure_pa) {
            peak = Some(sample);
        }
        let event = match sample.event {
            None => "",
            Some(Event::SphereCrossing) => "sphere_crossing",
            Some(Event::OutwardCrossing) => "outward_crossing",
            Some(Event::Timeout) => "timeout",
        };
        writeln!(
            out,
            "{},{},{},{},{},{},{},{},{event}",
            sample.elapsed_s,
            sample.height_m,
            sample.earth_relative_speed_m_s,
            sample.airspeed_m_s,
            sample.density_kg_m3,
            sample.dynamic_pressure_pa,
            sample.drag_acceleration_m_s2,
            sample.mass_kg
        )?;
        if sample.event.is_some() {
            out.flush()?;
            let peak = peak.unwrap();
            eprintln!(
                "Peak dynamic pressure: {} Pa at {} s, height {} m",
                peak.dynamic_pressure_pa, peak.elapsed_s, peak.height_m
            );
            eprintln!("Outcome: {event} at {} s", sample.elapsed_s);
        }
    }
    Ok(ExitCode::SUCCESS)
}
