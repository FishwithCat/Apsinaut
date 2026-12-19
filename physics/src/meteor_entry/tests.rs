use super::*;

#[test]
fn initial_state_round_trips_to_equator_and_eastward_descent() {
    let flight = Flight::initial();
    let earth = flight.system.state(BodyId::Earth);
    let rotation = SurfaceFrame::Earth.rotation(EPOCH_S);
    let offset = rotation * (flight.particle.position_m - earth.position_m);
    let velocity = rotation * (flight.particle.velocity_m_s - earth.velocity_m_s);
    let height_error = (flight.height_m() - ENTRY_HEIGHT_M).abs();
    let speed_error = (velocity.length() - 20_000.).abs();
    eprintln!("initial errors: {height_error:e} m, {speed_error:e} m/s");
    // Allow 1 mm and 1 µm/s for cancellation against Earth's barycentric state.
    assert!(height_error < 1e-3);
    assert!(offset.distance(DVec3::Z * 6_491_000.) < 1e-3);
    assert!(speed_error < 1e-6);
    assert!(velocity.distance((DVec3::X - DVec3::Z).normalize() * 20_000.) < 1e-6);
}

#[test]
fn co_rotating_point_and_zero_airspeed() {
    let mut flight = Flight::initial();
    // Estimate the same equatorial point's velocity independently using
    // a wider stencil. Allow 1 mm/s for differencing the rotation matrices.
    let position =
        |dt| SurfaceFrame::Earth.rotation(EPOCH_S + dt).transpose() * (DVec3::Z * 6_491_000.);
    flight.particle.velocity_m_s =
        flight.system.state(BodyId::Earth).velocity_m_s + (position(2.) - position(-2.)) / 4.;
    let sample = flight.sample(Atmosphere::Exponential, None);
    eprintln!("co-rotating residual: {:e} m/s", sample.airspeed_m_s);
    assert!(sample.airspeed_m_s < 1e-3);

    let still = Flow {
        velocity_m_s: DVec3::ZERO,
        density_kg_m3: 1.225,
    };
    assert_eq!(still.force_n(), DVec3::ZERO);
}

#[test]
fn drag_opposes_flow_and_scales_with_speed_squared() {
    let mut flow = Flow {
        velocity_m_s: DVec3::new(-80., 30., 20.),
        density_kg_m3: 1.225,
    };
    let force = flow.force_n();
    assert!(force.dot(flow.velocity_m_s) < 0.);
    flow.velocity_m_s *= 2.;
    let error = (flow.force_n().length() / (4. * force.length()) - 1.).abs();
    eprintln!("quadratic scaling relative error: {error:e}");
    // Allow roundoff in the norms and force products.
    assert!(error < 1e-12);
}

#[test]
fn rk4_matches_uniform_air_without_gravity() {
    let mut flight = Flight::initial();
    let v0 = 1_000.;
    flight.particle = State {
        position_m: DVec3::ZERO,
        velocity_m_s: DVec3::X * v0,
    };
    let density = 1.225;
    let rate = density * CD * AREA_M2 * v0 / (2. * MASS_KG);
    let duration = 1. / rate;
    let steps = (duration / STEP_S).ceil() as usize;
    for _ in 0..steps {
        flight = flight.rk4(duration / steps as f64, |_, state| {
            let flow = Flow {
                velocity_m_s: state.velocity_m_s,
                density_kg_m3: density,
            };
            flow.force_n() / MASS_KG
        });
    }
    let expected = v0 / (1. + rate * duration);
    let error = (flight.particle.velocity_m_s.length() / expected - 1.).abs();
    eprintln!("half-speed relative error: {error:e}");
    // One ppm allows RK4 truncation over a full halving time while exposing
    // a wrong force scale or a velocity held fixed across stages.
    assert!(error < 1e-6);
}

#[test]
fn outward_crossing_is_refined_and_ends_the_run() {
    let mut flight = Flight::initial();
    let earth = flight.system.state(BodyId::Earth);
    let up = (flight.particle.position_m - earth.position_m).normalize();
    flight.particle.position_m -= up * 3.;
    flight.particle.velocity_m_s = earth.velocity_m_s + up * 1_000.;
    let mut run = samples(flight, Atmosphere::Vacuum, STEP_S);
    assert_eq!(run.next().unwrap().event, None);
    let last = run.next().unwrap();
    assert_eq!(last.event, Some(Event::OutwardCrossing));
    assert!((0. ..STEP_S).contains(&last.elapsed_s));
    // A 1 mm margin covers the crossing bracket and barycentric rounding.
    assert!((last.height_m - ENTRY_HEIGHT_M).abs() < 1e-3);
    assert!(run.next().is_none());
}

#[test]
fn timeout_clips_the_last_step() {
    let mut flight = Flight::initial();
    flight.elapsed_s = TIMEOUT_S - STEP_S / 2.;
    flight.system.advance(flight.elapsed_s);
    let earth = flight.system.state(BodyId::Earth);
    flight.particle.position_m = earth.position_m + DVec3::X * (EARTH_RADIUS_M + 1_000.);
    flight.particle.velocity_m_s = earth.velocity_m_s;
    let mut run = samples(flight, Atmosphere::Vacuum, STEP_S);
    assert_eq!(run.next().unwrap().event, None);
    let last = run.next().unwrap();
    assert_eq!(last.event, Some(Event::Timeout));
    assert_eq!(last.elapsed_s, TIMEOUT_S); // Binary fractions are exact.
    assert!(run.next().is_none());
}

fn run_to_sphere(atmosphere: Atmosphere, step_s: f64) -> Vec<Sample> {
    let run: Vec<_> = samples(Flight::initial(), atmosphere, step_s).collect();
    let (last, earlier) = run.split_last().unwrap();
    assert_eq!(last.event, Some(Event::SphereCrossing));
    // 1 mm covers the 10 ns bracket and barycentric cancellation.
    assert!(last.height_m.abs() < 1e-3);
    for (i, sample) in earlier.iter().enumerate() {
        assert_eq!(sample.event, None);
        assert_eq!(sample.elapsed_s, i as f64 * step_s); // exact dyadic steps
        assert!(sample.height_m > 0.);
    }
    assert!(run.iter().all(|s| s.mass_kg == MASS_KG));
    if matches!(atmosphere, Atmosphere::Vacuum) {
        assert!(run.iter().all(|s| s.drag_acceleration_m_s2 == 0.
            && s.dynamic_pressure_pa == 0.
            && s.density_kg_m3 == 0.));
        // Two-body energy predicts the vacuum speed. Allow 0.1 mm/s
        // for solar and lunar tides during the roughly nine-second fall.
        let potential_drop = crate::GM[BodyId::Earth as usize]
            * (1. / EARTH_RADIUS_M - 1. / (EARTH_RADIUS_M + ENTRY_HEIGHT_M));
        let expected = (20_000_f64.powi(2) + 2. * potential_drop).sqrt();
        assert!((last.earth_relative_speed_m_s - expected).abs() < 1e-4);
    }
    run
}

#[test]
fn step_convergence() {
    for atmosphere in [Atmosphere::Vacuum, Atmosphere::Exponential] {
        let coarse = run_to_sphere(atmosphere, STEP_S);
        let fine = run_to_sphere(atmosphere, STEP_S / 2.);
        let peak = |run: &[Sample]| run.iter().map(|s| s.dynamic_pressure_pa).fold(0., f64::max);
        let mut max_height_diff: f64 = 0.;
        let mut max_speed_diff: f64 = 0.;
        // Compare only shared grid times. The two refined endpoints need
        // not be simultaneous, so compare their times separately below.
        for (a, b) in coarse.iter().zip(fine.iter().step_by(2)) {
            if a.event.is_some() || b.event.is_some() {
                break;
            }
            assert_eq!(a.elapsed_s, b.elapsed_s); // exact dyadic steps
            max_height_diff = max_height_diff.max((a.height_m - b.height_m).abs());
            max_speed_diff =
                max_speed_diff.max((a.earth_relative_speed_m_s - b.earth_relative_speed_m_s).abs());
        }
        let t1 = coarse.last().unwrap().elapsed_s;
        let t2 = fine.last().unwrap().elapsed_s;
        let (q1, q2) = (peak(&coarse), peak(&fine));
        eprintln!(
            "{atmosphere:?}: max differences {max_height_diff:e} m, {max_speed_diff:e} m/s; crossings {t1} and {t2} s (delta {:e} s); peaks {q1} and {q2} Pa",
            (t1 - t2).abs()
        );
        // Resolve the event to about one coarse step and the nonzero
        // pressure peak to three significant figures.
        assert!((t1 - t2).abs() < 0.01);
        if matches!(atmosphere, Atmosphere::Exponential) {
            let error = (q1 / q2 - 1.).abs();
            eprintln!("peak relative difference: {error:e}");
            assert!(error < 1e-3);
        }
    }
}
