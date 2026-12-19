//! Side-on camera and emissive wake for Earth entry. Simulation and replay
//! feed identical display points. Camera corrections never reach the solver.
use crate::{
    body::{RenderSurface, SurfaceState},
    celestial::sample_sky,
    earth::{BODY, RADIUS_M},
    simulation::{SimulationClock, entry::DisplayPoint},
    view::{self, Orbit},
};
use bevy::{
    camera::visibility::NoFrustumCulling, math::DVec3, prelude::*, reflect::TypePath,
    render::render_resource::AsBindGroup, shader::ShaderRef,
};

pub struct MeteorPlugin;

impl Plugin for MeteorPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<Meteor>::default())
            .add_systems(Startup, spawn)
            .add_systems(
                Update,
                follow
                    .after(sample_sky)
                    .after(view::navigate)
                    .before(RenderSurface),
            )
            .add_systems(Update, draw.after(RenderSurface))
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

fn camera_pose(position_m: DVec3) -> Orbit {
    let up = position_m.normalize();
    let east = DVec3::Y.cross(up).normalize();
    let north = up.cross(east);
    let eye = position_m - 14. * north + 1.8 * up;
    let mut orbit = Orbit::from_degrees(
        eye.x.atan2(eye.z).to_degrees(),
        eye.y.atan2(eye.x.hypot(eye.z)).to_degrees(),
        eye.length() - RADIUS_M,
    );
    // Leave room above and west of the body for the wake.
    let line = position_m - eye - 1.5 * east + up;
    orbit.orientation = Some(
        Transform::IDENTITY
            .looking_to(line.as_vec3(), up.as_vec3())
            .rotation,
    );
    orbit
}

fn follow(
    clock: Res<SimulationClock>,
    time: Res<Time<Fixed>>,
    mut orbit: ResMut<Orbit>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    mut windows: Query<&mut Window>,
) {
    let entry = clock.entry().unwrap();
    let p = entry.point(entry.time(time.overstep_fraction_f64()));
    *orbit = camera_pose(p.position_m);
    camera.rotation = orbit.orientation.unwrap();
    if let Ok(mut window) = windows.single_mut() {
        let mode = if entry.is_live() { "Live" } else { "Replay" };
        let status = match p.event {
            Some(apsinaut_physics::meteor_entry::Event::SphereCrossing) => "Sphere crossing",
            Some(_) => "End",
            None => "Entry",
        };
        window.title = format!(
            "Apsinaut · {mode} {}× · {status} +{:.3} s · {:.1} m · q {:.3} MPa · {:.0} K · {:.2} kg · [ / ] ±1 s · R reset · P pause",
            clock.rate(),
            p.elapsed_s,
            p.height_m,
            p.pressure_pa / 1e6,
            p.temperature_k,
            p.mass_kg,
        );
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct Meteor {
    #[uniform(0)]
    head: Vec4,
    #[uniform(1)]
    wake: Vec4,
    #[uniform(2)]
    heat: Vec4,
}

impl Material for Meteor {
    fn vertex_shader() -> ShaderRef {
        "shaders/meteor.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/meteor.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        if self.wake.w > 0. {
            AlphaMode::Add
        } else {
            AlphaMode::Opaque
        }
    }
}

fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Meteor>>,
) {
    let mut rock = Sphere::new(1.).mesh().ico(1).unwrap();
    rock.duplicate_vertices();
    rock.compute_flat_normals();
    for (mesh, layer) in [(rock, 0.), (Mesh::from(Rectangle::new(2., 2.)), 1.)] {
        commands.spawn((
            NoFrustumCulling,
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(materials.add(Meteor {
                head: Vec4::ZERO,
                wake: Vec3::ZERO.extend(layer),
                heat: Vec4::ZERO,
            })),
        ));
    }
}

fn relative_head(p: DisplayPoint, eye: DVec3) -> Vec4 {
    BODY.render_position(p.position_m - eye)
        .extend((p.radius_m / RADIUS_M) as f32)
}

fn draw(
    clock: Res<SimulationClock>,
    time: Res<Time<Fixed>>,
    orbit: Res<Orbit>,
    surface: Res<SurfaceState>,
    mut materials: ResMut<Assets<Meteor>>,
) {
    let entry = clock.entry().unwrap();
    let t = entry.time(time.overstep_fraction_f64());
    let p = entry.point(t);
    let head = relative_head(p, orbit.observer_m(&BODY, &surface));
    // A short chord through past Earth-fixed positions. Cap it at 16 m in
    // this close view. Seeking or pausing never leaves screen-space history.
    let past = entry.point(t - 0.08);
    let trail = (past.position_m - p.position_m).clamp_length_max(16.);
    let heat = Vec4::new(
        ((p.temperature_k - 800.) / 1200.).clamp(0., 1.) as f32,
        (p.flux_w_m2 / 1e9).sqrt().min(1.) as f32,
        t as f32,
        f32::from(p.height_m <= p.radius_m),
    );
    for (_, material) in materials.iter_mut() {
        material.head = head;
        material.wake = BODY.render_position(trail).extend(material.wake.w);
        material.heat = heat;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::entry::Timeline;

    #[test]
    fn shifting_the_eye_preserves_submeter_detail_at_all_three_poses() {
        let replay = Timeline::new(false);
        let mut max_error = 0_f64;
        for time in replay.capture_times() {
            let p = replay.point(time);
            let orbit = camera_pose(p.position_m);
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
