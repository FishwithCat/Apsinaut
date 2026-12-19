//! Ephemerides are used only to initialize a run, never to correct its trajectory.
use super::{GM, State};
use glam::DVec3;
use sofars::{
    consts::{DAU, DAYSEC, DJ00},
    eph::{epv00, moon98, plan94},
    ts::{taitt, utctai},
};

/// TT days from JD 2451545.0. Approximate TDB by TT for the orbital models.
pub(super) fn tt_days(seconds: f64) -> f64 {
    let utc = seconds / DAYSEC;
    utctai(DJ00, utc)
        .and_then(|(a, b)| taitt(a, b))
        .map_or(utc, |(a, b)| (a - DJ00) + b)
}

pub(super) fn barycentric_states(seconds: f64) -> [State; 3] {
    let days = tt_days(seconds);
    let moon = moon98(DJ00, days); // geocentric
    let earth = match epv00(DJ00, days) {
        Some((heliocentric, _)) => heliocentric,
        None => {
            // Outside EPV00's century on either side of J2000, PLAN94
            // supplies the Earth–Moon barycenter instead of Earth's center.
            let (emb, _) = plan94(DJ00, days, 3).expect("valid planet number");
            let share = GM[2] / (GM[1] + GM[2]);
            std::array::from_fn(|i| std::array::from_fn(|j| emb[i][j] - share * moon[i][j]))
        }
    };
    // Subtract the same center and bulk velocity from all three bodies.
    let recenter = |index: usize, scale: f64| {
        let earth = DVec3::from(earth[index]) * scale;
        let moon = earth + DVec3::from(moon[index]) * scale;
        let center = (GM[1] * earth + GM[2] * moon) / GM.iter().sum::<f64>();
        [-center, earth - center, moon - center]
    };
    let positions = recenter(0, DAU);
    let velocities = recenter(1, DAU / DAYSEC);
    std::array::from_fn(|i| State {
        position_m: positions[i],
        velocity_m_s: velocities[i],
    })
}
