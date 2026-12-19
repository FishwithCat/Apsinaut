mod ascent;
mod earth;
mod view;

use bevy::{app::ScheduleRunnerPlugin, prelude::*, window::ExitCondition, winit::WinitPlugin};

fn main() -> AppExit {
    let capture = std::env::args()
        .any(|arg| matches!(arg.as_str(), "--capture-ascent" | "--capture-ascent-video"));
    let mut app = App::new();
    if capture {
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
        ascent::AscentPlugin { capture },
    ))
    .run()
}
