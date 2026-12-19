mod atmospheric_effects;
mod body;
mod capture;
mod celestial;
mod earth;
mod landing;
mod lighting;
mod meteor;
mod moon;
mod simulation;
mod star;
mod sun;
mod terrain;
mod view;

use apsinaut_physics::meteor_entry::ThermalModel;
use bevy::{app::ScheduleRunnerPlugin, prelude::*, window::ExitCondition, winit::WinitPlugin};

fn main() -> AppExit {
    let mut args: Vec<_> = std::env::args().filter(|arg| arg != "--offline").collect();
    let body = match body::select(&mut args) {
        Ok(body) => body,
        Err(e) => {
            eprintln!("{e}");
            return AppExit::error();
        }
    };
    if let Some(mode) = args.get(1)
        && matches!(mode.as_str(), "--terrain-size" | "--prepare-terrain")
    {
        if body.name != earth::BODY.name {
            eprintln!("{mode} requires Earth's streaming terrain");
            return AppExit::error();
        }
        let (coords, remainder) = args[2..].as_chunks::<2>();
        if coords.is_empty() || !remainder.is_empty() {
            eprintln!("Expected one or more longitude latitude pairs in degrees");
            return AppExit::error();
        }
        let points = coords
            .iter()
            .map(|pair| landing::Destination::parse(pair).map(|d| d.view(0.).subpoint_m(&body)))
            .collect::<Result<Vec<_>, _>>();
        match points
            .map_err(String::from)
            .and_then(|sites| earth::dem::prepare(&sites, mode == "--prepare-terrain"))
        {
            Ok(()) => return AppExit::Success,
            Err(e) => {
                eprintln!("{e}");
                return AppExit::error();
            }
        }
    }
    let mut capture = args
        .iter()
        .find_map(|arg| capture::Capture::from_arg(arg, &body));
    if let Some(mode) = capture
        && !mode.supports(&body)
    {
        eprintln!("This capture uses an Earth-specific camera path or daylight sequence");
        return AppExit::error();
    }
    let mut landing = None;
    if let Some(i) = args.iter().position(|v| {
        matches!(
            v.as_str(),
            "--land" | "--capture-landing" | "--capture-landing-video"
        )
    }) {
        if body.is_star() {
            eprintln!("{} has no solid landing surface", body.name);
            return AppExit::error();
        }
        let site = match landing::Destination::parse(&args[i + 1..]) {
            Ok(site) => site,
            Err(e) => {
                eprintln!("{e}");
                return AppExit::error();
            }
        };
        match args[i].as_str() {
            "--land" => landing = Some(site),
            "--capture-landing" => capture = Some(capture::Capture::Landing(site)),
            _ => capture = Some(capture::Capture::LandingVideo(site)),
        }
    }
    let utc = args.iter().position(|v| v == "--utc");
    let meteor_mode = args
        .iter()
        .map(String::as_str)
        .find(|v| matches!(*v, "--meteor" | "--meteor-live" | "--capture-meteor"));
    let meteor = meteor_mode.is_some();
    let two_temperature = args.iter().any(|v| v == "--two-temperature");
    if two_temperature && !meteor {
        eprintln!("--two-temperature requires --meteor, --meteor-live or --capture-meteor");
        return AppExit::error();
    }
    let modes = args.iter().filter(|v| {
        v.starts_with("--capture-") || matches!(v.as_str(), "--meteor" | "--meteor-live")
    });
    if meteor
        && (body.id != earth::BODY.id || utc.is_some() || landing.is_some() || modes.count() != 1)
    {
        eprintln!(
            "Select one Earth entry mode (--meteor, --meteor-live or --capture-meteor) without --land, --utc or other captures"
        );
        return AppExit::error();
    }
    let start = utc.map_or(body.start_utc, |i| {
        args.get(i + 1).map_or("", String::as_str)
    });
    let paused = capture.is_some() || args.iter().any(|v| v == "--paused");
    let mut clock = match simulation::SimulationClock::at(start, paused) {
        Ok(clock) => clock,
        Err(e) => {
            eprintln!("{e}");
            return AppExit::error();
        }
    };
    if let Some(mode) = meteor_mode {
        let model = if two_temperature {
            ThermalModel::TwoTemperature
        } else {
            ThermalModel::Ablation
        };
        clock.start_entry(mode == "--meteor-live", model);
    }
    let studio = meteor || args.iter().any(|v| v == "--studio");
    let daylight = matches!(capture, Some(capture::Capture::Daylight));
    if daylight && (utc.is_some() || studio) {
        eprintln!("--capture-daylight uses its own UTC sequence and natural light");
        return AppExit::error();
    }
    let use_natural = body.is_star()
        || daylight
        || matches!(
            capture,
            Some(capture::Capture::System(_) | capture::Capture::Aurora)
        );
    let studio = studio || (capture.is_some() && !use_natural && utc.is_none());
    let mut app = App::new();
    if capture.is_some() {
        app.add_plugins(
            DefaultPlugins
                .set(bevy::render::RenderPlugin {
                    synchronous_pipeline_compilation: true,
                    ..default()
                })
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                .disable::<WinitPlugin>(),
        )
        .add_plugins(ScheduleRunnerPlugin::run_loop(
            std::time::Duration::from_secs_f64(1. / 60.),
        ));
    } else {
        app.add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: format!("Apsinaut · {}", body.name),
                resolution: (1280, 800).into(),
                ..default()
            }),
            ..default()
        }));
    }
    app.insert_resource(body)
        .init_resource::<body::SurfaceState>()
        .configure_sets(Update, body::RenderSurface.after(view::navigate))
        .insert_resource(clock)
        .add_plugins(simulation::DynamicsPlugin)
        .add_plugins(celestial::CelestialPlugin {
            studio,
            interactive: capture.is_none(),
        })
        .add_plugins(lighting::LightingPlugin);
    app.add_plugins((
        view::ViewPlugin,
        atmospheric_effects::AtmosphericEffectsPlugin,
    ));
    app.add_plugins((terrain::DistantTerrainPlugin, star::StarPlugin));
    for entry in body::BODIES {
        if let body::Renderer::Terrain { install, .. } = entry.renderer {
            install(&mut app);
        }
    }
    if meteor {
        app.add_plugins(meteor::MeteorPlugin {
            bloom: capture.is_none() && args.iter().any(|v| v == "--bloom"),
        });
    }
    if let Some(mode) = capture {
        app.add_plugins(mode);
    } else if !meteor {
        app.add_plugins(landing::LandingPlugin(landing));
    }
    app.run()
}
