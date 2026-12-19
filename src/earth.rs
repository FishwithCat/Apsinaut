pub(crate) mod dem;
use crate::{
    body::{Body, Renderer, SurfaceState},
    lighting::Lighting,
    terrain::{self, Terrain, smooth},
};
use bevy::{
    math::DVec3,
    prelude::*,
    reflect::TypePath,
    render::{render_resource::AsBindGroup, storage::ShaderBuffer},
    shader::ShaderRef,
};

pub const BODY: Body = Body {
    key: KeyCode::KeyE,
    name: "Earth",
    radius_m: 6_371_000.,
    home: [-18., -14., 18_500_000.],
    start_utc: "2026-03-23T03:00:00Z",
    globe_shots: &GLOBE_SHOTS,
    atmosphere: true,
    id: apsinaut_physics::BodyId::Earth,
    rotation: |s| apsinaut_physics::SurfaceFrame::Earth.rotation(s),
    capture_fov: 5_f32.to_radians(),
    renderer: Renderer::Terrain {
        globe: dem::Stream::GLOBE,
        install: terrain::install::<dem::Stream>,
    },
};

const GLOBE_SHOTS: [(&str, f64, f64, f64); 14] = [
    ("africa", 23., 19., 14_800_000.),
    ("pacific", 180., 17., 5_100_000.),
    ("arctic", 0., 89., 1_500_000.),
    ("antarctic", -90., -89., 1_500_000.),
    ("americas", -84., 19., 14_800_000.),
    ("himalaya", 83., 29., 4_200_000.),
    ("himalaya-low", 83., 29., 400_000.),
    ("hainan", 110.95, 19.6, 400_000.),
    ("seam", 180., 66., 400_000.),
    ("join", 81., 12., 900_000.),
    ("shore", 110.95113, 19.60392, 8.),
    ("bay", 110.95113, 19.60392, 2000.),
    ("island", 110.95113, 19.60392, 40000.),
    ("summit", 83., 29., 8.),
];

pub const RADIUS_M: f64 = BODY.radius_m;

#[cfg(test)]
pub fn position_m(lon: f64, lat: f64, height_m: f64) -> DVec3 {
    BODY.position_m(lon, lat, height_m)
}

/// The same periodic wave lattice covers both poles and the date line.
pub(crate) fn ocean_origin(eye: DVec3) -> Vec3 {
    eye.rem_euclid(DVec3::splat(4096.)).as_vec3()
}

/// Maximum extra radial displacement in meters for distant terrain.
pub(crate) fn terrain_lift_m(elevation_m: f64) -> f64 {
    let t = ((elevation_m - 1_000.0) / 2_000.0).clamp(0.0, 1.0);
    let weight = t * t * (3.0 - 2.0 * t);
    0.5 * weight * elevation_m
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub(crate) struct Surface {
    #[storage(2, read_only)]
    lighting: Handle<ShaderBuffer>,

    #[uniform(0)]
    terrain: Vec4,
    #[uniform(1)]
    ocean: Vec4,
}

impl Material for Surface {
    fn vertex_shader() -> ShaderRef {
        "shaders/terrain.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/earth.wesl".into()
    }
}

impl Terrain for dem::Stream {
    type Material = Surface;
    const ID: apsinaut_physics::BodyId = BODY.id;
    const GLOBE: &'static [u8] = include_bytes!("../assets/earth/globe.bin");

    fn deactivate(&mut self) {
        self.suspend();
    }

    fn prepare(&mut self, center: DVec3, zoom: f64, delta: f64, state: &mut SurfaceState) {
        dem::overview_cells();
        let requested =
            zoom < terrain::MAX_ZOOM_M && std::env::var_os("APSINAUT_BASE_GLOBE").is_none();
        self.update(center, requested, delta);
        state.waiting = self.waiting;
        state.ready = self.ready();
        state.status = self.status(center);
    }

    fn revision(&self) -> Option<u64> {
        self.enabled().then_some(self.revision)
    }
    fn elevation(&self, point: DVec3, distance: f64, _: f64) -> (f64, f64) {
        self.terrain(point, distance)
    }
    fn lift_m(height: f64) -> f64 {
        terrain_lift_m(height)
    }
    fn water(height: f64) -> f32 {
        (1. - smooth(0.02, 0.6, height.abs())) as f32
    }

    fn material(light: &Lighting, offset: Vec3, eye_m: DVec3) -> Surface {
        Surface {
            lighting: light.0.clone(),
            terrain: offset.extend(0.),
            ocean: ocean_origin(eye_m).extend(0.),
        }
    }

    /// Height bands are illustrative. Preserve the source material when only
    /// partially refined. A zero-height sea is flat in the elevation product.
    fn tint(base: [f32; 4], h: f32, weight: f32, latitude: f32) -> [f32; 4] {
        use bevy::math::Vec3;
        let dry = Vec3::new(base[0], base[1], base[2]);
        let low = if base[3] < 0.5 {
            dry.lerp(Vec3::new(0.09, 0.27, 0.105), 0.65)
        } else {
            Vec3::new(0.12, 0.32, 0.13)
        };
        let snowline = (6440. - latitude * latitude * 1.32).max(1100.);
        let rock = Vec3::new(0.30, 0.235, 0.19);
        let color = low.lerp(rock, smooth(700., 3200., h as f64) as f32).lerp(
            Vec3::new(0.72, 0.81, 0.90),
            smooth(snowline as f64, (snowline + 900.) as f64, h as f64) as f32,
        );
        let rgb = dry.lerp(color, weight);
        [rgb.x, rgb.y, rgb.z, base[3]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{FRAC_PI_2, PI};

    #[test]
    fn only_high_terrain_receives_a_bounded_lift() {
        // The endpoints and midpoint of the cubic are exact binary fractions.
        for h in [0., 8., 260., 1_000.] {
            assert_eq!(terrain_lift_m(h), 0.);
        }
        assert_eq!(terrain_lift_m(2_000.), 500.);
        assert_eq!(terrain_lift_m(3_000.), 1_500.);
        assert_eq!(terrain_lift_m(8_000.), 4_000.);
        // Across Earth's elevation range, preserve the ordering of peaks
        // and never add more than half the original elevation.
        let mut previous = 0.;
        for h in (1..=9_000).map(f64::from) {
            let lift = terrain_lift_m(h);
            assert!(lift >= previous && lift <= 0.5 * h);
            previous = lift;
        }
    }

    #[test]
    fn earth_fixed_axes_and_date_line() {
        for (lon, lat, direction) in [
            (0.0, 0.0, DVec3::Z),
            (FRAC_PI_2, 0.0, DVec3::X),
            (0.0, FRAC_PI_2, DVec3::Y),
            (0.0, -FRAC_PI_2, DVec3::NEG_Y),
            (PI, 0.0, DVec3::NEG_Z),
            (-PI, 0.0, DVec3::NEG_Z),
        ] {
            let point = position_m(lon, lat, 1000.0);
            // 10 nm allows for f64 trig rounding at an Earth radius.
            assert!(point.distance(direction * 6_372_000.0) < 1e-8);
        }
    }
}
