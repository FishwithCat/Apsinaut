//! Tracking camera, bow shock and emissive wake for Earth entry. Simulation and replay
//! feed identical display points. Camera corrections never reach the solver.
pub(crate) mod effects;
mod emission;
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
    #[default]
    Side,
    Detail,
    Oblique,
    Axial,
    Downstream,
    Wide,
    Trail,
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
            bloom: self.bloom,
            ..default()
        })
        .add_plugins(MaterialPlugin::<Meteor>::default())
        .add_systems(Startup, spawn)
        .add_systems(
            Update,
            follow
                .after(sample_sky)
                .after(view::navigate)
                .before(RenderSurface),
        )
        .add_systems(Update, draw.after(RenderSurface))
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

fn camera_pose(p: DisplayPoint, angle: Angle) -> Orbit {
    let position_m = p.position_m;
    let up = position_m.normalize();
    let east = DVec3::Y.cross(up).normalize();
    let north = up.cross(east);
    let side = -14. * north + 1.8 * up;
    let eye = match angle {
        // Preserve the original evaluation order for the comparison poses.
        Angle::Side => position_m - 14. * north + 1.8 * up,
        // Inspect the crest and the near flank at one fifth of the tracking range.
        Angle::Detail => position_m + DQuat::from_axis_angle(up, 25_f64.to_radians()) * side * 0.2,
        Angle::Wide => position_m + 10. * side,
        Angle::Trail => position_m + 50. * side,
        Angle::Oblique => position_m + DQuat::from_axis_angle(up, 45_f64.to_radians()) * side,
        Angle::Downstream => position_m - side.length() * Shock::new(p.into(), effects::SHOCK).nose,
        Angle::Axial => {
            let forward = Shock::new(p.into(), effects::SHOCK).nose;
            let lateral = forward.cross(up).try_normalize().unwrap_or(east);
            let (sin, cos) = 2_f64.to_radians().sin_cos();
            position_m + side.length() * (cos * forward + sin * lateral)
        }
    };
    let mut orbit = Orbit::from_degrees(
        eye.x.atan2(eye.z).to_degrees(),
        eye.y.atan2(eye.x.hypot(eye.z)).to_degrees(),
        eye.length() - RADIUS_M,
    );
    // Leave room above and west of the body for the wake.
    let line = match angle {
        Angle::Detail | Angle::Axial | Angle::Downstream => position_m - eye,
        _ => position_m - eye - 1.5 * east + up,
    };
    orbit.orientation = Some(
        Transform::IDENTITY
            .looking_to(line.as_vec3(), up.as_vec3())
            .rotation,
    );
    orbit
}

fn follow(
    view: Res<MeteorView>,
    clock: Res<SimulationClock>,
    time: Res<Time<Fixed>>,
    mut orbit: ResMut<Orbit>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    mut windows: Query<&mut Window>,
) {
    let entry = clock.entry().unwrap();
    let p = entry.point(entry.time(time.overstep_fraction_f64()));
    *orbit = camera_pose(p, view.angle);
    camera.rotation = orbit.orientation.unwrap();
    if let Ok(mut window) = windows.single_mut() {
        let mode = if entry.is_live() { "Live" } else { "Replay" };
        let status = match p.event {
            Some(apsinaut_physics::meteor_entry::Event::SphereCrossing) => "Sphere crossing",
            Some(_) => "End",
            None => "Entry",
        };
        window.title = format!(
            "Apsinaut · {mode} {}× · {status} +{:.3} s · {:.1} m · q {:.3} MPa · surface {:.0} K · core {:.0} K · {:.2} kg · [ / ] ±1 s · R reset · P pause",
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
    #[uniform(4)]
    shape: Vec4,
}

impl Material for Meteor {
    fn vertex_shader() -> ShaderRef {
        "shaders/meteor.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/meteor.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        if self.axis.w > 0. {
            AlphaMode::Add
        } else {
            AlphaMode::Opaque
        }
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
    for (mesh, layer) in [(rock_mesh(), 0.), (Mesh::from(Rectangle::new(2., 2.)), 1.)] {
        let mut entity = commands.spawn((
            NoFrustumCulling,
            RenderLayers::layer(0).with(1),
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(materials.add(Meteor {
                head: Vec4::ZERO,
                axis: Vec3::X.extend(layer),
                shape: Vec4::ZERO,
                surface: Vec4::ZERO,
                sun: Vec4::ZERO,
            })),
        ));
        if layer == 0. {
            entity.insert((MeteorSource, AtmosphericEffects::default()));
        }
    }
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
        let point = entry.point(t);
        let mut config = effects::METEOR;
        config.gain = view.gas_scale;
        if !matches!(view.layer, Layer::Combined | Layer::Gas) {
            config.shock = None;
        }
        if !matches!(view.layer, Layer::Combined | Layer::Wake) {
            config.wake = None;
        }
        *source = if point.height_m <= point.radius_m {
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
    parts: Query<&MeshMaterial3d<Meteor>>,
    mut materials: ResMut<Assets<Meteor>>,
) {
    let entry = clock.entry().unwrap();
    let t = entry.time(time.overstep_fraction_f64());
    let p = entry.point(t);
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
    for handle in &parts {
        let mut material = materials.get_mut(handle).unwrap();
        material.head = head;
        material.axis = shock.nose.as_vec3().extend(material.axis.w);
        material.shape = Vec4::new(
            f32::from(p.height_m <= p.radius_m),
            shock.visibility as f32,
            0.,
            0.,
        );
        material.surface = light.surface.extend(f32::from(rock));
        material.sun = sun;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::entry::Timeline;
    use apsinaut_physics::meteor_entry::ThermalModel;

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
