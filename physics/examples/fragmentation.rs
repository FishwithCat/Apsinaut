//! A single strength-triggered split, independent of the baseline playback.
use apsinaut_physics::meteor_entry::{Frame, fragmentation};

fn main() -> Result<(), &'static str> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [flag, value] = args.as_slice() else {
        return Err("Usage: fragmentation --strength-pa <Pa>");
    };
    if flag != "--strength-pa" {
        return Err("Expected --strength-pa");
    }
    let strength = value.parse().map_err(|_| "Expected a strength in Pa")?;
    let Some((parent, children)) = fragmentation(strength)? else {
        eprintln!("No split at strength {strength} Pa");
        return Ok(());
    };
    println!(
        "body,elapsed_s,height_m,dynamic_pressure_pa,mass_kg,radius_m,earth_relative_speed_m_s,event"
    );
    let row = |body: &str, frame: Frame| {
        let s = frame.sample;
        let event = s.event.map(|e| format!("{e:?}")).unwrap_or_default();
        println!(
            "{body},{},{},{},{},{},{},{event}",
            s.elapsed_s,
            s.height_m,
            s.dynamic_pressure_pa,
            s.mass_kg,
            s.radius_m,
            s.earth_relative_speed_m_s
        );
    };
    row("parent", parent);
    for (name, child) in ["large", "small"].into_iter().zip(children) {
        for frame in child.frames() {
            row(name, frame);
        }
    }
    Ok(())
}
