mod meteor;
use std::{fs::File, io::Write};

use crate::{
    body::{Body, RenderSurface, SurfaceState},
    celestial::{SkyState, sample_sky},
    earth::{BODY as EARTH, RADIUS_M},
    landing::{DURATION, Destination, EYE_M},
    simulation::SimulationClock,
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
    System(Body),
    Aurora,
    Daylight,
    Meteor,
    Ascent,
    AscentVideo,
    ShoreVideo,
    Globe(&'static [GlobeShot]),
    GlobeVideo,
    SurfaceVideo,
    Landing(Destination),
    LandingVideo(Destination),
}

impl Capture {
    pub fn from_arg(arg: &str, body: &Body) -> Option<Self> {
        match arg {
            "--capture-meteor" => Some(Self::Meteor),
            "--capture-system" => Some(Self::System(*body)),
            "--capture-aurora" => Some(Self::Aurora),
            "--capture-daylight" => Some(Self::Daylight),
            "--capture-ascent" => Some(Self::Ascent),
            "--capture-ascent-video" => Some(Self::AscentVideo),
            "--capture-shore-video" => Some(Self::ShoreVideo),
            "--capture-globe" => Some(Self::Globe(body.globe_shots)),
            "--capture-globe-video" => Some(Self::GlobeVideo),
            "--capture-surface-video" => Some(Self::SurfaceVideo),
            _ => None,
        }
    }

    pub fn supports(self, body: &Body) -> bool {
        body.name == EARTH.name
            || matches!(
                self,
                Self::System(_) | Self::Globe(_) | Self::Landing(_) | Self::LandingVideo(_)
            )
    }
}

impl Sequence {
    fn shot_count(&self) -> usize {
        match self.mode {
            Capture::System(_) => crate::body::BODIES.len(),
            Capture::Aurora => AURORA.len(),
            Capture::Meteor => self.meteor.len(),
            Capture::Daylight => TIMES.len() * VIEWS.len(),
            Capture::Landing(_) => LANDING.len(),
            Capture::LandingVideo(_) => (DURATION * FPS as f64) as usize,
            Capture::Ascent => SHOTS.len(),
            Capture::Globe(shots) => shots.len(),
            Capture::AscentVideo => 18 * FPS,
            Capture::ShoreVideo => 8 * FPS,
            Capture::GlobeVideo => 12 * FPS,
            Capture::SurfaceVideo => 20 * FPS,
        }
    }

    fn set_frame(&self, orbit: &mut Orbit) {
        let index = self.index;
        match self.mode {
            Capture::System(body) => *orbit = Orbit::home(&body),
            Capture::Aurora => {
                let (_, lon, lat, height, tilt) = AURORA[index];
                *orbit = Orbit::from_degrees(lon, lat, height);
                let up = orbit.subpoint_m(&EARTH).normalize().as_vec3();
                let nadir = Transform::IDENTITY.looking_to(-up, Vec3::Y);
                orbit.orientation = Some(nadir.rotation * Quat::from_rotation_x(tilt.to_radians()));
            }
            Capture::Meteor => {} // The meteor plugin tracks the recorded position.
            Capture::Daylight => {
                let view = index / TIMES.len();
                match view {
                    0 => *orbit = Orbit::from_degrees(23., 19., 14_800_000.),
                    1..=3 => {
                        let altitude = [400_000., 2_000., EYE_M][view - 1];
                        *orbit = Orbit::approach(
                            110.95113,
                            19.60392,
                            altitude,
                            90_f32.to_radians(),
                            88_f32.to_radians(),
                        );
                    }
                    _ => *orbit = ascent(0.),
                }
            }
            Capture::Landing(target) => *orbit = target.view(LANDING[index].1),
            Capture::LandingVideo(target) => {
                *orbit = target.at(DURATION * index as f64 / (self.shot_count() - 1) as f64)
            }
            Capture::Ascent => *orbit = ascent(SHOTS[index].1),
            Capture::ShoreVideo => *orbit = ascent(0.),
            Capture::AscentVideo => *orbit = ascent(index as f64 / FPS as f64),
            Capture::Globe(shots) => {
                let (_, lon, lat, h) = shots[index];
                *orbit = Orbit::from_degrees(lon, lat, h);
            }
            Capture::GlobeVideo | Capture::SurfaceVideo => {
                let t = index as f64 / (self.shot_count() - 1) as f64;
                let u = t * t * (3. - 2. * t);
                *orbit = if matches!(self.mode, Capture::SurfaceVideo) {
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
                meteor: Vec::new(),
                index: 0,
                frames: 0,
                state: ShotState::Settling,
                video: None,
                directory: default(),
            })
            .add_systems(PostStartup, prepare)
            .add_systems(PreUpdate, advance)
            .add_systems(Update, capture.after(RenderSurface));
        if matches!(self, Self::Meteor) {
            app.add_systems(PreUpdate, meteor::set_frame.after(advance));
        } else {
            app.add_systems(Last, render_time);
        }
        if matches!(self, Self::System(_)) {
            app.add_systems(
                Update,
                frame_body.after(sample_sky).before(crate::view::navigate),
            );
        }
        if matches!(self, Self::Daylight) {
            app.add_systems(Update, set_daylight.before(sample_sky).before(capture));
        }
    }
}

/// Frame the other disks for the offline scale and occultation checks.
fn frame_body(
    sequence: Res<Sequence>,
    body: Res<Body>,
    sky: Res<SkyState>,
    mut orbit: ResMut<Orbit>,
    mut camera: Single<&mut Projection, With<Camera3d>>,
) {
    if sequence.index == 0 || sequence.frames != 0 {
        return;
    }
    let (i, target) = body.targets().nth(sequence.index - 1).unwrap();
    let line = sky.poses[i].center_m - orbit.eye_m(&body);
    orbit.orientation = Some(
        Transform::IDENTITY
            .looking_to(line.normalize().as_vec3(), Vec3::Y)
            .rotation,
    );
    if let Projection::Perspective(lens) = &mut **camera {
        let diameter = 2. * (target.radius_m / line.length()).asin() as f32;
        lens.fov = target.capture_fov.min(4. * diameter);
    }
}

// Longitude east, latitude north, height (m), tilt north from nadir (degrees).
const AURORA: [(&str, f64, f64, f64, f32); 5] = [
    ("north", -55., 61., 2_400_000., 0.),
    ("south", -55., -77., 2_400_000., 0.),
    ("limb", -55., 43., 400_000., 71.),
    ("approach", -55., 57., 2_000., 101.),
    ("landed", -55., 57., EYE_M, 106.),
];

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
        Capture::System(_)
        | Capture::Aurora
        | Capture::Daylight
        | Capture::Globe(_)
        | Capture::Landing(_) => 0.,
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
pub type GlobeShot = (&'static str, f64, f64, f64);

#[derive(PartialEq)]
enum ShotState {
    Settling,
    Pending,
    Saved,
}

#[derive(Resource)]
struct Sequence {
    mode: Capture,
    meteor: Vec<meteor::Shot>,
    index: usize,
    frames: u32,
    state: ShotState,
    video: Option<File>,
    directory: std::path::PathBuf,
}

fn prepare(
    clock: Res<SimulationClock>,
    body: Res<Body>,
    mut target: Single<&mut RenderTarget, With<Camera3d>>,
    mut images: ResMut<Assets<Image>>,
    mut orbit: ResMut<Orbit>,
    mut sequence: ResMut<Sequence>,
) {
    let (directory, video) = match sequence.mode {
        Capture::System(_) => ("system", None),
        Capture::Aurora => ("aurora", None),
        Capture::Daylight => ("daylight", None),
        Capture::Meteor
            if clock.entry().unwrap().model
                == apsinaut_physics::meteor_entry::ThermalModel::TwoTemperature =>
        {
            ("meteor-two-temperature", None)
        }
        Capture::Meteor => ("meteor", None),
        Capture::Landing(_) => ("landing", None),
        Capture::LandingVideo(_) => ("landing", Some("landing")),
        Capture::Ascent => ("ascent", None),
        Capture::AscentVideo => ("ascent", Some("ascent")),
        Capture::ShoreVideo => ("ascent", Some("shore")),
        Capture::Globe(_) => ("globe", None),
        Capture::GlobeVideo => ("globe", Some("globe")),
        Capture::SurfaceVideo => ("globe", Some("surface")),
    };
    let mut root = std::path::PathBuf::from("target");
    if body.name != EARTH.name {
        root.push(body.name.to_ascii_lowercase());
    }
    sequence.directory = root.join(directory);
    std::fs::create_dir_all(&sequence.directory).unwrap();
    sequence.video =
        video.map(|name| File::create(sequence.directory.join(format!("{name}.rgba"))).unwrap());
    if matches!(sequence.mode, Capture::Meteor) {
        sequence.meteor = meteor::shots(clock.entry().unwrap(), &sequence.directory);
    }
    sequence.set_frame(&mut orbit);
    let mut image = Image::new_target_texture(1280, 800, TextureFormat::Rgba8UnormSrgb, None);
    image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    **target = RenderTarget::Image(images.add(image).into());
}

fn capture(
    mut commands: Commands,
    target: Single<&RenderTarget, With<Camera3d>>,
    mut sequence: ResMut<Sequence>,
    mut exit: MessageWriter<AppExit>,
    surface: Res<SurfaceState>,
) {
    if !surface.ready || sequence.state == ShotState::Saved {
        return;
    }
    if let Capture::Landing(_) | Capture::LandingVideo(_) = sequence.mode
        && sequence.index == 0
        && sequence.frames == 0
    {
        eprintln!("Landing terrain: {}", surface.status);
    }
    // Allow extra frames on startup for the new render target and assets.
    let settle_frames = if sequence.index == 0 { 14 } else { 1 };
    sequence.frames += 1;
    if sequence.frames > 600 {
        error!("Screenshot timed out");
        exit.write(AppExit::error());
    } else if sequence.state == ShotState::Settling && sequence.frames >= settle_frames {
        sequence.state = ShotState::Pending;
        commands
            .spawn(Screenshot::image(target.as_image().unwrap().clone()))
            .observe(saved);
    }
}

fn saved(
    shot: On<ScreenshotCaptured>,
    clock: Res<SimulationClock>,
    orbit: Res<Orbit>,
    surface: Res<SurfaceState>,
    camera: Single<(&Transform, &Projection), With<Camera3d>>,
    mut sequence: ResMut<Sequence>,
    mut exit: MessageWriter<AppExit>,
) {
    let index = sequence.index;
    if let Some(file) = &mut sequence.video {
        let pixels = shot.image.data.as_ref().unwrap();
        assert_eq!(pixels.len(), 1280 * 800 * 4);
        file.write_all(pixels).unwrap();
    } else if matches!(sequence.mode, Capture::Meteor) && sequence.meteor[index].linear {
        sequence.meteor[index].measure(&sequence.directory, &shot.image);
    } else {
        let name = match sequence.mode {
            Capture::System(body) => match index {
                0 => "home.png".to_owned(),
                i => format!(
                    "{}.png",
                    body.targets()
                        .nth(i - 1)
                        .unwrap()
                        .1
                        .name
                        .to_ascii_lowercase()
                ),
            },
            Capture::Meteor => {
                let frame = &sequence.meteor[index];
                frame.record(
                    &sequence.directory,
                    &shot.image,
                    &clock,
                    &orbit,
                    &surface,
                    *camera,
                );
                format!("{}.png", frame.name)
            }
            Capture::Aurora => format!("{}.png", AURORA[index].0),
            Capture::Daylight => format!(
                "{}-{}.png",
                VIEWS[index / TIMES.len()],
                TIMES[index % TIMES.len()].0
            ),
            Capture::Landing(_) => format!("{}.png", LANDING[index].0),
            Capture::Globe(shots) => format!("{}.png", shots[index].0),
            Capture::Ascent => format!("{}.png", SHOTS[index].0),
            _ => unreachable!(),
        };
        let path = sequence.directory.join(name);
        shot.image
            .clone()
            .try_into_dynamic()
            .unwrap()
            .to_rgb8()
            .save(&path)
            .unwrap();
        info!("Captured {}", path.display());
    }
    sequence.state = ShotState::Saved;
    if index + 1 == sequence.shot_count() {
        exit.write(AppExit::Success);
    }
}

// GPU callbacks can run mid-Update, between navigation and capture. Commit
// each new pose and timestamp together before either system sees the index.
fn advance(mut sequence: ResMut<Sequence>, mut orbit: ResMut<Orbit>) {
    if sequence.state == ShotState::Saved && sequence.index + 1 < sequence.shot_count() {
        sequence.index += 1;
        sequence.frames = 0;
        sequence.state = ShotState::Settling;
        sequence.set_frame(&mut orbit);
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
    let radial = EARTH.position_m(lon, 19.60392_f64.to_radians(), 0.) / RADIUS_M;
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
            assert!((pose.eye_m(&EARTH).length() - RADIUS_M - h).abs() < 1e-8);
            assert!(pose.orientation.unwrap().is_normalized());
        }
        for i in 1..=180 {
            let t = i as f64 / 10.;
            assert!(ascent(t).altitude_m > ascent(t - 0.1).altitude_m);
        }
    }
}
