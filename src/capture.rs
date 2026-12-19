use std::{fs::File, io::Write};

use crate::{
    celestial::{SimulationClock, sample_sun},
    earth::{RADIUS_M, dem::Stream, stream_detail},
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

    fn set_frame(self, index: usize, orbit: &mut Orbit) {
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
                    _ => *orbit = ascent(0.),
                }
            }
            Self::Landing(target) => *orbit = target.view(LANDING[index].1),
            Self::LandingVideo(target) => {
                *orbit = target.at(DURATION * index as f64 / (self.frames() - 1) as f64)
            }
            Self::Ascent => *orbit = ascent(SHOTS[index].1),
            Self::ShoreVideo => *orbit = ascent(0.),
            Self::AscentVideo => *orbit = ascent(index as f64 / FPS as f64),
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
    sequence.mode.set_frame(0, &mut orbit);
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
    if !stream.ready() {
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
        sequence.mode.set_frame(sequence.index, &mut orbit);
    } else {
        exit.write(AppExit::Success);
    }
}

// Test trajectory only. The same camera, terrain and lighting systems render
// every sample. Bearings are clockwise from north and distances are in meters.
fn ascent(seconds: f64) -> Orbit {
    use bevy::math::{DMat3, DVec3};
    let phase = seconds / 6.;
    let i = (phase as usize).min(2);
    let t = phase - i as f64;
    // Cubic Hermite interpolation keeps the camera moving through each
    // checkpoint with matching velocities and eases into the endpoints.
    let curve = |values: [f64; 4], slopes: [f64; 4]| {
        let u = 1. - t;
        values[i]
            + (values[i + 1] - values[i]) * t * t * (3. - 2. * t)
            + u * t * (u * slopes[i] - t * slopes[i + 1])
    };
    let altitude_m = curve(
        [8_f64, 2_000., 40_000., 400_000.].map(f64::ln),
        [0., 4., 2.65, 0.],
    )
    .exp();
    // Use a short initial vertical climb before heading east over the sea.
    let range_m = curve(
        [0_f64, 1400., 54_000., 510_000.].map(f64::ln_1p),
        [0., 4.8, 2.7, 0.],
    )
    .exp_m1();
    let downrange = range_m / RADIUS_M;
    let course = DVec3::new(1., 0., 0.22).normalize();
    let up = DVec3::Y * downrange.cos() + course * downrange.sin();

    let lon = 110.95113_f64.to_radians();
    let radial = crate::earth::position_m(lon, 19.60392_f64.to_radians(), 0.) / RADIUS_M;
    let east = DVec3::new(lon.cos(), 0., -lon.sin());
    let frame = DMat3::from_cols(east, radial, east.cross(radial));
    let direction = frame * up;
    let mut orbit = Orbit::from_degrees(
        direction.x.atan2(direction.z).to_degrees(),
        direction.y.asin().to_degrees(),
        altitude_m,
    );
    let local = Quat::from_rotation_arc(Vec3::Y, up.as_vec3());
    let bearing = curve([46., 27., -75., -83.], [0.; 4]).to_radians();
    let pitch = curve([-4., -21., -20., -23.], [0.; 4]).to_radians();
    let roll = curve([0., 0., -6., -22.], [0., 0., -9., 0.]).to_radians();
    let forward = local
        * DVec3::new(
            bearing.sin() * pitch.cos(),
            pitch.sin(),
            -bearing.cos() * pitch.cos(),
        )
        .as_vec3();
    let mut camera = Transform::IDENTITY.looking_to(forward, up.as_vec3());
    camera.rotate_local_z(roll as f32);

    orbit.orientation = Some(Quat::from_mat3(&frame.as_mat3()) * camera.rotation);
    orbit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascent_uses_globe_poses() {
        for (i, h) in [8., 2000., 40000., 400000.].into_iter().enumerate() {
            let pose = ascent(i as f64 * 6.);
            // 10 nm covers the f64 spherical conversion at Earth's radius.
            assert!((pose.eye_m().length() - RADIUS_M - h).abs() < 1e-8);
            assert!(pose.orientation.unwrap().is_normalized());
        }
        for i in 1..=180 {
            let t = i as f64 / 10.;
            assert!(ascent(t).altitude_m > ascent(t - 0.1).altitude_m);
        }
    }
}
