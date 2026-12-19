use super::*;
use BodyId::*;
use sofars::consts::DAYSEC;

#[test]
fn epoch_and_orbit_scales_are_si() {
    // TAI−UTC = 32 s at J2000. Allow 1 ns for the two-part JD conversion.
    assert!((ephemeris::tt_days(0.) * DAYSEC - 64.184).abs() < 1e-9);
    for year in [-150., 0., 26., 150.] {
        let system = SolarSystem::at(year * 365.25 * DAYSEC);
        let sun = system.state(Sun);
        let earth = system.state(Earth);
        let moon = system.state(Moon);
        // Envelopes include orbital eccentricity and PLAN94's lower accuracy
        // outside 1900–2100. A unit mixup or missing bulk motion fails these.
        assert!((1.46e11..1.53e11).contains(&earth.position_m.distance(sun.position_m)));
        assert!((29_000.0..31_000.0).contains(&earth.velocity_m_s.distance(sun.velocity_m_s)));
        assert!((3.5e8..4.1e8).contains(&moon.position_m.distance(earth.position_m)));
        assert!((900.0..1_120.0).contains(&moon.velocity_m_s.distance(earth.velocity_m_s)));
    }
}

#[test]
fn field_superposes_and_falls_as_inverse_square() {
    let mut system = SolarSystem::at(0.);
    // Orthogonal offsets isolate each contribution to the probe's field.
    let origin = DVec3::new(5., 8., -10.);
    let radii = DVec3::new(1.5e11, 6_371_000., 1_737_400.);
    for scale in [1., 2.] {
        for (state, axis) in system
            .states
            .iter_mut()
            .zip([DVec3::X, -DVec3::Y, DVec3::Z])
        {
            state.position_m = origin + axis * radii * scale;
        }
        let gravity = system.gravity_at(origin).unwrap();
        let expected = DVec3::new(1.3271244004127942e20, -3.98600435507e14, 4.902800118e12)
            / (radii * scale).powf(2.);
        // 1e-14 m/s² allows a handful of ulps at Earth surface gravity.
        assert!(gravity.distance(expected) < 1e-14);
        assert_eq!(system.gravity_at(system.state(Earth).position_m), None);
    }
}

// Multiply the usual invariants by G so no mass conversion is needed.
fn invariants(system: &SolarSystem) -> (f64, DVec3, DVec3, DVec3) {
    let mut energy = 0.;
    let mut angular = DVec3::ZERO;
    let mut momentum = DVec3::ZERO;
    let mut moment = DVec3::ZERO;
    for (i, s) in system.states.iter().enumerate() {
        energy += 0.5 * GM[i] * s.velocity_m_s.length_squared();
        angular += GM[i] * s.position_m.cross(s.velocity_m_s);
        momentum += GM[i] * s.velocity_m_s;
        moment += GM[i] * s.position_m;
        for (other, gm) in system.states.iter().zip(GM).skip(i + 1) {
            energy -= GM[i] * gm / s.position_m.distance(other.position_m);
        }
    }
    let total = GM.iter().sum::<f64>();
    (energy, angular, momentum / total, moment / total)
}

#[test]
fn mutual_gravity_keeps_barycenter_and_orbit_invariants() {
    let mut system = SolarSystem::at(0.);
    let (e0, l0, _, _) = invariants(&system);
    let sun = system.state(Sun);
    for _ in 0..30 {
        system.advance(DAYSEC);
        let (energy, angular, drift, center) = invariants(&system);
        // Relative budgets cover Verlet truncation and f64 rounding over
        // 518400 steps. An unreacting primary also fails the drift checks.
        assert!((energy / e0 - 1.).abs() < 1e-10);
        assert!(angular.distance(l0) < 1e-10 * l0.length());
        // A 1e-10 m/s residual velocity would move the center by < 1 mm.
        assert!(drift.length() < 1e-10);
        assert!(center.length() < 0.001);
    }
    // The Sun orbits this system's barycenter at roughly 0.09 m/s.
    assert!(system.state(Sun).position_m.distance(sun.position_m) > 200_000.);
    assert!(system.state(Sun).velocity_m_s.distance(sun.velocity_m_s) > 0.03);
}

#[test]
fn integrated_orbits_follow_ephemerides_over_a_month() {
    let mut system = SolarSystem::at(0.);
    for _ in 0..30 {
        system.advance(DAYSEC);
        let reference = SolarSystem::at(system.seconds());
        let relative = |s: SolarSystem, a, b| s.state(a).position_m - s.state(b).position_m;
        // Allow 500 km heliocentric and 1000 km geocentric for neglected
        // planets, oblateness and errors in the initial lunar velocity.
        let earth_error = relative(system, Earth, Sun).distance(relative(reference, Earth, Sun));
        let moon_error = relative(system, Moon, Earth).distance(relative(reference, Moon, Earth));
        assert!(earth_error < 5e5, "{earth_error} m");
        assert!(moon_error < 1e6, "{moon_error} m");
    }
}

#[test]
fn frame_round_trip_and_near_side() {
    let system = SolarSystem::at(0.);
    let earthward = system.state(Earth).position_m - system.state(Moon).position_m;
    for frame in [SurfaceFrame::Earth, SurfaceFrame::Moon] {
        let r = frame.rotation(system.seconds());
        // 1 µm over the lunar distance allows about ten f64 rounding steps.
        assert!((r.transpose() * (r * earthward)).distance(earthward) < 1e-6);
    }
    // The sub-Earth point stays near the prime meridian despite libration.
    let near = SurfaceFrame::Moon.rotation(system.seconds()) * earthward;
    assert!(near.angle_between(DVec3::Z) < 10_f64.to_radians());
}
