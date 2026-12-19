mod ascent;
mod capture;
mod earth;
mod landing;
mod view;

use bevy::{app::ScheduleRunnerPlugin, prelude::*, window::ExitCondition, winit::WinitPlugin};

fn main() -> AppExit {
    let args: Vec<_> = std::env::args().collect();
    let mut capture = args.iter().find_map(|arg| capture::Capture::from_arg(arg));
    let mut landing = None;
    if let Some(i) = args.iter().position(|v| {
        matches!(
            v.as_str(),
            "--land" | "--capture-landing" | "--capture-landing-video"
        )
    }) {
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
                title: "Apsinaut · Earth".into(),
                resolution: (1280, 800).into(),
                ..default()
            }),
            ..default()
        }));
    }
    app.add_plugins((
        earth::EarthPlugin,
        view::ViewPlugin,
        ascent::AscentPlugin {
            capture: capture.is_some(),
        },
    ));
    if let Some(mode) = capture {
        app.add_plugins(mode);
    } else {
        app.add_plugins(landing::LandingPlugin(landing));
    }
    app.run()
}
