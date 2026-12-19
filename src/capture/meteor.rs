//! Fixed-exposure comparisons and independent GPU measurements on black.
use super::Sequence;
use crate::{
    atmospheric_effects::{Shock, WakeLight},
    body::SurfaceState,
    celestial::SkyState,
    earth::BODY,
    meteor::{
        Angle, Emission, Layer, MeteorView,
        effects::{SHOCK, WAKE},
    },
    simulation::{
        SimulationClock,
        entry::{DisplayPoint, SPLASH_S, Timeline},
    },
    view::{METEOR_EXPOSURE_EV, Orbit},
};
use apsinaut_physics::meteor_entry::{
    CONDUCTIVITY_W_M_K, EMISSIVITY, SHELL_DEPTH_M, SPECIFIC_HEAT_J_KG_K, ThermalModel,
};
use bevy::{
    camera::{RenderTarget, visibility::RenderLayers},
    prelude::*,
    render::{
        render_resource::{TextureFormat, TextureUsages},
        view::Tonemapping,
    },
};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

pub(super) struct Shot {
    pub name: String,
    time: f64,
    studio: bool,
    view: MeteorView,
    pub linear: bool,
}

const FLOW_COLUMNS: &str = "air_relative_vx_m_s,air_relative_vy_m_s,air_relative_vz_m_s,density_kg_m3,shock_visibility,shock_gap_m,shock_thickness_m,wake_parcels,wake_grains,wake_emitted_w,core_temperature_k,thermal_model,gas_emitted_w";

fn write_flow(file: &mut impl Write, entry: &Timeline, point: DisplayPoint, head_w: f64) -> f64 {
    let wake = WakeLight::sample(entry, point.elapsed_s, WAKE);
    let [x, y, z] = point.air_relative_velocity_m_s.to_array();
    let shock = Shock::new(point.into(), SHOCK);
    let gas_emitted_w = head_w * shock.visibility + wake.power_w;
    write!(
        file,
        "{x},{y},{z},{},{},{},{},{},{},{},{},{:?},{gas_emitted_w}",
        point.density_kg_m3,
        shock.visibility,
        shock.gap_r * point.radius_m,
        shock.thickness_r * point.radius_m,
        wake.parcels,
        wake.grains,
        wake.power_w,
        point.core_temperature_k,
        entry.model,
    )
    .unwrap();
    gas_emitted_w
}

// Diagnostic only. Record the first sample below threshold after the
// last detection, so neither initial darkness nor a temporary dip counts.
const THRESHOLD_W: f64 = 2_000.;

#[derive(Default)]
struct Detection {
    seen: bool,
    faded_s: Option<f64>,
}

impl Detection {
    fn sample(&mut self, t: f64, power_w: f64) {
        if power_w >= THRESHOLD_W {
            self.seen = true;
            self.faded_s = None;
        } else if self.seen && self.faded_s.is_none() {
            self.faded_s = Some(t);
        }
    }
}

fn write_curve(entry: &Timeline, directory: &Path) {
    let mut curve = BufWriter::new(File::create(directory.join("light.csv")).unwrap());
    writeln!(curve, "elapsed_s,height_m,temperature_k,radius_m,efficiency,optical_proxy_w,optical_energy_j,surface_w,head_w,wake_w,{FLOW_COLUMNS}").unwrap();
    let mut wake = BufWriter::new(File::create(directory.join("wake.csv")).unwrap());
    writeln!(
        wake,
        "elapsed_s,airspeed_m_s,mass_loss_rate_kg_s,optical_proxy_w,display_length_m"
    )
    .unwrap();
    let mut gas = Detection::default();
    let mut surface = Detection::default();
    for t in entry.sample_times() {
        let p = entry.point(t);
        let light = Emission::new(p, 1.);
        writeln!(
            wake,
            "{t},{},{},{},{}",
            p.air_relative_velocity_m_s.length(),
            p.mass_loss_rate_kg_s,
            p.light.optical_proxy_w,
            WakeLight::display_length_m(entry, p.into(), WAKE)
        )
        .unwrap();
        write!(
            curve,
            "{t},{},{},{},{},{},{},{},{},{},",
            p.height_m,
            p.surface_temperature_k,
            p.radius_m,
            p.light.efficiency,
            p.light.optical_proxy_w,
            p.light.optical_energy_j,
            light.surface_w,
            light.head_w,
            light.wake_w
        )
        .unwrap();
        let gas_emitted_w = write_flow(&mut curve, entry, p, light.head_w);
        writeln!(curve).unwrap();
        gas.sample(t, gas_emitted_w);
        surface.sample(t, light.surface_w);
    }
    curve.flush().unwrap();
    wake.flush().unwrap();
    let mut summary = File::create(directory.join("cooling.csv")).unwrap();
    let (depth, conductivity) = if entry.model == ThermalModel::TwoTemperature {
        (SHELL_DEPTH_M, CONDUCTIVITY_W_M_K)
    } else {
        (0., 0.)
    };
    writeln!(summary, "thermal_model,shell_depth_m,conductivity_w_m_k,specific_heat_j_kg_k,emissivity,source,threshold_w,detected,below_elapsed_s").unwrap();
    for (source, detection) in [("gas", gas), ("surface", surface)] {
        let below = detection.faded_s.map(|s| s.to_string()).unwrap_or_default();
        writeln!(summary, "{:?},{depth},{conductivity},{SPECIFIC_HEAT_J_KG_K},{EMISSIVITY},{source},{THRESHOLD_W},{},{below}", entry.model, detection.seen).unwrap();
    }
}

pub(super) fn shots(entry: &Timeline, directory: &Path) -> Vec<Shot> {
    write_curve(entry, directory);
    let [start, pressure, end] = entry.capture_times();
    let late = entry.sample_times().rfind(|&time| {
        let point = entry.point(time);
        point.height_m > point.radius_m
    });
    let optical = entry.point(end).light.peak.elapsed_s;
    let mut frames = Vec::new();
    let mut probes = Vec::new();
    for (label, time) in [
        ("entry", start),
        ("5s", 5.),
        ("optical", optical),
        ("peak", pressure),
        ("9s", 9.),
        ("12s", 12.),
        ("20s", 20.),
        ("late", late.unwrap_or(end)),
        ("last", end),
    ] {
        if time > end || (label == "late" && time == end) {
            continue;
        }
        let side = |name: String, layer| Shot {
            name,
            time,
            studio: true,
            view: MeteorView { layer, ..default() },
            linear: false,
        };
        frames.push(side(label.into(), Layer::Combined));
        frames.push(Shot {
            studio: false,
            ..side(format!("{label}-natural"), Layer::Combined)
        });
        if label == "last" {
            continue;
        }
        for (suffix, layer) in [
            ("rock", Layer::Rock),
            ("gas", Layer::Gas),
            ("wake", Layer::Wake),
        ] {
            frames.push(side(format!("{label}-{suffix}"), layer));
        }
        if matches!(label, "5s" | "optical" | "9s") {
            probes.push(Shot {
                linear: true,
                ..side(format!("{label}-gas"), Layer::Gas)
            });
        }
        if label == "optical" {
            for (suffix, angle) in [("wide", Angle::Wide), ("trail", Angle::Trail)] {
                let mut isolated = side(format!("optical-{suffix}-wake"), Layer::Wake);
                isolated.view.angle = angle;
                frames.push(isolated);
            }
            let mut doubled = side("optical-gas-2x".into(), Layer::Gas);
            doubled.linear = true;
            doubled.view.gas_scale = 2.;
            probes.push(doubled);
            for (suffix, angle) in [
                ("oblique", Angle::Oblique),
                ("axial", Angle::Axial),
                ("downstream", Angle::Downstream),
            ] {
                let mut isolated = side(format!("optical-{suffix}-gas"), Layer::Gas);
                isolated.view.angle = angle;
                frames.push(isolated);
            }
            for (suffix, angle) in [
                ("oblique", Angle::Oblique),
                ("axial", Angle::Axial),
                ("detail", Angle::Detail),
                ("wide", Angle::Wide),
            ] {
                for studio in [true, false] {
                    let lighting = if studio { "" } else { "-natural" };
                    frames.push(Shot {
                        name: format!("optical-{suffix}{lighting}"),
                        time,
                        studio,
                        view: MeteorView { angle, ..default() },
                        linear: false,
                    });
                }
            }
        }
    }
    if let Some(hit) = entry.impact() {
        for (name, age) in [
            ("approach", -0.025),
            ("impact", 0.),
            ("strike", 0.065),
            ("crown", 0.35),
            ("splash", 0.74),
            ("fall", 1.42),
            ("ripples", 2.5),
            ("settled", SPLASH_S),
        ] {
            frames.push(Shot {
                name: name.into(),
                time: hit.elapsed_s + age,
                studio: true,
                view: default(),
                linear: false,
            });
        }
        for (label, age) in [("impact", 0.), ("fall", 1.42), ("ripples", 2.5)] {
            frames.push(Shot {
                name: format!("{label}-scale"),
                time: hit.elapsed_s + age,
                studio: true,
                view: MeteorView {
                    angle: Angle::Scale,
                    ..default()
                },
                linear: false,
            });
        }
        frames.push(Shot {
            name: "splash-natural".into(),
            time: hit.elapsed_s + 0.74,
            studio: false,
            view: default(),
            linear: false,
        });
    }
    // Capture the step into ablation and the subsequent growth without
    // tying the comparison to either thermal model's ignition time.
    if let Some(t) = entry
        .sample_times()
        .find(|&t| entry.point(t).mass_loss_rate_kg_s > 0.)
    {
        for (name, offset) in [
            ("onset-before", -1. / 128.),
            ("onset-after", 1. / 128.),
            ("growth", 0.4),
        ] {
            let time = t + offset;
            if !(start..=end).contains(&time) {
                continue;
            }
            for (suffix, layer) in [("", Layer::Combined), ("-wake", Layer::Wake)] {
                frames.push(Shot {
                    name: format!("{name}{suffix}"),
                    time,
                    studio: true,
                    view: MeteorView { layer, ..default() },
                    linear: false,
                });
            }
        }
    }
    // Switch targets only once, after all normal sRGB captures.
    frames.extend(probes);
    frames
}

pub(super) fn set_frame(
    sequence: Res<Sequence>,
    mut clock: ResMut<SimulationClock>,
    mut view: ResMut<MeteorView>,
    mut sky: ResMut<SkyState>,
    mut camera: Single<(&mut RenderLayers, &mut Tonemapping, &mut RenderTarget), With<Camera3d>>,
    mut images: ResMut<Assets<Image>>,
) {
    if sequence.frames != 0 {
        return;
    }
    let shot = &sequence.meteor[sequence.index];
    let offset = shot.time - clock.entry().unwrap().time(1.);
    clock.retime(1., offset, false);
    sky.studio = shot.studio;
    *view = shot.view;
    *camera.0 = RenderLayers::layer(usize::from(view.layer != Layer::Combined));
    if shot.linear && *camera.1 != Tonemapping::None {
        *camera.1 = Tonemapping::None;
        let mut image = Image::new_target_texture(1280, 800, TextureFormat::Rgba16Float, None);
        image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        *camera.2 = RenderTarget::Image(images.add(image).into());
    }
}

impl Shot {
    pub fn record(
        &self,
        directory: &Path,
        image: &Image,
        clock: &SimulationClock,
        orbit: &Orbit,
        surface: &SurfaceState,
        camera: (&Transform, &Projection),
    ) {
        let (transform, Projection::Perspective(lens)) = camera else {
            unreachable!()
        };
        let entry = clock.entry().unwrap();
        let elapsed = entry.time(1.);
        let point = entry.point(elapsed);
        let eye = orbit.observer_m(&BODY, surface);
        let [x, y, z, w] = transform.rotation.to_array();
        let clipped = image
            .data
            .as_ref()
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|rgba| rgba[..3].contains(&255))
            .count();
        let light = Emission::new(point, self.view.gas_scale);
        let mut file = File::create(directory.join(format!("{}.csv", self.name))).unwrap();
        writeln!(file, "elapsed_s,j2000_s,eye_x_m,eye_y_m,eye_z_m,qx,qy,qz,qw,vertical_fov_rad,height_m,dynamic_pressure_pa,mass_kg,temperature_k,terrain,camera_ground_m,radius_m,efficiency,optical_proxy_w,surface_w,head_w,wake_w,layer,angle,studio,exposure_ev,tone_curve,bloom,clipped_pixels,{FLOW_COLUMNS},flight_sample_s,impact_age_s").unwrap();
        write!(
            file,
            "{},{},{},{},{},{x},{y},{z},{w},{},",
            elapsed,
            clock.current().seconds(),
            eye.x,
            eye.y,
            eye.z,
            lens.fov
        )
        .unwrap();
        write!(
            file,
            "{},{},{},{},{},{},{},{},{},{},{},{},",
            point.height_m,
            point.pressure_pa,
            point.mass_kg,
            point.surface_temperature_k,
            surface.status,
            surface.ground_m,
            point.radius_m,
            point.light.efficiency,
            point.light.optical_proxy_w,
            light.surface_w,
            light.head_w,
            light.wake_w
        )
        .unwrap();
        write!(
            file,
            "{:?},{:?},{},{METEOR_EXPOSURE_EV},Reinhard,{},{clipped},",
            self.view.layer, self.view.angle, self.studio, self.view.bloom
        )
        .unwrap();
        write_flow(&mut file, entry, point, light.head_w);
        // Flight diagnostics stop at the accepted crossing. The pose,
        // elapsed time and sky continue through the surface animation.
        let age = entry
            .impact()
            .map(|p| (elapsed - p.elapsed_s).to_string())
            .unwrap_or_default();
        writeln!(file, ",{},{age}", point.elapsed_s).unwrap();
    }

    // Read the actual linear attachment, including MSAA resolve and depth.
    // Do not reconstruct highlights by inverting the quantized screenshot.
    pub fn measure(&self, directory: &Path, image: &Image) {
        assert_eq!(image.texture_descriptor.format, TextureFormat::Rgba16Float);
        let data = image.clone().try_into_dynamic().unwrap().into_rgba32f();
        let mut peak = 0_f32;
        let mut sum = 0_f64;
        for pixel in data.pixels() {
            for &channel in &pixel.0[..3] {
                assert!(channel.is_finite());
                peak = peak.max(channel);
                sum += f64::from(channel);
            }
        }
        let mut file = File::create(directory.join(format!("{}-linear.csv", self.name))).unwrap();
        writeln!(file, "elapsed_s,gas_scale,peak_channel,sum_rgb").unwrap();
        writeln!(file, "{},{},{peak},{sum}", self.time, self.view.gas_scale).unwrap();
    }
}
