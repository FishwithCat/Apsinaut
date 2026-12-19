//! Shared camera-relative geometry and lighting for every registered renderer.
mod exposure;
use crate::{
    body::{BODIES, Body, SurfaceState},
    celestial::SkyState,
    view::Orbit,
};
use bevy::{math::DVec3, prelude::*, render::storage::ShaderBuffer};
use std::f64::consts::TAU;

pub struct LightingPlugin;

impl Plugin for LightingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Lighting>()
            .add_systems(PostUpdate, upload)
            .add_systems(
                PostUpdate,
                exposure::expose.run_if(not(resource_exists::<crate::meteor::MeteorView>)),
            );
    }
}

#[derive(Resource)]
pub struct Lighting(pub Handle<ShaderBuffer>);

impl FromWorld for Lighting {
    fn from_world(world: &mut World) -> Self {
        let data = geometry(
            world.resource::<Body>(),
            world.resource::<SkyState>(),
            DVec3::ZERO,
        );
        Self(
            world
                .resource_mut::<Assets<ShaderBuffer>>()
                .add(ShaderBuffer::new(data, default())),
        )
    }
}

// Match Sky and Instance in lighting.wesl. All lengths use active reference
// radii. Reduce animation angles in f64 to preserve short changes far from J2000.
fn geometry(body: &Body, sky: &SkyState, eye_m: DVec3) -> Vec<[f32; 4]> {
    let axis = |v: DVec3| v.as_vec3().extend(0.).to_array();
    let basis = sky.fixed_to_inertial;
    let phase = |period: f64| (TAU * sky.seconds.rem_euclid(period) / period) as f32;
    // Synthetic auroral activity in [0, 1]. A 90-minute pulse rides on
    // a six-hour cycle so hour jumps do not repeat the same oval.
    let activity = 0.5 - 0.32 * phase(21_600.).sin() + 0.18 * phase(5400.).sin();
    let mut data = Vec::with_capacity(5 + 5 * BODIES.len());
    data.extend([
        sky.light_m()
            .normalize_or_zero()
            .as_vec3()
            .extend(if sky.studio { 0. } else { 1. })
            .to_array(),
        [
            sky.active as f32,
            sky.source as f32,
            phase(120.),
            phase(3600.),
        ],
        basis.x_axis.as_vec3().extend(activity).to_array(),
        basis
            .y_axis
            .as_vec3()
            .extend(exposure::solar_radiance(sky) as f32)
            .to_array(),
        basis
            .z_axis
            .as_vec3()
            .extend(exposure::NIGHT_GAIN.recip() as f32)
            .to_array(),
    ]);
    for (entry, pose) in BODIES.iter().zip(&sky.poses) {
        let basis = pose.basis;
        data.extend([
            body.render_position(pose.center_m)
                .extend((entry.radius_m / body.radius_m) as f32)
                .to_array(),
            body.render_position(pose.center_m - eye_m)
                .extend(if entry.atmosphere { 1. } else { 0. })
                .to_array(),
            axis(basis.x_axis),
            axis(basis.y_axis),
            axis(basis.z_axis),
        ]);
    }
    data
}

fn upload(
    body: Res<Body>,
    orbit: Res<Orbit>,
    surface: Res<SurfaceState>,
    sky: Res<SkyState>,
    light: Res<Lighting>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut previous: Local<Vec<[f32; 4]>>,
) {
    if !sky.is_changed() && !orbit.is_changed() && !surface.is_changed() {
        return;
    }
    let data = geometry(&body, &sky, orbit.observer_m(&body, &surface));
    if *previous == data {
        return;
    }
    let mut buffer = buffers.get_mut(&light.0).unwrap();
    buffer.clear();
    buffer.extend_from_slice(&data);
    *previous = data;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{celestial::CelestialPlugin, simulation::SimulationClock};

    #[test]
    fn geometry_preserves_scale_parallax_and_rotation_in_every_scene() {
        for body in BODIES {
            let mut app = App::new();
            app.insert_resource(*body)
                .insert_resource(SimulationClock::at(body.start_utc, true).unwrap())
                .add_plugins(CelestialPlugin {
                    studio: false,
                    interactive: false,
                });
            let system = *app.world().resource::<SimulationClock>().current();
            let sky = app.world().resource::<SkyState>();
            let fixed = sky.fixed_to_inertial.transpose();
            let xyz = |v| Vec4::from_array(v).truncate().as_dvec3();
            assert_eq!(BODIES[sky.active].id, body.id);
            assert!(BODIES[sky.source].is_star());
            for eye in [Orbit::home(body).eye_m(body), body.position_m(2., 0.8, 1.8)] {
                let data = geometry(body, sky, eye);
                assert_eq!(data.len(), 5 + 5 * BODIES.len());
                assert!(data.iter().flatten().all(|x| x.is_finite()));
                assert_eq!(data[0][3], 1.);
                let observer = system.state(body.id).position_m + fixed.transpose() * eye;
                for (i, other) in body.targets() {
                    let packed = &data[5 + 5 * i..];
                    let relative = fixed * (system.state(other.id).position_m - observer);
                    let position = xyz(packed[1]) * body.radius_m;
                    // One f32 relative rounding step over lunar to AU distances.
                    assert!(position.distance(relative) < relative.length() * 1e-7);
                    // 1e-7 rad is <0.003 pixels at 1.6 degrees vertical FOV.
                    assert!(position.angle_between(relative) < 1e-7);
                    let radius = f64::from(packed[0][3]) / xyz(packed[1]).length();
                    assert!((radius - other.radius_m / relative.length()).abs() < 1e-8);
                    let rotation = fixed * (other.rotation)(system.seconds()).transpose();
                    // Within one f32 ulp for each basis component.
                    assert!(xyz(packed[2]).distance(rotation.x_axis) < 1e-7);
                }
            }
            app.world_mut().resource_mut::<SkyState>().studio = true;
            let studio = app.world().resource::<SkyState>();
            assert_eq!(geometry(body, studio, DVec3::ZERO)[0][3], 0.);
            assert_eq!(system, *app.world().resource::<SimulationClock>().current());
        }
    }
}
