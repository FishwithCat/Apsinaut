use super::*;

// Allow nonstandard steps and starting states in convergence and event tests.
fn samples(
    mut flight: Flight,
    atmosphere: Atmosphere,
    step_s: f64,
) -> impl Iterator<Item = Sample> {
    std::iter::successors(Some(flight.sample(atmosphere, None)), move |last| {
        if last.event.is_some() {
            return None;
        }
        let event = flight.advance(atmosphere, step_s);
        Some(flight.sample(atmosphere, event))
    })
}

#[test]
fn initial_state_round_trips_to_equator_and_eastward_descent() {
    let flight = Flight::initial(ThermalModel::Disabled);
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
    let mut flight = Flight::initial(ThermalModel::Disabled);
    // Estimate the same equatorial point's velocity independently using
    // a wider stencil. Allow 1 mm/s for differencing the rotation matrices.
    let position =
        |dt| SurfaceFrame::Earth.rotation(EPOCH_S + dt).transpose() * (DVec3::Z * 6_491_000.);
    flight.particle.velocity_m_s =
        flight.system.state(BodyId::Earth).velocity_m_s + (position(2.) - position(-2.)) / 4.;
    let sample = flight.sample(Atmosphere::Exponential, None);
    eprintln!("co-rotating residual: {:e} m/s", sample.airspeed_m_s);
    assert!(sample.airspeed_m_s < 1e-3);
    // Add a known slip in all three J2000 axes. The same 1 mm/s
    // differencing budget applies, including in the vacuum diagnostic.
    let slip = DVec3::new(-600., 250., 75.);
    flight.particle.velocity_m_s += slip;
    for atmosphere in [Atmosphere::Vacuum, Atmosphere::Exponential] {
        let s = flight.sample(atmosphere, None);
        assert!(s.air_relative_velocity_m_s.distance(slip) < 1e-3);
        assert_eq!(s.air_relative_velocity_m_s.length(), s.airspeed_m_s);
    }

    let still = Flow {
        velocity_m_s: DVec3::ZERO,
        density_kg_m3: 1.225,
    };
    assert_eq!(still.force_n(AREA_M2), DVec3::ZERO);
}

#[test]
fn drag_opposes_flow_and_scales_with_speed_squared() {
    let mut flow = Flow {
        velocity_m_s: DVec3::new(-80., 30., 20.),
        density_kg_m3: 1.225,
    };
    let force = flow.force_n(AREA_M2);
    assert!(force.dot(flow.velocity_m_s) < 0.);
    flow.velocity_m_s *= 2.;
    let error = (flow.force_n(AREA_M2).length() / (4. * force.length()) - 1.).abs();
    eprintln!("quadratic scaling relative error: {error:e}");
    // Allow roundoff in the norms and force products.
    assert!(error < 1e-12);
}

#[test]
fn rk4_matches_uniform_air_without_gravity() {
    let mut flight = Flight::initial(ThermalModel::Disabled);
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
        flight = flight.rk4(duration / steps as f64, |_, state, sphere| {
            let flow = Flow {
                velocity_m_s: state.velocity_m_s,
                density_kg_m3: density,
            };
            (flow.force_n(sphere.area_m2()) / sphere.mass_kg, 0.)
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
    let mut flight = Flight::initial(ThermalModel::Disabled);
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
    let mut flight = Flight::initial(ThermalModel::Disabled);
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

fn run_to_sphere(atmosphere: Atmosphere, model: ThermalModel, step_s: f64) -> Vec<Sample> {
    let run: Vec<_> = samples(Flight::initial(model), atmosphere, step_s).collect();
    let (last, earlier) = run.split_last().unwrap();
    assert_eq!(last.event, Some(Event::SphereCrossing));
    // 1 mm covers the 10 ns bracket and barycentric cancellation.
    assert!(last.height_m.abs() < 1e-3);
    for (i, sample) in earlier.iter().enumerate() {
        assert_eq!(sample.event, None);
        assert_eq!(sample.elapsed_s, i as f64 * step_s); // exact dyadic steps
        assert!(sample.height_m > 0.);
    }
    if matches!(model, ThermalModel::Ablation | ThermalModel::TwoTemperature)
        && matches!(atmosphere, Atmosphere::Exponential)
    {
        check_ablation(&run);
    } else {
        assert!(run.iter().all(|s| s.mass_kg == MASS_KG
            && s.radius_m == RADIUS_M
            && s.mass_loss_rate_kg_s == 0.));
    }
    if model == ThermalModel::Disabled {
        assert!(run.iter().all(|s| s.temperature_k == 250.
            && s.heat_flux_w_m2 == 0.
            && s.absorbed_power_w == 0.));
    }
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

fn check_ablation(run: &[Sample]) {
    let last = run.last().unwrap();
    assert!(run.windows(2).all(|p| p[1].mass_kg <= p[0].mass_kg));
    assert!(run.iter().any(|s| s.mass_loss_rate_kg_s > 0.));
    assert!(last.mass_kg < MASS_KG && last.mass_kg > MIN_MASS_KG);
    for s in run {
        assert!(s.temperature_k <= 2_000. && s.mass_loss_rate_kg_s >= 0.);
        // Allow 1e-12 relative roundoff in cube roots, powers and norms.
        let disk = PI * s.radius_m.powi(2);
        let volume = 4. / 3. * disk * s.radius_m;
        assert!((volume * BULK_DENSITY_KG_M3 / s.mass_kg - 1.).abs() < 1e-12);
        let drag = s.dynamic_pressure_pa * CD * disk / s.mass_kg;
        assert!((s.drag_acceleration_m_s2 / drag - 1.).abs() < 1e-12);
        if s.heat_flux_w_m2 == 0. {
            assert_eq!(s.absorbed_power_w, 0.);
        } else {
            check_relative(s.absorbed_power_w, disk * s.heat_flux_w_m2);
        }
        check_relative(s.shell_mass_kg + s.core_mass_kg, s.mass_kg);
    }
}

#[test]
fn step_convergence() {
    check_convergence(Atmosphere::Vacuum, ThermalModel::Disabled);
    check_convergence(Atmosphere::Exponential, ThermalModel::Disabled);
}

#[test]
fn fixed_mass_heating_step_convergence() {
    check_convergence(Atmosphere::Exponential, ThermalModel::HeatingOnly);
}

#[test]
fn ablation_step_convergence() {
    check_convergence(Atmosphere::Exponential, ThermalModel::Ablation);
}

fn check_convergence(atmosphere: Atmosphere, model: ThermalModel) {
    let coarse = run_to_sphere(atmosphere, model, STEP_S);
    let fine = run_to_sphere(atmosphere, model, STEP_S / 2.);
    let peak = |run: &[Sample]| run.iter().map(|s| s.dynamic_pressure_pa).fold(0., f64::max);
    let mut max_height_diff: f64 = 0.;
    let mut max_speed_diff: f64 = 0.;
    let mut max_temp_diff: f64 = 0.;
    let mut max_core_diff: f64 = 0.;
    let mut max_mass_diff: f64 = 0.;
    // Compare only shared grid times. The two refined endpoints need
    // not be simultaneous, so compare their times separately below.
    for (a, b) in coarse.iter().zip(fine.iter().step_by(2)) {
        if a.event.is_some() || b.event.is_some() {
            break;
        }
        assert_eq!(a.elapsed_s, b.elapsed_s); // exact dyadic steps
        max_temp_diff = max_temp_diff.max((a.temperature_k - b.temperature_k).abs());
        max_core_diff = max_core_diff.max((a.core_temperature_k - b.core_temperature_k).abs());
        max_mass_diff = max_mass_diff.max((a.mass_kg - b.mass_kg).abs());
        max_height_diff = max_height_diff.max((a.height_m - b.height_m).abs());
        max_speed_diff =
            max_speed_diff.max((a.earth_relative_speed_m_s - b.earth_relative_speed_m_s).abs());
    }
    let t1 = coarse.last().unwrap().elapsed_s;
    let t2 = fine.last().unwrap().elapsed_s;
    let (q1, q2) = (peak(&coarse), peak(&fine));
    eprintln!(
        "{atmosphere:?} {model:?}: max differences {max_height_diff:e} m, {max_speed_diff:e} m/s; crossings {t1} and {t2} s (delta {:e} s); peaks {q1} and {q2} Pa",
        (t1 - t2).abs()
    );
    if model != ThermalModel::Disabled {
        let peak_k = |run: &[Sample]| run.iter().map(|s| s.temperature_k).fold(0., f64::max);
        let (k1, k2) = (peak_k(&coarse), peak_k(&fine));
        let (m1, m2) = (coarse.last().unwrap().mass_kg, fine.last().unwrap().mass_kg);
        let error = (k1 / k2 - 1.).abs();
        eprintln!(
            "max differences {max_temp_diff:e} K surface, {max_core_diff:e} K core, {max_mass_diff:e} kg; peaks {k1} and {k2} K (relative {error:e}); final masses {m1} and {m2} kg"
        );
        // Require three significant figures for peak temperature and
        // remaining mass. The capped peak alone cannot detect timing drift.
        assert!(k1 > 250. && error < 1e-3);
        assert!(max_temp_diff / k2 < 1e-3);
        assert!(max_core_diff / fine.last().unwrap().core_temperature_k < 1e-3);
        if model == ThermalModel::TwoTemperature {
            // Check onset and cessation timing to within the 0.01 s event budget.
            let active = |run: &[Sample]| {
                let mut times = run.iter().filter(|s| s.mass_loss_rate_kg_s > 0.);
                (
                    times.next().unwrap().elapsed_s,
                    times.next_back().unwrap().elapsed_s,
                )
            };
            let (a, b) = active(&coarse);
            let (c, d) = active(&fine);
            assert!((a - c).abs() < 0.01 && (b - d).abs() < 0.01);
            for s in [&coarse, &fine].map(|run| run.last().unwrap()) {
                eprintln!(
                    "crossing surface {} K, core {} K",
                    s.temperature_k, s.core_temperature_k
                );
            }
        }
        assert!(max_mass_diff / m2 < 1e-3);
        assert!((m1 / m2 - 1.).abs() < 1e-3);
    } else {
        // Phase 1 coarse baselines in doc/PLAN.md. Allow 10 µs and
        // 1 Pa for platform variation, well below the convergence targets.
        let (time, pressure) = match atmosphere {
            Atmosphere::Vacuum => (8.541552447, 0.),
            Atmosphere::Exponential => (14.893608913, 13_148_214.221),
        };
        assert!((t1 - time).abs() < 1e-5);
        assert!((q1 - pressure).abs() < 1.);
    }
    // Resolve the event to about one coarse step and the nonzero
    // pressure peak to three significant figures.
    assert!((t1 - t2).abs() < 0.01);
    if matches!(atmosphere, Atmosphere::Exponential) {
        let error = (q1 / q2 - 1.).abs();
        eprintln!("peak relative difference: {error:e}");
        assert!(error < 1e-3);
    }
}

#[test]
fn heat_flux_uses_the_cube_of_airspeed_and_the_projected_disk() {
    let sphere = Sphere::initial(ThermalModel::HeatingOnly);
    let mut flow = Flow {
        velocity_m_s: DVec3::X * 10_000.,
        density_kg_m3: 0.001,
    };
    // 10% of the kinetic energy flux is 50 MW/m². Allow 1e-12 relative
    // roundoff in density, speed and the area conversion.
    let heat = sphere.heat(&flow);
    assert!((heat.flux_w_m2 / 50e6 - 1.).abs() < 1e-12);
    assert!((heat.absorbed_w / (50e6 * PI / 4.) - 1.).abs() < 1e-12);
    flow.velocity_m_s *= 2.;
    assert!((sphere.heat(&flow).flux_w_m2 / heat.flux_w_m2 - 8.).abs() < 8e-12);
    flow.velocity_m_s = DVec3::ZERO;
    assert_eq!(sphere.heat(&flow).flux_w_m2, 0.);
}

#[test]
fn constant_power_matches_heat_capacity() {
    let mut flight = Flight::initial(ThermalModel::HeatingOnly);
    let power_w = 50_000_000.;
    for _ in 0..128 {
        flight = flight.rk4(STEP_S, |_, _, _| (DVec3::ZERO, power_w));
    }
    let expected_rise = power_w * flight.elapsed_s / (MASS_KG * 1_000.);
    let error = (flight.sphere.temperature_k - 250. - expected_rise).abs();
    eprintln!("constant power temperature error: {error:e} K");
    // Allow accumulated rounding of 128 small increments to a 250 K baseline.
    assert!(error < 1e-10);
}

#[test]
fn radiation_alone_approaches_background_from_both_sides() {
    let vacuum = Flow {
        velocity_m_s: DVec3::X * 20_000.,
        density_kg_m3: 0.,
    };
    for start_k in [150., 500.] {
        let mut sphere = Sphere::initial(ThermalModel::Ablation);
        sphere.temperature_k = start_k;
        // Isolate radiation on its much longer time scale. 1,000 s is
        // below 1% of the near-equilibrium relaxation time (~250,000 s).
        for _ in 0..5_000 {
            let heat = sphere.heat(&vacuum);
            assert_eq!(heat.flux_w_m2, 0.);
            let next = sphere.with_energy(heat.net_w * 1_000., 0.);
            assert!((next.temperature_k - 220.).abs() <= (sphere.temperature_k - 220.).abs());
            assert_eq!(next.mass_kg, MASS_KG);
            sphere = next;
        }
        let residual = (sphere.temperature_k - 220.).abs();
        eprintln!("radiation from {start_k} K: residual {residual:e} K");
        // After about 20 relaxation times a microkelvin allows the
        // finite-time tail but catches incorrect area or radiation sign.
        assert!(residual < 1e-6);
    }
}

#[test]
fn only_surplus_energy_ablates_and_cooling_does_not_restore_mass() {
    let mut sphere = Sphere::initial(ThermalModel::Ablation);
    sphere.mass_kg = 10.;
    sphere.temperature_k = 1_900.;
    // Of 9 MJ, 1 MJ warms 10 kg by 100 K. Exactly 8 MJ removes 1 kg.
    let hot = sphere.with_energy(9_000_000., 0.);
    assert_eq!(hot.temperature_k, 2_000.);
    assert_eq!(hot.mass_kg, 9.);
    assert_eq!(hot.mass_loss_kg_s(4_000_000.), 0.5);
    let cool = hot.with_energy(-900_000., 0.);
    assert_eq!(cool.temperature_k, 1_900.);
    assert_eq!(cool.mass_kg, hot.mass_kg);
    assert_eq!(cool.mass_loss_kg_s(4_000_000.), 0.);
}

#[test]
fn minimum_mass_stops_with_one_refined_sample() {
    for model in [ThermalModel::Ablation, ThermalModel::TwoTemperature] {
        check_minimum_mass(model);
    }
}

fn check_minimum_mass(model: ThermalModel) {
    let mut flight = Flight::initial(model);
    let earth = flight.system.state(BodyId::Earth);
    let up = (flight.particle.position_m - earth.position_m).normalize();
    flight.particle.position_m -= up * 70_000.;
    flight.sphere.mass_kg = MIN_MASS_KG + 1e-6;
    flight.sphere.temperature_k = 2_000.;
    let mut run = samples(flight, Atmosphere::Exponential, STEP_S);
    let initial = run.next().unwrap();
    assert_eq!(initial.event, None);
    let last = run.next().unwrap();
    assert_eq!(last.event, Some(Event::MinimumMass));
    assert!(last.elapsed_s > 0. && last.elapsed_s < STEP_S);
    assert_eq!(last.mass_kg, MIN_MASS_KG);
    assert!(last.drag_acceleration_m_s2.is_finite() && last.radius_m > 0.);
    assert!(run.next().is_none());
}

#[test]
fn breakup_conserves_mass_and_inertial_momentum_then_drag_separates_fragments() {
    let strength = 5e6;
    let (parent, mut children) = fragmentation(strength).unwrap().unwrap();
    let sample = parent.sample;
    assert!(sample.dynamic_pressure_pa >= strength);
    let previous =
        trajectory(Atmosphere::Exponential).take_while(|s| s.elapsed_s < sample.elapsed_s);
    assert!(
        previous
            .into_iter()
            .all(|s| s.dynamic_pressure_pa < strength)
    );
    let [a, b] = children.each_ref().map(Entry::frame);
    for child in [a, b] {
        assert_eq!(child.system, parent.system);
        assert_eq!(child.particle.position_m, parent.particle.position_m);
        assert_eq!(child.sample.temperature_k, sample.temperature_k);
    }
    let momentum = |f: Frame| f.particle.velocity_m_s * f.sample.mass_kg;
    let dm = (a.sample.mass_kg + b.sample.mass_kg - sample.mass_kg).abs();
    let dp = (momentum(a) + momentum(b)).distance(momentum(parent));
    eprintln!(
        "split at {} s, q={} Pa, mass error {dm:e} kg, momentum error {dp:e} kg m/s",
        sample.elapsed_s, sample.dynamic_pressure_pa
    );
    // Roundoff from a division by three, two multiplications and a vector sum.
    assert!(dm < 1e-14 * sample.mass_kg);
    assert!(dp < 1e-14 * momentum(parent).length());
    assert!(a.sample.drag_acceleration_m_s2 < b.sample.drag_acceleration_m_s2);
    let [a, b] = children.each_mut().map(|child| child.step().unwrap());
    assert_ne!(a.particle.velocity_m_s, b.particle.velocity_m_s);
}

#[test]
fn breakup_requires_valid_strength_and_sufficient_pressure() {
    for bad in [0., -1., f64::NAN, f64::INFINITY] {
        assert!(fragmentation(bad).is_err());
    }
    assert!(fragmentation(11e6).unwrap().is_none());
}

// Allow 1e-12 relative roundoff in nonzero algebraic fixtures. Zero terms
// must vanish exactly, even when the other power term is nonzero.
fn check_relative(actual: f64, expected: f64) {
    assert!(
        (actual / expected - 1.).abs() < 1e-12,
        "{actual} vs {expected}"
    );
}

#[test]
fn light_uses_air_relative_drag_and_ejecta_power() {
    let mut s = Flight::initial(ThermalModel::Ablation).sample(Atmosphere::Exponential, None);
    s.mass_kg = 5.;
    s.drag_acceleration_m_s2 = 3.;
    s.airspeed_m_s = 10.;
    let normalized = LightModel::Constant(1.);
    let drag = normalized.sample(&s, None).unwrap();
    check_relative(drag.drag_power_w, 150.);
    assert_eq!(drag.ejecta_power_w, 0.);
    check_relative(drag.optical_proxy_w, 150.);
    s.mass_loss_rate_kg_s = 2.;
    let both = LightModel::BASELINE.sample(&s, None).unwrap();
    check_relative(both.ejecta_power_w, 100.);
    check_relative(both.loss_proxy_w, 250.);
    check_relative(both.optical_proxy_w, 2.5);
    let dark = LightModel::Constant(0.).sample(&s, None).unwrap();
    assert_eq!(dark.optical_proxy_w, 0.);
    s.airspeed_m_s = 0.;
    assert_eq!(normalized.sample(&s, None).unwrap().loss_proxy_w, 0.);
    let speed = |airspeed_m_s| {
        let sample = Sample { airspeed_m_s, ..s };
        LightModel::SpeedDependent
            .sample(&sample, None)
            .unwrap()
            .efficiency
    };
    assert_eq!(speed(0.), 0.);
    check_relative(speed(1.), 0.01 / 100_000_001.);
    check_relative(speed(10_000.), 0.005);
    assert!(speed(20_000.) > speed(10_000.) && speed(20_000.) < 0.01);
}

#[test]
fn light_rejects_invalid_efficiency_telemetry_and_time_order() {
    let s = Flight::initial(ThermalModel::Ablation).sample(Atmosphere::Exponential, None);
    let model = LightModel::BASELINE;
    for bad in [-0.01, 1.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(LightModel::Constant(bad).sample(&s, None).is_err());
    }
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        for invalid in [
            Sample {
                elapsed_s: bad,
                ..s
            },
            Sample { height_m: bad, ..s },
            Sample { mass_kg: bad, ..s },
            Sample {
                airspeed_m_s: bad,
                ..s
            },
            Sample {
                drag_acceleration_m_s2: bad,
                ..s
            },
            Sample {
                mass_loss_rate_kg_s: bad,
                ..s
            },
        ] {
            assert!(model.sample(&invalid, None).is_err());
        }
    }
    let mut first = model.sample(&s, None).unwrap();
    assert!(model.sample(&s, Some(&first)).is_err());
    first.peak.height_m = f64::NAN;
    let next = Sample {
        elapsed_s: STEP_S,
        ..s
    };
    assert!(model.sample(&next, Some(&first)).is_err());
}

#[test]
fn light_integrates_the_shortened_last_interval_and_retains_the_peak() {
    let mut s = Flight::initial(ThermalModel::Disabled).sample(Atmosphere::Exponential, None);
    s.mass_kg = 10.;
    s.drag_acceleration_m_s2 = 2.;
    s.airspeed_m_s = 5.;
    let model = LightModel::BASELINE;
    let first = model.sample(&s, None).unwrap();
    assert_eq!(first.optical_energy_j, 0.);
    s.elapsed_s = STEP_S;
    s.height_m = 0.01;
    s.airspeed_m_s = 15.;
    let peak = model.sample(&s, Some(&first)).unwrap();
    s.elapsed_s += STEP_S / 4.;
    s.height_m = 0.;
    s.airspeed_m_s = 0.;
    s.event = Some(Event::SphereCrossing);
    let last = model.sample(&s, Some(&peak)).unwrap();
    // Linear segments of 1 to 3 W, then 3 to 0 W in a quarter step.
    check_relative(last.optical_energy_j, 2. * STEP_S + 1.5 * STEP_S / 4.);
    assert_eq!(last.peak, peak.peak);
    assert_eq!(last.peak.elapsed_s, STEP_S);
    assert_eq!(last.peak.height_m, 0.01);
}

#[test]
fn light_curve_convergence() {
    for thermal in [ThermalModel::Ablation, ThermalModel::TwoTemperature] {
        check_light_curves(thermal);
    }
}

#[test]
fn two_temperature_step_convergence() {
    check_convergence(Atmosphere::Exponential, ThermalModel::TwoTemperature);
}

fn check_light_curves(thermal: ThermalModel) {
    let coarse = run_to_sphere(Atmosphere::Exponential, thermal, STEP_S);
    let fine = run_to_sphere(Atmosphere::Exponential, thermal, STEP_S / 2.);
    for model in [LightModel::BASELINE, LightModel::SpeedDependent] {
        let curve = |run: &[Sample]| -> Vec<_> {
            run.iter()
                .scan(None, |prev, s| {
                    *prev = Some(model.sample(s, prev.as_ref()).unwrap());
                    *prev
                })
                .collect()
        };
        let (a, b) = (curve(&coarse), curve(&fine));
        let (last, refined) = (a.last().unwrap(), b.last().unwrap());
        let peak_delta = last.peak.optical_proxy_w / refined.peak.optical_proxy_w - 1.;
        let energy_delta = last.optical_energy_j / refined.optical_energy_j - 1.;
        let mut max_power_delta = 0_f64;
        let mut max_energy_delta_j = 0_f64;
        // Compare every common dyadic time. Each integral also includes
        // its own crossing interval in the end-to-end comparison above.
        for (p, q) in a[..a.len() - 1].iter().zip(b.iter().step_by(2)) {
            assert_eq!(p.elapsed_s, q.elapsed_s);
            max_power_delta =
                max_power_delta.max((p.optical_proxy_w / q.optical_proxy_w - 1.).abs());
            max_energy_delta_j =
                max_energy_delta_j.max((p.optical_energy_j - q.optical_energy_j).abs());
        }
        eprintln!(
            "{thermal:?} {model:?} peaks {:?}, {:?}, energies {} and {} J, relative changes {peak_delta:e}, {energy_delta:e}, max common relative power difference {max_power_delta:e}, max common energy difference {max_energy_delta_j:e} J",
            last.peak, refined.peak, last.optical_energy_j, refined.optical_energy_j
        );
        // Phase 4 flags changes over 1%. Scale cumulative deviations by
        // full energy so tiny initial integrals do not dominate the test.
        assert!(max_power_delta < 0.01);
        assert!(max_energy_delta_j < 0.01 * refined.optical_energy_j);
        assert!(peak_delta.abs() < 0.01 && energy_delta.abs() < 0.01);
        assert!((last.peak.elapsed_s - refined.peak.elapsed_s).abs() <= STEP_S);
        if thermal == ThermalModel::Ablation && matches!(model, LightModel::Constant(_)) {
            // One coarse step and 0.1% for the sampled baseline. At 9 s
            // use half the last reported digit of the rounded 2.71 GW.
            assert!((last.peak.elapsed_s - 6.65625).abs() <= STEP_S);
            assert!((last.peak.optical_proxy_w / 0.01 / 215.95e9 - 1.).abs() < 1e-3);
            let nine = a[(9. / STEP_S) as usize];
            assert!((nine.loss_proxy_w - 2.71e9).abs() < 0.005e9);
            check_relative(nine.optical_proxy_w, 0.01 * nine.loss_proxy_w);
        }
    }
}
