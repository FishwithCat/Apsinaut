//! One GPU buffer for all three materials. Time changes don't invalidate LOD.
use crate::{celestial::SunState, earth::launch_frame};
use bevy::{prelude::*, render::storage::ShaderBuffer};

pub struct LightingPlugin;

impl Plugin for LightingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Lighting>()
            .add_systems(PostUpdate, upload);
    }
}

#[derive(Resource)]
pub struct Lighting(pub Handle<ShaderBuffer>);

impl FromWorld for Lighting {
    fn from_world(world: &mut World) -> Self {
        let data = directions(world.resource::<SunState>());
        Self(
            world
                .resource_mut::<Assets<ShaderBuffer>>()
                .add(ShaderBuffer::new(data.to_vec(), default())),
        )
    }
}

// Match SolarLight in atmosphere.wesl. Rotate in f64 before narrowing.
// Directions have no translation, even when the render origin moves.
fn directions(sun: &SunState) -> [[f32; 4]; 2] {
    if sun.studio {
        return [[0.; 4]; 2];
    }
    let local = launch_frame().transpose() * sun.earth_fixed;
    [sun.earth_fixed, local].map(|v| v.as_vec3().extend(1.).to_array())
}

fn upload(
    sun: Res<SunState>,
    light: Res<Lighting>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut previous: Local<Option<[[f32; 4]; 2]>>,
) {
    if !sun.is_changed() {
        return;
    }
    let data = directions(&sun);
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
    use crate::celestial::{CelestialPlugin, SimulationClock};

    #[test]
    fn launch_and_globe_share_the_same_sun() {
        let mut app = App::new();
        app.insert_resource(SimulationClock::at("2026-03-19T22:47:00Z", true).unwrap())
            .add_plugins(CelestialPlugin {
                studio: false,
                interactive: false,
            });
        let [globe, launch] = directions(app.world().resource::<SunState>());
        let unpack = |v| Vec4::from_array(v).truncate().as_dvec3();
        let local = unpack(launch);
        // Two f32 vector conversions introduce less than 2e-7 unit error.
        assert!((launch_frame() * local).distance(unpack(globe)) < 2e-7);
        // At equinox sunrise the Sun is within 2 degrees of due east.
        assert!(local.angle_between(bevy::math::DVec3::X) < 2_f64.to_radians());
    }
}
