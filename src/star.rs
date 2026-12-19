//! Opaque faceted photospheres and additive outer coronas.
use crate::{
    body::{BODIES, Body, RenderSurface, Renderer, SurfaceState},
    lighting::Lighting,
};
use bevy::{
    camera::visibility::NoFrustumCulling,
    prelude::*,
    reflect::TypePath,
    render::{render_resource::AsBindGroup, storage::ShaderBuffer},
    shader::ShaderRef,
};

#[derive(Clone, Copy)]
pub struct StarStyle {
    /// Linear RGB and dimensionless activity amplitude.
    pub tint: [f32; 3],
    pub activity: f32,
}

pub struct StarPlugin;
impl Plugin for StarPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            MaterialPlugin::<Photosphere>::default(),
            MaterialPlugin::<Corona>::default(),
        ))
        .add_systems(Startup, spawn)
        .add_systems(Update, status.in_set(RenderSurface));
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct Photosphere {
    #[uniform(0)]
    slot: u32,
    #[uniform(1)]
    style: Vec4,
    #[storage(2, read_only)]
    lighting: Handle<ShaderBuffer>,
}

impl Material for Photosphere {
    fn vertex_shader() -> ShaderRef {
        "shaders/star.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/star.wesl".into()
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct Corona {
    #[uniform(0)]
    slot: u32,
    #[uniform(1)]
    style: Vec4,
    #[storage(2, read_only)]
    lighting: Handle<ShaderBuffer>,
}

impl Material for Corona {
    fn vertex_shader() -> ShaderRef {
        "shaders/corona.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/corona.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }
}

fn status(active: Res<Body>, mut surface: ResMut<SurfaceState>) {
    if active.is_changed() && active.is_star() {
        surface.status = "Photosphere";
    }
}

fn spawn(
    mut commands: Commands,
    light: Res<Lighting>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut stars: ResMut<Assets<Photosphere>>,
    mut coronas: ResMut<Assets<Corona>>,
) {
    let disk = meshes.add(photosphere());
    let halo = meshes.add(Rectangle::new(2., 2.));
    for (slot, entry) in BODIES.iter().enumerate() {
        let Renderer::Star(config) = entry.renderer else {
            continue;
        };
        let style = Vec3::from_array(config.tint).extend(config.activity);
        let slot = slot as u32;
        commands.spawn((
            NoFrustumCulling,
            Mesh3d(disk.clone()),
            MeshMaterial3d(stars.add(Photosphere {
                slot,
                style,
                lighting: light.0.clone(),
            })),
        ));
        commands.spawn((
            NoFrustumCulling,
            Mesh3d(halo.clone()),
            MeshMaterial3d(coronas.add(Corona {
                slot,
                style,
                lighting: light.0.clone(),
            })),
        ));
    }
}

// Procedural active regions fixed in stellar coordinates, expressed in unit
// radii. Precompute the spot mask per triangle, independent of the camera.
fn spots(n: Vec3) -> f32 {
    let mut distance = 2_f32;
    for i in 0..9 {
        let angle = i as f32 * 2.4;
        let lat = (angle * 1.31 + 0.4).sin() * 0.48;
        let anchor = Vec3::new(angle.sin() * lat.cos(), lat.sin(), angle.cos() * lat.cos());
        let tangent = Vec3::Y.cross(anchor).normalize();
        let radius = 0.042 + 0.031 * (0.5 + 0.5 * (angle * 2.3).cos());
        for (offset, size) in [(0., 1.), (0.105, 0.55), (-0.076, 0.37)] {
            let center =
                (anchor + tangent * offset + Vec3::Y * (offset * angle.cos() * 0.5)).normalize();
            distance = distance.min(n.distance(center) / (radius * size));
        }
    }
    distance
}

fn photosphere() -> Mesh {
    let mut mesh = Sphere::new(1.).mesh().ico(31).unwrap();
    mesh.duplicate_vertices();
    mesh.compute_flat_normals();
    let normals = mesh
        .attribute(Mesh::ATTRIBUTE_NORMAL)
        .unwrap()
        .as_float3()
        .unwrap();
    // Identical attributes at all three corners keep the cells flat.
    let uv: Vec<_> = normals
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|tri| {
            let mask = spots(Vec3::from_array(tri[0]));
            [[mask, 0.]; 3]
        })
        .collect();
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    mesh
}
