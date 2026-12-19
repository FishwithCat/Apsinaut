//! One GPU buffer for terrain and sky. Time changes don't invalidate LOD.
use crate::celestial::SunState;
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

// Body-fixed unit direction. W selects natural light or studio lighting.
fn directions(sun: &SunState) -> [[f32; 4]; 1] {
    if sun.studio {
        return [[0.; 4]];
    }
    [sun.body_fixed.as_vec3().extend(1.).to_array()]
}

fn upload(
    sun: Res<SunState>,
    light: Res<Lighting>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut previous: Local<Option<[[f32; 4]; 1]>>,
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
    fn shared_light_uses_earth_fixed_axes() {
        let mut app = App::new();
        app.insert_resource(crate::earth::BODY)
            .insert_resource(SimulationClock::at("2026-03-19T22:47:00Z", true).unwrap())
            .add_plugins(CelestialPlugin {
                studio: false,
                interactive: false,
            });
        let mut sun = app.world_mut().resource_mut::<SunState>();
        let [v] = directions(&sun);
        assert_eq!(Vec4::from_array(v).truncate(), sun.body_fixed.as_vec3());
        assert_eq!(v[3], 1.);
        sun.studio = true;
        assert_eq!(directions(&sun)[0][3], 0.);
    }
}
