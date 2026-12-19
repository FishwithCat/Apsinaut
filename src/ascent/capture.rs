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

const NAMES: [&str; 4] = ["01-ground", "02-low", "03-high", "04-leo"];

#[derive(Resource, Default)]
struct Sequence {
    index: usize,
    frames: u32,
    pending: bool,
}

fn prepare(
    mut target: Single<&mut RenderTarget, With<Camera3d>>,
    mut images: ResMut<Assets<Image>>,
    mut track: ResMut<Track>,
) {
    std::fs::create_dir_all("target/ascent").unwrap();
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
    let settle_frames = if sequence.index == 0 { 14 } else { 6 };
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
    let name = NAMES[sequence.index];
    let path = format!("target/ascent/{name}.png");
    shot.image
        .clone()
        .try_into_dynamic()
        .unwrap()
        .to_rgb8()
        .save(&path)
        .unwrap();
    info!("Captured {path}");
    sequence.index += 1;
    if sequence.index == NAMES.len() {
        exit.write(AppExit::Success);
    } else {
        sequence.frames = 0;
        sequence.pending = false;
        track.phase = Some(sequence.index as f64);
    }
}
