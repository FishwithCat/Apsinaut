//! Offline lunar relief and albedo from LRO. See assets/moon/NOTICE.md.
mod regolith;
use crate::{
    body::{Body, SurfaceState},
    lighting::Lighting,
    terrain::{self, Terrain, smooth},
};
use bevy::{
    math::{DVec2, DVec3},
    prelude::*,
    reflect::TypePath,
    render::{render_resource::AsBindGroup, storage::ShaderBuffer},
    shader::ShaderRef,
};
use std::io::Read;

pub const BODY: Body = Body {
    name: "Moon",
    radius_m: 1_737_400.,
    home: [0., 5., 3_700_000.],
    start_utc: "2026-03-06T12:00:00Z",
    atmosphere: false,
    sun: sun_direction,
    install: terrain::install::<Lola>,
    globe_shots: &[
        ("near", 0., 5., 3_700_000.),
        ("far", 180., 0., 3_700_000.),
        ("north", 0., 90., 400_000.),
        ("south", 0., -90., 400_000.),
        ("seam", 180., 0., 400_000.),
        ("copernicus", -20.08, 9.62, 140_000.),
    ],
};

// Uniform mean solar day, zero declination. The subsolar point crosses
// the prime meridian at the 2026-03-03 11:38 UTC full Moon (USNO).
const FULL_MOON_S: f64 = 825_809_880.;
const SOLAR_DAY_S: f64 = 29.53 * 86_400.;

fn sun_direction(seconds: f64) -> DVec3 {
    let lon = -std::f64::consts::TAU * ((seconds - FULL_MOON_S) / SOLAR_DAY_S).fract();
    DVec3::new(lon.sin(), 0., lon.cos())
}

const WIDTH: usize = 2880;
const HEIGHT: usize = WIDTH / 2;

#[derive(Resource)]
pub(crate) struct Lola {
    cells: Vec<i16>,
    poles: [f64; 2],
    copernicus: terrain::HeightTile,
}

impl Default for Lola {
    fn default() -> Self {
        let mut data = Vec::new();
        flate2::read::ZlibDecoder::new(&include_bytes!("../assets/moon/relief.zlib")[..])
            .read_to_end(&mut data)
            .unwrap();
        assert_eq!(data.len(), WIDTH * HEIGHT * 2);
        let cells: Vec<_> = data
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(i16::from_le_bytes)
            .collect();
        let poles = [0, HEIGHT - 1].map(|r| {
            cells[r * WIDTH..(r + 1) * WIDTH]
                .iter()
                .map(|&v| f64::from(v))
                .sum::<f64>()
                * 4.
                / WIDTH as f64
        });
        let copernicus = terrain::HeightTile::decode(
            include_bytes!("../assets/moon/copernicus.zlib"),
            DVec2::new(-20.125, 9.625),
            4.,
            2048,
            BODY.radius_m,
            0.5,
        );
        Self {
            cells,
            poles,
            copernicus,
        }
    }
}

impl Lola {
    fn coords_deg(point: DVec3) -> DVec2 {
        let lon = point.x.atan2(point.z).to_degrees();
        let lat = point.y.atan2(point.x.hypot(point.z)).to_degrees();
        DVec2::new(lon, lat)
    }

    fn height_m(&self, coords_deg: DVec2) -> f64 {
        let [lon, lat] = coords_deg.to_array();
        let x = (lon + 180.) * 8. - 0.5;
        let y = (90. - lat) * 8. - 0.5;
        let col = (x.floor() as isize).rem_euclid(WIDTH as isize) as usize;
        // Blend the outer half-cell to one longitude-independent value per pole.
        let row = |r: usize| {
            let h = |i| f64::from(self.cells[r * WIDTH + i]) * 4.;
            let a = h(col);
            a + (h((col + 1) % WIDTH) - a) * (x - x.floor())
        };
        let last = (HEIGHT - 1) as f64;
        if y < 0. || y > last {
            let r = if y < 0. { 0 } else { HEIGHT - 1 };
            let pole = self.poles[usize::from(y > last)];
            return row(r) + (pole - row(r)) * (y - r as f64).abs() * 2.;
        }
        let r = y.floor() as usize;
        row(r) + (row((r + 1).min(HEIGHT - 1)) - row(r)) * y.fract()
    }
}

impl Terrain for Lola {
    type Material = Regolith;
    const REFINEMENT: terrain::Refinement = terrain::Refinement {
        min_edge_m: 0.6,
        per_altitude: 0.024,
        per_distance: 0.05,
    };
    const FOLLOW_SLOPE: bool = true;
    const GLOBE: &'static [u8] = include_bytes!("../assets/moon/globe.bin");

    fn prepare(&mut self, center: DVec3, zoom: f64, _: f64, state: &mut SurfaceState) {
        let spacing = Self::REFINEMENT.spacing_m(zoom, 0.);
        let (_, weight) = self.copernicus.sample(Self::coords_deg(center), spacing);
        state.status = match (weight > 0., regolith::active(spacing, weight)) {
            (true, true) => "SLDEM2015 + procedural relief",
            (true, false) => "SLDEM2015",
            (false, true) => "LOLA + procedural relief",
            (false, false) => "LRO · LOLA",
        };
    }
    fn revision(&self) -> Option<u64> {
        Some(0)
    }
    fn elevation(&self, point: DVec3, distance: f64, spacing_m: f64) -> (f64, f64) {
        let coords = Self::coords_deg(point);
        let base = self.height_m(coords);
        let (local, weight) = self.copernicus.sample(coords, spacing_m);
        let surveyed = base + (local - base) * weight;
        let height = surveyed + regolith::relief_m(point, spacing_m, weight);
        let limit = terrain::OVERVIEW_M;
        (height, 1. - smooth(0.5 * limit, limit, distance))
    }
    fn material(light: &Lighting, offset: Vec3, eye_m: DVec3) -> Regolith {
        Regolith {
            lighting: light.0.clone(),
            terrain: offset.extend(0.),
            grain: eye_m
                .rem_euclid(DVec3::splat(4096.))
                .as_vec3()
                .extend(BODY.radius_m as f32),
        }
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub(crate) struct Regolith {
    #[storage(2, read_only)]
    lighting: Handle<ShaderBuffer>,
    #[uniform(0)]
    terrain: Vec4,
    #[uniform(1)]
    grain: Vec4,
}

impl Material for Regolith {
    fn vertex_shader() -> ShaderRef {
        "shaders/terrain.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/moon.wesl".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::celestial::SimulationClock;

    #[test]
    fn copernicus_preserves_posts_and_blends_at_edges_and_between_levels() {
        let dem = Lola::default();
        let tile = &dem.copernicus;
        let center = DVec2::new(-20.125, 9.625);
        // Exact mean of the four native half-meter posts at the crop center.
        assert_eq!(tile.sample(center, 1.), (-3516.375, 1.));
        assert_eq!(tile.sample(center + DVec2::X * 360., 1.), (-3516.375, 1.));
        assert_eq!(tile.sample(center - DVec2::X * 2., 1.).1, 0.);
        assert_eq!(tile.sample(center + DVec2::Y * 1.875, 1.).1, 0.5);
        assert_eq!(tile.sample(center, 4000.).1, 0.);

        let site = DVec2::new(-20.08, 9.62);
        // Native NW, NE, SW, SE posts in meters. Allow 1 µm for converting
        // the decimal coordinates to fractional columns and rows.
        let expected = 0.94 * (-3401. + 39. * 0.54) + 0.06 * (-3418. + 38.5 * 0.54);
        assert!((tile.sample(site, 40.).0 - expected).abs() < 1e-6);
        let step = BODY.radius_m * (2_f64 / 512.).to_radians();
        // A 2 µm change of footprint should be invisible even on this
        // steep slope. A 1 mm jump would indicate a discrete level swap.
        assert!(
            (tile.sample(site, step - 1e-6).0 - tile.sample(site, step + 1e-6).0).abs() < 0.001
        );
    }

    #[test]
    fn local_relief_is_repeatable_and_filtered_by_mesh_spacing() {
        let mut range = (f64::INFINITY, f64::NEG_INFINITY);
        for i in 0..100 {
            let p = BODY.position_m(
                -20.08_f64.to_radians(),
                9.62_f64.to_radians() + f64::from(i) / BODY.radius_m,
                0.,
            );
            let h = regolith::relief_m(p, 0.6, 1.);
            assert_eq!(h, regolith::relief_m(p, 0.6, 1.));
            assert_eq!(regolith::relief_m(p, 17., 1.), 0.);
            assert_eq!(regolith::relief_m(p, 700., 0.), 0.);
            range = (range.0.min(h), range.1.max(h));
        }
        // Decimeter-scale variation over 100 m should survive inside the
        // survey even with all wavelengths larger than 32 m suppressed.
        assert!(range.1 - range.0 > 0.2);
    }

    #[test]
    fn mean_solar_day_uses_the_lunar_frame() {
        let epoch = SimulationClock::at("2026-03-03T11:38:00Z", true).unwrap();
        assert_eq!(epoch.seconds(), FULL_MOON_S);
        for (quarter, expected) in [DVec3::Z, -DVec3::X, -DVec3::Z, DVec3::X, DVec3::Z]
            .into_iter()
            .enumerate()
        {
            let seconds = epoch.seconds() + quarter as f64 * SOLAR_DAY_S / 4.;
            // 1e-12 covers f64 epoch subtraction and trig, not ephemeris accuracy.
            assert!((BODY.sun)(seconds).distance(expected) < 1e-12);
        }
    }

    #[test]
    fn signed_relief_preserves_crater_floor_and_wraps() {
        let dem = Lola::default();
        let height = |lon: f64, lat: f64| {
            dem.height_m(Lola::coords_deg(BODY.position_m(
                lon.to_radians(),
                lat.to_radians(),
                0.,
            )))
        };
        // A broad 2 km minimum contrast leaves room for binning of the
        // Copernicus north rim and the central peaks at 8 samples/degree.
        let floor = height(-20.6, 9.35);
        assert!(floor < -3000. && height(-20.08, 11.1) - floor > 2000.);
        // 1 µm allows for f64 trig and interpolation near the last row.
        for lat in [-90., -10., 0., 65., 90.] {
            assert!((height(-180., lat) - height(180., lat)).abs() < 1e-6);
        }
        for lat in [-90., 90.] {
            assert!((height(0., lat) - height(120., lat)).abs() < 1e-6);
        }
    }
}
