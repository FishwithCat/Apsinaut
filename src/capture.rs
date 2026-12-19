use std::{fs::File, io::Write};

use crate::{
    ascent::Track,
    celestial::{SimulationClock, sample_sun},
    earth::{dem::Stream, stream_detail},
    landing::{DURATION, Destination, EYE_M},
    view::Orbit,
};
use bevy::{
    camera::RenderTarget,
    prelude::*,
    render::{
        render_resource::{TextureFormat, TextureUsages},
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
};

#[derive(Clone, Copy, Resource)]
pub enum Capture {
    Daylight,
    Ascent,
    AscentVideo,
    ShoreVideo,
    Globe,
    GlobeVideo,
    SurfaceVideo,
    Landing(Destination),
    LandingVideo(Destination),
}

impl Capture {
    pub fn from_arg(arg: &str) -> Option<Self> {
        match arg {
            "--capture-daylight" => Some(Self::Daylight),
            "--capture-ascent" => Some(Self::Ascent),
            "--capture-ascent-video" => Some(Self::AscentVideo),
            "--capture-shore-video" => Some(Self::ShoreVideo),
            "--capture-globe" => Some(Self::Globe),
            "--capture-globe-video" => Some(Self::GlobeVideo),
            "--capture-surface-video" => Some(Self::SurfaceVideo),
            _ => None,
        }
    }

    fn frames(self) -> usize {
        match self {
            Self::Daylight => TIMES.len() * VIEWS.len(),
            Self::Landing(_) => LANDING.len(),
            Self::LandingVideo(_) => (DURATION * FPS as f64) as usize,
            Self::Ascent => SHOTS.len(),
            Self::Globe => GLOBE_SHOTS.len(),
            Self::AscentVideo => 18 * FPS,
            Self::ShoreVideo => 8 * FPS,
            Self::GlobeVideo => 12 * FPS,
            Self::SurfaceVideo => 20 * FPS,
        }
    }

    fn set_frame(self, index: usize, track: &mut Track, orbit: &mut Orbit) {
        match self {
            Self::Daylight => {
                let view = index / TIMES.len();
                match view {
                    0 => *orbit = Orbit::default(),
                    1..=3 => {
                        let altitude = [400_000., 2_000., EYE_M][view - 1];
                        *orbit = Orbit::from_degrees(110.95113, 19.60392, altitude);
                        orbit.heading = 90_f32.to_radians();
                        orbit.tilt = 88_f32.to_radians();
                    }
                    _ => track.seek(0.),
                }
            }
            Self::Landing(target) => *orbit = target.view(LANDING[index].1),
            Self::LandingVideo(target) => {
                *orbit = target.at(DURATION * index as f64 / (self.frames() - 1) as f64)
            }
            Self::Ascent => track.seek(SHOTS[index].1),
            Self::ShoreVideo => track.seek(0.),
            Self::AscentVideo => track.seek(index as f64 / FPS as f64),
            Self::Globe => {
                let (_, lon, lat, h) = GLOBE_SHOTS[index];
                *orbit = Orbit::from_degrees(lon, lat, h);
            }
            Self::GlobeVideo | Self::SurfaceVideo => {
                let t = index as f64 / (self.frames() - 1) as f64;
                let u = t * t * (3. - 2. * t);
                *orbit = if matches!(self, Self::SurfaceVideo) {
                    Orbit::from_degrees(110.95113, 19.60392, 8. * 3_500_000_f64.powf(u))
                } else {
                    Orbit::from_degrees(110.95 - 21. * u, 19.6 + 5. * u, 400_000. * 70_f64.powf(u))
                };
            }
        }
    }
}

impl Plugin for Capture {
    fn build(&self, app: &mut App) {
        app.insert_resource(*self)
            .insert_resource(Sequence {
                mode: *self,
                index: 0,
                frames: 0,
                pending: false,
                video: None,
            })
            .add_systems(PostStartup, prepare)
            .add_systems(Update, capture.after(stream_detail))
            .add_systems(Last, render_time);
        if matches!(self, Self::Daylight) {
            app.add_systems(Update, set_daylight.before(sample_sun).before(capture));
        }
    }
}

// Hold the camera and waves still while sampling the same four instants.
const TIMES: [(&str, &str); 4] = [
    ("dawn", "2026-03-19T22:47:00Z"),
    ("noon", "2026-03-20T04:47:00Z"),
    ("dusk", "2026-03-20T10:47:00Z"),
    ("night", "2026-03-20T16:47:00Z"),
];
const VIEWS: [&str; 5] = ["globe", "orbit", "approach", "landed", "ascent"];

fn set_daylight(sequence: Res<Sequence>, mut clock: ResMut<SimulationClock>) {
    if sequence.frames == 0 {
        *clock = SimulationClock::at(TIMES[sequence.index % TIMES.len()].1, true).unwrap();
    }
}

// Set only the generic clock extracted by Bevy for shader globals. The
// virtual clock restores it next frame before streaming and camera updates.
// Waiting for assets or GPU readback must never advance the waves.
fn render_time(sequence: Res<Sequence>, mut time: ResMut<Time>) {
    let seconds = match sequence.mode {
        Capture::Ascent => SHOTS[sequence.index.min(SHOTS.len() - 1)].2,
        Capture::Daylight | Capture::Globe | Capture::Landing(_) => 0.,
        _ => sequence.index as f64 / FPS as f64,
    };
    *time = Time::default();
    time.advance_to(std::time::Duration::from_secs_f64(seconds));
}

// Name, camera time and sea time in seconds.
const SHOTS: [(&str, f64, f64); 9] = [
    ("01-ground", 0., 0.),
    ("01-swash", 0., 2.),
    ("02-low", 6., 6.),
    ("turn-09", 9., 9.),
    ("turn-10", 10., 10.),
    ("turn-11", 11., 11.),
    ("03-high", 12., 12.),
    ("climb-14", 14., 14.),
    ("04-leo", 18., 18.),
];
const FPS: usize = 60;
const LANDING: [(&str, f64); 7] = [
    ("orbit", 400_000.),
    ("regional", 40_000.),
    ("approach", 10_000.),
    ("low", 2000.),
    ("final", 500.),
    ("flare", 30.),
    ("landed", EYE_M),
];
const GLOBE_SHOTS: [(&str, f64, f64, f64); 14] = [
    ("africa", 23., 19., 14_800_000.),
    ("pacific", 180., 17., 5_100_000.),
    ("arctic", 0., 89., 1_500_000.),
    ("antarctic", -90., -89., 1_500_000.),
    ("americas", -84., 19., 14_800_000.),
    ("himalaya", 83., 29., 4_200_000.),
    ("himalaya-low", 83., 29., 400_000.),
    ("hainan", 110.95, 19.6, 400_000.),
    ("seam", 180., 66., 400_000.),
    ("join", 81., 12., 900_000.),
    ("shore", 110.95113, 19.60392, 8.),
    ("bay", 110.95113, 19.60392, 2000.),
    ("island", 110.95113, 19.60392, 40000.),
    ("summit", 83., 29., 8.),
];

#[derive(Resource)]
struct Sequence {
    mode: Capture,
    index: usize,
    frames: u32,
    pending: bool,
    video: Option<File>,
}

fn prepare(
    mut target: Single<&mut RenderTarget, With<Camera3d>>,
    mut images: ResMut<Assets<Image>>,
    mut track: ResMut<Track>,
    mut orbit: ResMut<Orbit>,
    mut sequence: ResMut<Sequence>,
) {
    let (directory, video) = match sequence.mode {
        Capture::Daylight => ("target/daylight", None),
        Capture::Landing(_) => ("target/landing", None),
        Capture::LandingVideo(_) => ("target/landing", Some("landing")),
        Capture::Ascent => ("target/ascent", None),
        Capture::AscentVideo => ("target/ascent", Some("ascent")),
        Capture::ShoreVideo => ("target/ascent", Some("shore")),
        Capture::Globe => ("target/globe", None),
        Capture::GlobeVideo => ("target/globe", Some("globe")),
        Capture::SurfaceVideo => ("target/globe", Some("surface")),
    };
    std::fs::create_dir_all(directory).unwrap();
    sequence.video = video.map(|name| File::create(format!("{directory}/{name}.rgba")).unwrap());
    sequence.mode.set_frame(0, &mut track, &mut orbit);
    let mut image = Image::new_target_texture(1280, 800, TextureFormat::Rgba8UnormSrgb, None);
    image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    **target = RenderTarget::Image(images.add(image).into());
}

fn capture(
    mut commands: Commands,
    target: Single<&RenderTarget, With<Camera3d>>,
    mut sequence: ResMut<Sequence>,
    mut exit: MessageWriter<AppExit>,
    stream: Res<Stream>,
) {
    if matches!(
        sequence.mode,
        Capture::Landing(_) | Capture::LandingVideo(_)
    ) && !stream.ready()
    {
        return;
    }
    if let Capture::Landing(dest) | Capture::LandingVideo(dest) = sequence.mode
        && sequence.index == 0
        && sequence.frames == 0
    {
        let focus = dest.view(0.).eye_m();
        eprintln!("Landing terrain: {}", stream.status(focus));
    }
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
    mut orbit: ResMut<Orbit>,
    mut exit: MessageWriter<AppExit>,
) {
    let index = sequence.index;
    if let Some(file) = &mut sequence.video {
        let pixels = shot.image.data.as_ref().unwrap();
        assert_eq!(pixels.len(), 1280 * 800 * 4);
        file.write_all(pixels).unwrap();
    } else {
        let path = match sequence.mode {
            Capture::Daylight => format!(
                "target/daylight/{}-{}.png",
                VIEWS[index / TIMES.len()],
                TIMES[index % TIMES.len()].0
            ),
            Capture::Landing(_) => format!("target/landing/{}.png", LANDING[index].0),
            Capture::Globe => format!("target/globe/{}.png", GLOBE_SHOTS[index].0),
            Capture::Ascent => format!("target/ascent/{}.png", SHOTS[index].0),
            _ => unreachable!(),
        };
        shot.image
            .clone()
            .try_into_dynamic()
            .unwrap()
            .to_rgb8()
            .save(&path)
            .unwrap();
        info!("Captured {path}");
    }
    sequence.index += 1;
    if sequence.index < sequence.mode.frames() {
        sequence.frames = 0;
        sequence.pending = false;
        sequence
            .mode
            .set_frame(sequence.index, &mut track, &mut orbit);
    } else {
        exit.write(AppExit::Success);
    }
}
