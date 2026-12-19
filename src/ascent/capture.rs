use std::{fs::File, io::Write};

use super::{Track, place};
use bevy::{
    camera::RenderTarget,
    prelude::*,
    render::{
        render_resource::{TextureFormat, TextureUsages},
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
};

pub(super) struct CapturePlugin;

impl Plugin for CapturePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Sequence>()
            .add_systems(PostStartup, prepare)
            .add_systems(Update, capture.after(place));
    }
}

const SHOTS: [(&str, f64); 7] = [
    ("01-ground", 0.),
    ("02-low", 6.),
    ("turn-09", 9.),
    ("turn-10", 10.),
    ("turn-11", 11.),
    ("03-high", 12.),
    ("04-leo", 18.),
];
const FPS: usize = 60;

#[derive(Resource, Default)]
struct Sequence {
    index: usize,
    frames: u32,
    pending: bool,
    video: Option<File>,
}

fn prepare(
    mut target: Single<&mut RenderTarget, With<Camera3d>>,
    mut images: ResMut<Assets<Image>>,
    mut track: ResMut<Track>,
    mut sequence: ResMut<Sequence>,
) {
    std::fs::create_dir_all("target/ascent").unwrap();
    if std::env::args().any(|arg| arg == "--capture-ascent-video") {
        sequence.video = Some(File::create("target/ascent/ascent.rgba").unwrap());
    }
    let mut image = Image::new_target_texture(1280, 800, TextureFormat::Rgba8UnormSrgb, None);
    image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    **target = RenderTarget::Image(images.add(image).into());
    track.phase = Some(0.);
}

fn capture(
    mut commands: Commands,
    target: Single<&RenderTarget, With<Camera3d>>,
    mut sequence: ResMut<Sequence>,
    mut exit: MessageWriter<AppExit>,
) {
    // Allow extra frames on startup for the new render target and assets.
    let settle_frames = if sequence.index == 0 { 14 } else { 1 };
    sequence.frames += 1;
    if sequence.frames > 600 {
        error!("Screenshot timed out");
        exit.write(AppExit::error());
    } else if !sequence.pending && sequence.frames >= settle_frames {
        sequence.pending = true;
        commands
            .spawn(Screenshot::image(target.as_image().unwrap().clone()))
            .observe(saved);
    }
}

fn saved(
    shot: On<ScreenshotCaptured>,
    mut sequence: ResMut<Sequence>,
    mut track: ResMut<Track>,
    mut exit: MessageWriter<AppExit>,
) {
    let index = sequence.index;
    let next = if let Some(file) = &mut sequence.video {
        let pixels = shot.image.data.as_ref().unwrap();
        assert_eq!(pixels.len(), 1280 * 800 * 4);
        file.write_all(pixels).unwrap();
        (index + 1 < 18 * FPS).then_some((index + 1) as f64 / FPS as f64)
    } else {
        let name = SHOTS[index].0;
        let path = format!("target/ascent/{name}.png");
        shot.image
            .clone()
            .try_into_dynamic()
            .unwrap()
            .to_rgb8()
            .save(&path)
            .unwrap();
        info!("Captured {path}");
        SHOTS.get(index + 1).map(|shot| shot.1)
    };
    if let Some(seconds) = next {
        sequence.index += 1;
        sequence.frames = 0;
        sequence.pending = false;
        track.phase = Some(seconds / 6.);
    } else {
        exit.write(AppExit::Success);
    }
}
