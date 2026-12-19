//! Each source owns its additive draws. Only the immutable cap mesh is shared.
use super::{AtmosphericEffects, shock};
use crate::{body::RenderSurface, view::RenderOrigin};
use bevy::{
    camera::visibility::{NoFrustumCulling, RenderLayers},
    math::DVec3,
    prelude::*,
    reflect::TypePath,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};

pub struct AtmosphericEffectsPlugin;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct DrawAtmosphericEffects;

impl Plugin for AtmosphericEffectsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<Gas>::default())
            .add_observer(attach)
            .add_observer(detach)
            .add_systems(
                Update,
                draw.in_set(DrawAtmosphericEffects).after(RenderSurface),
            );
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone, Default)]
struct Gas {
    #[uniform(0)]
    head: Vec4,
    #[uniform(1)]
    axis: Vec4,
    #[uniform(2)]
    light: Vec4,
    #[uniform(3)]
    shape: Vec4,
}

impl Material for Gas {
    fn vertex_shader() -> ShaderRef {
        "shaders/atmospheric_effects.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        Self::vertex_shader()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }
}

#[derive(Component)]
enum Part {
    Shock,
    Wake,
}

fn attach(
    source: On<Add<AtmosphericEffects>>,
    mut commands: Commands,
    layers: Query<&RenderLayers>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Gas>>,
    mut cap: Local<Option<Handle<Mesh>>>,
) {
    let cap = cap.get_or_insert_with(|| meshes.add(shock::mesh()));
    let layers = layers.get(source.entity).cloned().unwrap_or_default();
    for (part, handle) in [
        (Part::Shock, cap.clone()),
        (Part::Wake, meshes.add(Rectangle::default())),
    ] {
        commands.spawn((
            ChildOf(source.entity),
            part,
            NoFrustumCulling,
            layers.clone(),
            Mesh3d(handle),
            MeshMaterial3d(materials.add(Gas::default())),
            Visibility::Hidden,
        ));
    }
}

fn detach(
    source: On<Remove<AtmosphericEffects>>,
    children: Query<&Children>,
    parts: Query<(), With<Part>>,
    mut commands: Commands,
) {
    if let Ok(children) = children.get(source.entity) {
        for child in children.iter().filter(|child| parts.contains(*child)) {
            commands.entity(child).try_despawn();
        }
    }
}

type DrawPart<'a> = (
    &'a ChildOf,
    &'a Part,
    &'a Mesh3d,
    &'a MeshMaterial3d<Gas>,
    &'a mut Visibility,
);

fn draw(
    origin: RenderOrigin,
    sources: Query<Ref<AtmosphericEffects>>,
    mut parts: Query<DrawPart>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Gas>>,
    mut last_eye: Local<Option<DVec3>>,
) {
    let eye = origin.position_m();
    let body = &origin.body;
    let moved = last_eye.replace(eye) != Some(eye) || body.is_changed();
    for (parent, part, mesh, material, mut visibility) in &mut parts {
        let Ok(source) = sources.get(parent.parent()) else {
            continue;
        };
        if !moved && !source.is_changed() {
            continue;
        }
        *visibility = Visibility::Hidden;
        match part {
            Part::Shock => {
                let Some((shock, light)) = &source.cap else {
                    continue;
                };
                let mut gas = materials.get_mut(material).unwrap();
                gas.head = source.head.relative_head(body, eye);
                gas.axis = shock.nose.as_vec3().extend(0.);
                gas.light = light.extend(0.);
                gas.shape = Vec4::new(shock.gap_r as f32, shock.thickness_r as f32, 0., 0.);
            }
            Part::Wake => {
                let Some(wake) = &source.wake else { continue };
                let Some(geometry) = wake.mesh(source.head, eye, body) else {
                    continue;
                };
                *meshes.get_mut(mesh).unwrap() = geometry;
                materials.get_mut(material).unwrap().light.w = source.gain;
            }
        }
        *visibility = Visibility::Inherited;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        atmospheric_effects::{
            AtmosphericSample, EffectConfig, FlightHistory, WakeConfig, WakeLight,
        },
        body::SurfaceState,
        earth::BODY,
        meteor::effects::{METEOR, WAKE},
        view::Orbit,
    };

    // Synthetic straight flight, no meteor solver, camera or global clock.
    struct Track(AtmosphericSample);

    impl FlightHistory for Track {
        fn sample(&self, seconds: f64) -> AtmosphericSample {
            let elapsed_s = seconds.clamp(0., 0.02);
            AtmosphericSample {
                elapsed_s,
                position_m: self.0.position_m
                    + self.0.air_relative_velocity_m_s * (elapsed_s - 0.02),
                ..self.0
            }
        }

        fn segments(
            &self,
            start_s: f64,
            end_s: f64,
        ) -> impl Iterator<Item = (usize, AtmosphericSample, AtmosphericSample)> + '_ {
            (start_s < 0.02 && end_s > 0.)
                .then(|| (0, self.sample(0.), self.sample(0.02)))
                .into_iter()
        }
    }

    fn track() -> Track {
        Track(AtmosphericSample {
            position_m: BODY.position_m(0., 0., 50_000.),
            air_relative_velocity_m_s: DVec3::X * 7800.,
            density_kg_m3: 0.001,
            radius_m: 2.,
            head_power_w: 10e6,
            wake_power_w: 20e6,
            ..default()
        })
    }

    #[test]
    fn non_ablating_flight_can_extend_the_glow_and_disable_grains() {
        let mut flight = track();
        let settings = WakeConfig {
            glow_m: 60.,
            speed_m_s: 7800.,
            grains: false,
            ..WAKE
        };
        let head = flight.sample(0.02);
        let length = |config| WakeLight::display_length_m(&flight, head, config);
        // With constant power and no mass loss only the drag glow contributes.
        // Allow 1e-12 m for 64 log samples and the inverse exponential.
        assert!((length(settings) - 60. * 20. / 32.5).abs() < 1e-12);
        assert!(length(WAKE) < 3.);
        flight.0.mass_loss_rate_kg_s = 1.;
        flight.0.loss_proxy_w = 20e6;
        flight.0.ejecta_power_w = 10e6;
        let gas = WakeLight::sample(&flight, 0.02, settings);
        let dust = WakeLight::sample(&flight, 0.02, WAKE);
        assert_eq!(gas.grains, 0);
        assert!(gas.power_w > 0. && dust.grains > 0);
        assert_eq!(gas.parcels, dust.parcels - dust.grains);
    }

    fn parts(world: &World, owner: Entity) -> [Entity; 2] {
        let children = world.get::<Children>(owner).unwrap();
        let find = |cap| {
            children
                .iter()
                .find(|&id| matches!(world.get::<Part>(id), Some(Part::Shock)) == cap)
                .unwrap()
        };
        [find(true), find(false)]
    }

    fn gas(world: &World, id: Entity) -> &Gas {
        let handle = world.get::<MeshMaterial3d<Gas>>(id).unwrap();
        world.resource::<Assets<Gas>>().get(handle).unwrap()
    }

    #[test]
    fn two_sources_keep_separate_geometry_light_visibility_and_lifetimes() {
        let mut app = App::new();
        app.insert_resource(BODY)
            .insert_resource(Orbit::from_degrees(0., 0., 50_020.))
            .init_resource::<SurfaceState>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<Gas>>()
            .add_observer(attach)
            .add_observer(detach)
            .add_systems(Update, draw);

        let a = track();
        let mut b = track();
        b.0.position_m += 5. * DVec3::X;
        b.0.air_relative_velocity_m_s = 4500. * DVec3::Y;
        b.0.head_power_w *= 2.;
        let spawn = |app: &mut App, track: &Track| {
            app.world_mut()
                .spawn(AtmosphericEffects::sample(track, 0.02, METEOR))
                .id()
        };
        let first = spawn(&mut app, &a);
        let second = spawn(&mut app, &b);
        app.update();
        let world = app.world();
        let [cap_a, wake_a] = parts(world, first);
        let [cap_b, wake_b] = parts(world, second);
        for id in [cap_a, cap_b, wake_a, wake_b] {
            assert_eq!(world.get::<Visibility>(id), Some(&Visibility::Inherited));
        }
        let mesh = |id| world.get::<Mesh3d>(id).unwrap().id();
        assert_eq!(mesh(cap_a), mesh(cap_b));
        assert_ne!(mesh(wake_a), mesh(wake_b));
        let left = gas(world, cap_a);
        let right = gas(world, cap_b);
        assert_eq!(left.axis.truncate(), Vec3::X);
        assert_eq!(right.axis.truncate(), Vec3::Y);
        assert_ne!(left.head, right.head);
        // Doubling is exact for these normal binary floats.
        assert_eq!(right.light, 2. * left.light);
        let unchanged = right.head;

        // Same time and camera, different layer selection for one source.
        let config = EffectConfig {
            wake: None,
            ..METEOR
        };
        app.world_mut()
            .entity_mut(first)
            .insert(AtmosphericEffects::sample(&a, 0.02, config));
        app.update();
        let world = app.world();
        assert_eq!(world.get::<Visibility>(wake_a), Some(&Visibility::Hidden));
        assert_eq!(
            world.get::<Visibility>(wake_b),
            Some(&Visibility::Inherited)
        );
        assert_eq!(gas(world, cap_b).head, unchanged);

        app.world_mut()
            .entity_mut(first)
            .remove::<AtmosphericEffects>();
        app.world_mut().resource_mut::<Orbit>().altitude_m += 1.;
        app.update();
        assert!(app.world().get_entity(cap_a).is_err());
        assert!(app.world().get_entity(wake_a).is_err());
        assert_ne!(gas(app.world(), cap_b).head, unchanged);
        app.world_mut().entity_mut(second).despawn();
        app.update();
        assert!(app.world().get_entity(cap_b).is_err());
        assert!(app.world().get_entity(wake_b).is_err());
    }
}
