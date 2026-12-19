//! One immutable low-resolution mesh per non-active solid body.
use crate::{
    body::{BODIES, Body, Renderer},
    lighting::Lighting,
};
use bevy::{
    camera::visibility::NoFrustumCulling,
    prelude::*,
    reflect::TypePath,
    render::{render_resource::AsBindGroup, storage::ShaderBuffer},
    shader::ShaderRef,
};

pub struct DistantTerrainPlugin;
impl Plugin for DistantTerrainPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<DistantTerrain>::default())
            .add_systems(Startup, spawn);
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct DistantTerrain {
    #[uniform(0)]
    slot: u32,
    #[storage(2, read_only)]
    lighting: Handle<ShaderBuffer>,
}

impl Material for DistantTerrain {
    fn vertex_shader() -> ShaderRef {
        "shaders/distant.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/distant.wesl".into()
    }
}

fn spawn(
    active: Res<Body>,
    mut commands: Commands,
    light: Res<Lighting>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<DistantTerrain>>,
) {
    for (slot, body) in BODIES.iter().enumerate() {
        if body.id == active.id {
            continue;
        }
        if let Renderer::Terrain { globe, .. } = body.renderer {
            commands.spawn((
                NoFrustumCulling,
                Mesh3d(meshes.add(super::lod::distant_mesh(*body, globe))),
                MeshMaterial3d(materials.add(DistantTerrain {
                    slot: slot as u32,
                    lighting: light.0.clone(),
                })),
            ));
        }
    }
}
