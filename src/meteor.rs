//! Tracking camera, atmospheric effects and splashdown for Earth entry. Simulation and replay
//! feed identical display points. Camera corrections never reach the solver.
pub(crate) mod effects;
mod emission;
mod splash;
use crate::{
    atmospheric_effects::{AtmosphericEffects, AtmosphericSample, DrawAtmosphericEffects, Shock},
    body::RenderSurface,
    celestial::{SkyState, sample_sky},
    earth::{BODY, RADIUS_M},
    simulation::{SimulationClock, entry::DisplayPoint},
    view::{self, Orbit, RenderOrigin},
};
use bevy::{
    camera::visibility::{NoFrustumCulling, RenderLayers},
    math::{DQuat, DVec3},
    prelude::*,
    reflect::TypePath,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
pub use emission::Emission;

#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub enum Layer {
    #[default]
    Combined,
    Rock,
    Gas,
    Wake,
}

#[derive(Default, Clone, Copy, Debug)]
pub enum Angle {
    /// Offline comparison shot with extra headroom for the splash.
    #[default]
    Side,
    /// Target-relative eye. Azimuth turns from south toward east.
    Orbit {
        range_m: f64,
        azimuth_rad: f64,
        elevation_rad: f64,
    },
    Detail,
    Oblique,
    Axial,
    Downstream,
    Wide,
    Trail,
    /// North-up capture spanning 16 m vertically at sea level.
    Scale,
}

impl Angle {
    fn tracking() -> Self {
        Self::Orbit {
            range_m: 14_f64.hypot(1.8),
            azimuth_rad: 0.,
            elevation_rad: 1.8_f64.atan2(14.),
        }
    }
}

#[derive(Resource, Clone, Copy)]
pub struct MeteorView {
    pub layer: Layer,
    pub angle: Angle,
    pub gas_scale: f64,
    pub bloom: bool,
}

impl Default for MeteorView {
    fn default() -> Self {
        Self {
            layer: Layer::Combined,
            angle: Angle::Side,
            gas_scale: 1.,
            bloom: false,
        }
    }
}

pub struct MeteorPlugin {
    pub bloom: bool,
}

impl Plugin for MeteorPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(MeteorView {
            angle: Angle::tracking(),
            bloom: self.bloom,
            ..default()
        })
        .add_plugins(MaterialPlugin::<Meteor>::default())
        .add_systems(Startup, spawn)
        .add_systems(Update, follow.after(sample_sky).before(RenderSurface))
        .add_systems(Update, (draw, splash::draw).after(RenderSurface))
        .add_systems(Update, feed_effects.before(DrawAtmosphericEffects))
        .add_systems(Last, sea_time);
    }
}

// Freeze ocean shader animation with the trajectory, including during GPU readback.
// Bevy replaces the generic clock with virtual time before the next update.
fn sea_time(clock: Res<SimulationClock>, fixed: Res<Time<Fixed>>, mut time: ResMut<Time>) {
    let t = clock.entry().unwrap().time(fixed.overstep_fraction_f64());
    *time = Time::default();
    time.advance_to(std::time::Duration::from_secs_f64(t));
}

// Allow a level eye even when zoomed in at contact. Only constrain views
// from below that would put the near plane (5 cm) through the ocean.
const SEA_CLEARANCE_M: f64 = 0.15;

fn min_elevation(height_m: f64, range_m: f64) -> f64 {
    ((SEA_CLEARANCE_M - height_m) / range_m)
        .clamp(-1., 1.)
        .asin()
}

fn steer(angle: Angle, input: &view::OrbitInput, height_m: f64) -> Option<Angle> {
    if input
        .keys
        .any_just_pressed([KeyCode::KeyR, KeyCode::Escape])
    {
        return Some(Angle::tracking());
    }
    let drag = input.drag();
    let zoom = input.zoom_factor();
    if drag == Vec2::ZERO && zoom == 1. {
        return None;
    }
    let Angle::Orbit {
        range_m: range,
        azimuth_rad: azimuth,
        elevation_rad: elevation,
    } = angle
    else {
        return None;
    };
    let range_m = (range * zoom).clamp(crate::landing::EYE_M, 40_000_000.);
    // A horizontal drag of about one window width makes a full orbit.
    const RAD_PER_PX: f64 = 0.005;
    // A wheel-only round trip should restore the previous pitch, even
    // when the sea temporarily limits how low the eye can go.
    let elevation_rad = if drag.y == 0. {
        elevation
    } else {
        let floor = min_elevation(height_m, range_m);
        (elevation.max(floor) + f64::from(drag.y) * RAD_PER_PX)
            .clamp(floor, std::f64::consts::FRAC_PI_2)
    };
    Some(Angle::Orbit {
        range_m,
        azimuth_rad: azimuth - f64::from(drag.x) * RAD_PER_PX,
        elevation_rad,
    })
}

fn approach_lift(height_m: f64, clearance_m: f64) -> f64 {
    (1. - crate::terrain::smooth(6., 45., height_m)) * (height_m.hypot(clearance_m) - height_m)
}

fn camera_pose(p: DisplayPoint, angle: Angle) -> Orbit {
    let position_m = p.position_m;
    let up = position_m.normalize();
    let east = DVec3::Y.cross(up).normalize();
    let north = up.cross(east);
    let side = -14. * north + 1.8 * up;
    let eye = match angle {
        Angle::Orbit {
            range_m,
            azimuth_rad,
            elevation_rad,
        } => {
            // Keep the arm and framing in the local frame through contact.
            // Rotate camera up with the eye so vertical views stay well defined.
            let elevation = elevation_rad.max(min_elevation(p.height_m, range_m));
            let rotation = DQuat::from_axis_angle(up, azimuth_rad)
                * DQuat::from_axis_angle(east, 1.8_f64.atan2(14.) - elevation);
            let zoom = range_m / side.length();
            let offset = rotation * side * zoom;
            // Fade the wake offset for close inspection and overhead views.
            let bias = (1.
                - crate::terrain::smooth(0.8, std::f64::consts::FRAC_PI_2, elevation.abs()))
                * zoom.min(1.).powi(2);
            let line = -offset + rotation * (-1.5 * east + up) * bias;
            return pose(position_m + offset, line, rotation * up);
        }

        // Only the fixed side capture lifts and recenters for the splash.
        Angle::Side => {
            let height = 1.8 + approach_lift(p.height_m, 3.4);
            position_m - 14. * north + height * up
        }
        // Inspect the crest and the near flank at one fifth of the tracking range.
        Angle::Detail => position_m + DQuat::from_axis_angle(up, 25_f64.to_radians()) * side * 0.2,
        Angle::Wide => position_m + 10. * side,
        Angle::Trail => position_m + 50. * side,
        Angle::Scale => up * (RADIUS_M + 8. / (0.5 * f64::from(view::FOV)).tan()),
        Angle::Oblique => position_m + DQuat::from_axis_angle(up, 45_f64.to_radians()) * side,
        Angle::Downstream => position_m - side.length() * Shock::new(p.into(), effects::SHOCK).nose,
        Angle::Axial => {
            let forward = Shock::new(p.into(), effects::SHOCK).nose;
            let lateral = forward.cross(up).try_normalize().unwrap_or(east);
            let (sin, cos) = 2_f64.to_radians().sin_cos();
            position_m + side.length() * (cos * forward + sin * lateral)
        }
    };
    // Leave room above and west of the body for the wake.
    let line = match angle {
        Angle::Scale => -up,
        Angle::Detail | Angle::Axial | Angle::Downstream => position_m - eye,
        Angle::Side => {
            let approach = 1. - crate::terrain::smooth(6., 45., p.height_m);
            position_m - eye - 1.5 * (1. - approach) * east
                + (1. + approach_lift(p.height_m, 1.1)) * up
        }
        _ => position_m - eye - 1.5 * east + up,
    };
    let camera_up = if matches!(angle, Angle::Scale) {
        north
    } else {
        up
    };
    pose(eye, line, camera_up)
}

fn pose(eye: DVec3, line: DVec3, camera_up: DVec3) -> Orbit {
    let mut orbit = Orbit::from_degrees(
        eye.x.atan2(eye.z).to_degrees(),
        eye.y.atan2(eye.x.hypot(eye.z)).to_degrees(),
        eye.length() - RADIUS_M,
    );
    orbit.orientation = Some(
        Transform::IDENTITY
            .looking_to(line.as_vec3(), camera_up.as_vec3())
            .rotation,
    );
    orbit
}

fn follow(
    mut view: ResMut<MeteorView>,
    input: view::OrbitInput,
    clock: Res<SimulationClock>,
    time: Res<Time<Fixed>>,
    mut orbit: ResMut<Orbit>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    mut windows: Query<&mut Window>,
) {
    let entry = clock.entry().unwrap();
    let t = entry.time(time.overstep_fraction_f64());
    let impact = entry.impact().filter(|p| t >= p.elapsed_s);
    let p = impact.unwrap_or_else(|| entry.point(t));
    // Headless captures always use the explicitly requested pose.
    if !windows.is_empty()
        && let Some(angle) = steer(view.angle, &input, p.height_m)
    {
        view.angle = angle;
    }
    *orbit = camera_pose(p, view.angle);
    camera.rotation = orbit.orientation.unwrap();
    if let Ok(mut window) = windows.single_mut() {
        let mode = if entry.is_live() { "Live" } else { "Replay" };
        if impact.is_some() {
            let energy_j = 0.5 * p.mass_kg * p.air_relative_velocity_m_s.length_squared();
            window.title = format!(
                "Apsinaut · {mode} {}× · Splashdown +{:.3} s · Impact {:.1} m/s · {:.2} MJ · Scroll zoom · Drag orbit · Esc view · I replay impact · R reset · P pause",
                clock.rate(),
                t - p.elapsed_s,
                p.air_relative_velocity_m_s.length(),
                energy_j / 1e6
            );
            return;
        }
        let status = if p.event.is_some() { "End" } else { "Entry" };
        window.title = format!(
            "Apsinaut · {mode} {}× · {status} +{:.3} s · {:.1} m · q {:.3} MPa · surface {:.0} K · core {:.0} K · {:.2} kg · Scroll zoom · Drag orbit · Esc view · [ / ] ±1 s · I impact · R reset · P pause",
            clock.rate(),
            p.elapsed_s,
            p.height_m,
            p.pressure_pa / 1e6,
            p.surface_temperature_k,
            p.core_temperature_k,
            p.mass_kg,
        );
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct Meteor {
    #[uniform(0)]
    head: Vec4,
    #[uniform(1)]
    axis: Vec4,
    #[uniform(2)]
    surface: Vec4,
    #[uniform(3)]
    sun: Vec4,
}

impl Material for Meteor {
    fn vertex_shader() -> ShaderRef {
        "shaders/meteor.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/meteor.wesl".into()
    }
}

// Deform the shared vertices once so adjacent faces still meet exactly.
// The silhouette stays inside the simulated radius and clears the shock.
fn rock_mesh() -> Mesh {
    let mut rock = Sphere::new(1.).mesh().ico(1).unwrap();
    let bevy::mesh::VertexAttributeValues::Float32x3(points) =
        rock.attribute_mut(Mesh::ATTRIBUTE_POSITION).unwrap()
    else {
        unreachable!()
    };
    for point in points {
        let [x, y, z] = *point;
        let relief = (8.1 * x + 3.7 * z).sin() * (4.6 * y + 1.8).sin();
        *point = point.map(|v| v * (0.92 + 0.08 * relief));
    }
    rock.duplicate_vertices();
    rock.compute_flat_normals();
    // One fixed mineral shade per face, independent of view and GPU math.
    let shades: Vec<_> = (0..rock.count_vertices())
        .map(|i| {
            let hash = (i as u32 / 3).wrapping_mul(0x9e37_79b9);
            [hash as f32 / u32::MAX as f32, 0.]
        })
        .collect();
    rock.with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, shades)
}

fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Meteor>>,
) {
    let material = materials.add(Meteor {
        head: Vec4::ZERO,
        axis: Vec4::ZERO,
        surface: Vec4::ZERO,
        sun: Vec4::ZERO,
    });
    commands.spawn((
        MeteorSource,
        AtmosphericEffects::default(),
        NoFrustumCulling,
        RenderLayers::layer(0).with(1),
        Mesh3d(meshes.add(rock_mesh())),
        MeshMaterial3d(material.clone()),
    ));
    commands.spawn((
        splash::Water,
        NoFrustumCulling,
        Mesh3d(meshes.add(Rectangle::default())),
        MeshMaterial3d(material),
        Visibility::Hidden,
    ));
}

fn relative_head(p: DisplayPoint, eye: DVec3) -> Vec4 {
    AtmosphericSample::from(p).relative_head(&BODY, eye)
}

#[derive(Component)]
struct MeteorSource;

// Only the meteor adapter knows about replay, sphere crossing and isolated passes.
fn feed_effects(
    view: Res<MeteorView>,
    clock: Res<SimulationClock>,
    time: Res<Time<Fixed>>,
    mut sources: Query<&mut AtmosphericEffects, With<MeteorSource>>,
    mut previous: Local<Option<(f64, Layer, f64)>>,
) {
    let entry = clock.entry().unwrap();
    let t = entry.time(time.overstep_fraction_f64());
    let key = (t, view.layer, view.gas_scale);
    let changed = previous.replace(key) != Some(key);
    for mut source in &mut sources {
        if !changed && !source.is_added() {
            continue;
        }
        let mut config = effects::METEOR;
        config.gain = view.gas_scale;
        if !matches!(view.layer, Layer::Combined | Layer::Gas) {
            config.shock = None;
        }
        if !matches!(view.layer, Layer::Combined | Layer::Wake) {
            config.wake = None;
        }
        *source = if entry.impact().is_some_and(|hit| t >= hit.elapsed_s) {
            AtmosphericEffects::default()
        } else {
            AtmosphericEffects::sample(entry, t, config)
        };
    }
}

fn draw(
    view: Res<MeteorView>,
    sky: Res<SkyState>,
    clock: Res<SimulationClock>,
    time: Res<Time<Fixed>>,
    origin: RenderOrigin,
    source: Single<(&MeshMaterial3d<Meteor>, &mut Visibility), With<MeteorSource>>,
    mut materials: ResMut<Assets<Meteor>>,
) {
    let entry = clock.entry().unwrap();
    let t = entry.time(time.overstep_fraction_f64());
    let mut p = entry.point(t);
    let (handle, mut visibility) = source.into_inner();
    *visibility = Visibility::Inherited;
    if let Some(hit) = entry.impact().filter(|hit| t >= hit.elapsed_s) {
        // Carry the rock through the waterline for the few milliseconds
        // before full immersion. Ocean depth clips the submerged faces.
        let offset = hit.air_relative_velocity_m_s * (t - hit.elapsed_s);
        if offset.dot(hit.position_m.normalize()) <= -2. * hit.radius_m {
            *visibility = Visibility::Hidden;
        } else {
            p.position_m = hit.position_m + offset;
        }
    }
    let head = relative_head(p, origin.position_m());
    let shock = Shock::new(p.into(), effects::SHOCK);
    let light = Emission::new(p, view.gas_scale);
    let rock = matches!(view.layer, Layer::Combined | Layer::Rock);
    // In natural light, test the ray toward the Sun against the Earth sphere.
    let sun = if sky.studio {
        Vec3::new(-0.52, -0.48, 0.71).normalize().extend(1.)
    } else {
        let dir = (sky.light_m() - p.position_m).normalize();
        let visible = p.position_m.dot(dir) >= 0. || p.position_m.cross(dir).length() >= RADIUS_M;
        (dir.as_vec3() * f32::from(visible)).extend(0.)
    };
    let mut material = materials.get_mut(handle).unwrap();
    material.head = head;
    material.axis = shock.nose.as_vec3().extend(shock.visibility as f32);
    material.surface = light.surface.extend(f32::from(rock));
    material.sun = sun;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::entry::Timeline;
    use apsinaut_physics::meteor_entry::ThermalModel;

    #[test]
    fn pointer_controls_follow_the_target_through_pause_seek_and_impact() {
        use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};

        let mut clock = SimulationClock::at(BODY.start_utc, true).unwrap();
        clock.start_entry(false, ThermalModel::Ablation);
        let entry = clock.entry().unwrap();
        let start = entry.point(0.);
        let hit = entry.impact().unwrap();
        let mut app = App::new();
        app.insert_resource(clock)
            .insert_resource(Orbit::home(&BODY))
            .init_resource::<Time<Fixed>>()
            .insert_resource(MeteorView {
                angle: Angle::tracking(),
                ..default()
            })
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<AccumulatedMouseScroll>()
            .add_systems(Update, follow);
        app.world_mut().spawn(Camera3d::default());
        app.world_mut().spawn(Window::default());
        let eye = |app: &App| app.world().resource::<Orbit>().eye_m(&BODY);
        let scroll = |app: &mut App, unit, amount| {
            let mut wheel = app.world_mut().resource_mut::<AccumulatedMouseScroll>();
            wheel.unit = unit;
            wheel.delta.y = amount;
        };
        app.update();
        let side = eye(&app);
        scroll(&mut app, MouseScrollUnit::Line, 1.);
        app.update();
        let range = side.distance(start.position_m);
        // 10 nm covers the geographic round trip at Earth radius in f64.
        assert!((eye(&app).distance(start.position_m) - range * (-0.14_f64).exp()).abs() < 1e-8);
        // A 70 px reverse scroll cancels one wheel notch.
        scroll(&mut app, MouseScrollUnit::Pixel, -70.);
        app.update();
        assert!(eye(&app).distance(side) < 1e-8);
        scroll(&mut app, MouseScrollUnit::Pixel, 0.);
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.world_mut()
            .resource_mut::<AccumulatedMouseMotion>()
            .delta = Vec2::new(120., -200.);
        app.update();
        let dragged = eye(&app);
        assert!(dragged.x < side.x && dragged.z < side.z);
        app.world_mut()
            .resource_mut::<AccumulatedMouseMotion>()
            .delta = Vec2::ZERO;
        app.update();
        assert_eq!(eye(&app), dragged);

        let elapsed = hit.elapsed_s + 0.75;
        app.world_mut()
            .resource_mut::<SimulationClock>()
            .retime(1., elapsed, false);
        app.update();
        assert!((eye(&app).distance(hit.position_m) - range).abs() < 1e-8);
        assert!(app.world().resource::<Orbit>().altitude_m >= SEA_CLEARANCE_M);
        scroll(&mut app, MouseScrollUnit::Line, 200.);
        app.update();
        assert!((eye(&app).distance(hit.position_m) - crate::landing::EYE_M).abs() < 1e-8);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        assert_eq!(eye(&app), camera_pose(hit, Angle::tracking()).eye_m(&BODY));
        let clock = app.world().resource::<SimulationClock>();
        assert_eq!(clock.entry().unwrap().time(1.), elapsed);
        assert_eq!(clock.rate(), 0);
    }

    #[test]
    fn tracking_keeps_the_same_local_pose_through_contact() {
        let replay = Timeline::new(false, ThermalModel::Ablation);
        let hit = replay.impact().unwrap();
        for angle in [
            Angle::tracking(),
            Angle::Orbit {
                range_m: 5.,
                azimuth_rad: 0.6,
                elevation_rad: 0.,
            },
            Angle::Orbit {
                range_m: 32.,
                azimuth_rad: -1.,
                elevation_rad: 0.5,
            },
        ] {
            let local_pose = |p: DisplayPoint| {
                let orbit = camera_pose(p, angle);
                let up = p.position_m.normalize();
                let east = DVec3::Y.cross(up).normalize();
                let basis = bevy::math::DMat3::from_cols(east, up.cross(east), up).transpose();
                let rotation = orbit.orientation.unwrap();
                (
                    basis * (orbit.eye_m(&BODY) - p.position_m),
                    basis * (rotation * Vec3::NEG_Z).as_dvec3(),
                    basis * (rotation * Vec3::Y).as_dvec3(),
                )
            };
            let (eye, forward, up) = local_pose(hit);
            for dt in [0.5, 0.15, 0.02, 0.001] {
                let (before, direction, vertical) = local_pose(replay.point(hit.elapsed_s - dt));
                // 10 nm covers f64 subtraction at Earth radius. The direction
                // vectors allow several f32 rounding steps in Bevy's rotation.
                assert!(before.distance(eye) < 1e-8);
                assert!(direction.distance(forward) < 1e-6);
                assert!(vertical.distance(up) < 1e-6);
            }
        }
    }

    #[test]
    fn axial_cameras_use_the_instantaneous_air_velocity() {
        let replay = Timeline::new(false, ThermalModel::Ablation);
        for t in [0., 6.65625, 12., 20.] {
            let p = replay.point(t);
            let forward = p.air_relative_velocity_m_s.normalize();
            for (angle, cosine) in [
                (Angle::Axial, 2_f64.to_radians().cos()),
                (Angle::Downstream, -1.),
            ] {
                let eye = camera_pose(p, angle).eye_m(&BODY);
                let direction = (eye - p.position_m).normalize();
                // Allow nanometer-scale cancellation in the 14 m offset
                // after the Earth-radius geographic coordinate round trip.
                assert!((direction.dot(forward) - cosine).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn shifting_the_eye_preserves_submeter_detail_at_all_three_poses() {
        let replay = Timeline::new(false, ThermalModel::Ablation);
        let mut max_error = 0_f64;
        for time in replay.capture_times() {
            let p = replay.point(time);
            let orbit = camera_pose(p, Angle::Side);
            assert!(orbit.orientation.unwrap().is_normalized());
            for shift in [DVec3::ZERO, DVec3::new(0.03125, 0.25, -0.125)] {
                let eye = orbit.eye_m(&BODY) + shift;
                let relative = relative_head(p, eye);
                let recovered = relative.truncate().as_dvec3() * RADIUS_M + eye;
                max_error = max_error.max(p.position_m.distance(recovered));
                // One f32 conversion over a radius of 0.5 m or less.
                assert!((f64::from(relative.w) * RADIUS_M - p.radius_m).abs() < 5e-8);
            }
            assert_eq!(replay.point(time), p);
        }
        eprintln!("maximum camera-relative position error {max_error:e} m");
        // Two micrometers allow one f32 rounding over the 14 m camera range.
        assert!(max_error < 2e-6);
    }
}
