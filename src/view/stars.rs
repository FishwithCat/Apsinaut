//! Unresolved background stars in J2000, independent of solar-system meshes.
use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::NoFrustumCulling,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
    reflect::TypePath,
    render::{render_resource::AsBindGroup, storage::ShaderBuffer},
    shader::ShaderRef,
};
use std::f32::consts::{PI, TAU};

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub(super) struct Stars {
    #[storage(2, read_only)]
    lighting: Handle<ShaderBuffer>,
}

impl Material for Stars {
    fn vertex_shader() -> ShaderRef {
        "shaders/stars.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/stars.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }
}

pub(super) fn spawn(
    mut commands: Commands,
    lighting: Res<crate::lighting::Lighting>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Stars>>,
) {
    commands.spawn((
        NoFrustumCulling,
        Mesh3d(meshes.add(star_mesh())),
        MeshMaterial3d(materials.add(Stars {
            lighting: lighting.0.clone(),
        })),
    ));
}

fn star_mesh() -> Mesh {
    // See tools/build_sky.py. One indexed quad per peak, expanded in clip
    // space so its pixel footprint is independent of direction and zoom.
    let records = include_bytes!("../../assets/sky/stars.bin")
        .as_chunks::<8>()
        .0;
    let mut directions = Vec::with_capacity(4 * records.len());
    let mut colors = Vec::with_capacity(4 * records.len());
    let mut corners = Vec::with_capacity(4 * records.len());
    let mut indices = Vec::with_capacity(6 * records.len());
    for &[u0, u1, v0, v1, r, g, b, halo] in records {
        let u = f32::from(u16::from_le_bytes([u0, u1])) / 65535.;
        let v = f32::from(u16::from_le_bytes([v0, v1])) / 65535.;
        // Right ascension increases leftward. +Z points to celestial north.
        let (sin_ra, cos_ra) = ((0.5 - u) * TAU).sin_cos();
        let (sin_dec, cos_dec) = ((0.5 - v) * PI).sin_cos();
        let [red, green, blue] = [r, g, b].map(|c| (f32::from(c) / 255.).powi(2));
        let i = directions.len() as u32;
        directions.extend([[cos_dec * cos_ra, cos_dec * sin_ra, sin_dec]; 4]);
        colors.extend([[red, green, blue, f32::from(halo) / 255.]; 4]);
        corners.extend([[-1_f32, -1.], [1., -1.], [1., 1.], [-1., 1.]]);
        indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, directions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, corners)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}
