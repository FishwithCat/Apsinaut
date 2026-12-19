//! One immutable low-resolution mesh per non-active solid body.
use crate::{
    body::{BODIES, Body, RenderSurface, Renderer},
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
            .add_systems(Startup, spawn)
            .add_systems(Update, visibility.in_set(RenderSurface));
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

#[derive(Component)]
struct Distant(apsinaut_physics::BodyId);

fn visibility(active: Res<Body>, mut globes: Query<(&Distant, &mut Visibility)>) {
    if active.is_changed() {
        for (globe, mut visibility) in &mut globes {
            *visibility = if globe.0 == active.id {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
        }
    }
}

fn spawn(
    mut commands: Commands,
    light: Res<Lighting>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<DistantTerrain>>,
) {
    for (slot, body) in BODIES.iter().enumerate() {
        if let Renderer::Terrain { globe, .. } = body.renderer {
            commands.spawn((
                Distant(body.id),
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
