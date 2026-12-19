//! Shared camera-relative geometry and lighting for terrain and sky.
use crate::{
    body::{Body, SurfaceState},
    celestial::SkyState,
    view::Orbit,
};
use bevy::{math::DVec3, prelude::*, render::storage::ShaderBuffer};

// IAU 2015 Resolution B3 nominal photospheric radius.
const SUN_RADIUS_M: f64 = 695_700_000.;

pub struct LightingPlugin;

impl Plugin for LightingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Lighting>()
            .add_systems(PostUpdate, upload);
    }
}

#[derive(Resource)]
pub struct Lighting(pub Handle<ShaderBuffer>);

type SkyBuffer = [[f32; 4]; 11];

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
                .add(ShaderBuffer::new(data.to_vec(), default())),
        )
    }
}

/// Matches Sky in lighting.wesl. Distances are in active reference radii.
/// Compute parallax in f64 before packing camera-relative quantities.
fn geometry(body: &Body, sky: &SkyState, eye_m: DVec3) -> SkyBuffer {
    let to_sun = sky.sun_m - eye_m;
    let other = body.companion();
    let sphere = |p, r: f64| {
        body.render_position(p)
            .extend((r / body.radius_m) as f32)
            .to_array()
    };
    let axis = |v: DVec3| v.as_vec3().extend(0.).to_array();
    let basis = sky.companion_rotation;
    [
        sky.sun_m
            .normalize()
            .as_vec3()
            .extend(if sky.studio { 0. } else { 1. })
            .to_array(),
        sphere(sky.sun_m, SUN_RADIUS_M),
        sphere(sky.companion_m, other.radius_m),
        to_sun
            .normalize()
            .as_vec3()
            .extend((SUN_RADIUS_M / to_sun.length()) as f32)
            .to_array(),
        sphere(sky.companion_m - eye_m, other.radius_m),
        axis(basis.x_axis),
        axis(basis.y_axis),
        axis(basis.z_axis),
        axis(sky.fixed_to_inertial.x_axis),
        axis(sky.fixed_to_inertial.y_axis),
        axis(sky.fixed_to_inertial.z_axis),
    ]
}

fn upload(
    body: Res<Body>,
    orbit: Res<Orbit>,
    surface: Res<SurfaceState>,
    sky: Res<SkyState>,
    light: Res<Lighting>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut previous: Local<Option<SkyBuffer>>,
) {
    let data = geometry(&body, &sky, orbit.observer_m(&body, &surface));
    if *previous == Some(data) {
        return;
    }
    let mut buffer = buffers.get_mut(&light.0).unwrap();
    buffer.clear();
    buffer.extend_from_slice(&data);
    *previous = Some(data);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{celestial::CelestialPlugin, simulation::SimulationClock};
    use apsinaut_physics::BodyId;

    #[test]
    fn geometry_preserves_physical_scale_and_parallax_from_both_worlds() {
        for body in [crate::earth::BODY, crate::moon::BODY] {
            let mut app = App::new();
            app.insert_resource(body)
                .insert_resource(SimulationClock::at(body.start_utc, true).unwrap())
                .add_plugins(CelestialPlugin {
                    studio: false,
                    interactive: false,
                });
            let system = *app.world().resource::<SimulationClock>().current();
            let sky = app.world().resource::<SkyState>();
            let frame = body.frame.rotation(system.seconds());
            let other = body.companion();
            let xyz = |v| Vec4::from_array(v).truncate().as_dvec3();
            for eye in [
                Orbit::home(&body).eye_m(&body),
                body.position_m(2., 0.8, 1.8),
            ] {
                let data = geometry(&body, sky, eye);
                let observer = system.state(body.frame.body()).position_m + frame.transpose() * eye;
                let companion = system.state(other.frame.body()).position_m - observer;
                let solar = system.state(BodyId::Sun).position_m - observer;
                // Packed f32 coordinates at lunar distance resolve tens of
                // meters. A 1e-7 rad direction error is below 0.003 telescope px.
                assert!((xyz(data[4]) * body.radius_m).distance(frame * companion) < 50.);
                assert!(xyz(data[3]).angle_between(frame * solar) < 1e-7);
                let moon_or_earth = f64::from(data[4][3]) / xyz(data[4]).length();
                assert!((moon_or_earth - other.radius_m / companion.length()).abs() < 1e-8);
                assert!((f64::from(data[3][3]) - SUN_RADIUS_M / solar.length()).abs() < 1e-8);
                assert_eq!(data[0][3], 1.);
                // Within one f32 ulp per basis component, independent of eye position.
                let fixed = frame * other.frame.rotation(system.seconds()).transpose();
                assert!(xyz(data[5]).distance(fixed.x_axis) < 1e-7);
            }
            app.world_mut().resource_mut::<SkyState>().studio = true;
            let studio = app.world().resource::<SkyState>();
            assert_eq!(geometry(&body, studio, DVec3::ZERO)[0][3], 0.);
            assert_eq!(system, *app.world().resource::<SimulationClock>().current());
        }
    }
}
