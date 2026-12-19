//! Copernicus elevation in WGS84 degrees, EGM2008 meters. Tile selection is
//! independent of the render origin, camera bearing and longitude wrapping.
mod cog;
use super::RADIUS_M;
use bevy::math::DVec3;
use cog::{Source, Tile};
use std::collections::HashMap;

const RADIUS: f64 = 132_000.;
pub const OVERVIEW_M: f64 = 600_000.;
pub const MAX_ZOOM_M: f64 = 650_000.;
const FINE_RADIUS_M: f64 = 7_500.;
const COVERAGE: &[u8; 360 * 180] = include_bytes!("../../assets/earth/coverage.bin");

#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
struct Cell {
    west: i32,
    south: i32,
}

fn geographic(p: DVec3) -> [f64; 2] {
    [
        p.x.atan2(p.z).to_degrees(),
        p.y.atan2(p.x.hypot(p.z)).to_degrees(),
    ]
}

impl Cell {
    fn at([lon, lat]: [f64; 2]) -> Self {
        Self {
            west: ((lon.floor() as i32 + 180).rem_euclid(360)) - 180,
            south: (lat.ceil() as i32 - 1).clamp(-90, 89),
        }
    }

    fn uv(self, [lon, lat]: [f64; 2]) -> [f64; 2] {
        [
            (lon - self.west as f64 + 180.).rem_euclid(360.) - 180.,
            self.south as f64 + 1. - lat,
        ]
    }

    fn coverage(self) -> u8 {
        COVERAGE[((self.south + 90) * 360 + self.west + 180) as usize]
    }

    fn name(self, spacing: u32) -> String {
        let ns = if self.south < 0 { 'S' } else { 'N' };
        let ew = if self.west < 0 { 'W' } else { 'E' };
        format!(
            "Copernicus_DSM_COG_{}_{ns}{:02}_00_{ew}{:03}_00_DEM",
            spacing / 3,
            self.south.abs(),
            self.west.abs()
        )
    }
}

pub fn smooth(a: f64, b: f64, value: f64) -> f64 {
    let t = ((value - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn home_distance(p: DVec3) -> f64 {
    p.distance(super::position_m(
        110.95113_f64.to_radians(),
        19.60392_f64.to_radians(),
        0.,
    ))
}

const BAKED_M: f64 = 4_000.;

/// Packaged ETOPO intermediate scale. The input uses north-first 4 arc-minute
/// cells. Interpolate decoded meters, wrapping longitude at the date line.
fn overview([lon, lat]: [f64; 2]) -> f64 {
    use std::{io::Read, sync::OnceLock};
    const WIDTH: usize = 5400;
    const HEIGHT: usize = 2700;
    static INDEX: OnceLock<Vec<u8>> = OnceLock::new();
    let cells = INDEX.get_or_init(|| {
        let bytes = include_bytes!("../../assets/earth/overview.zlib");
        let mut data = vec![0; WIDTH * HEIGHT];
        flate2::read::ZlibDecoder::new(&bytes[..])
            .read_exact(&mut data)
            .expect("embedded ETOPO overview");
        data
    });
    let x = ((lon + 180.) * 15. - 0.5).rem_euclid(WIDTH as f64);
    let y = ((90. - lat) * 15. - 0.5).clamp(0., (HEIGHT - 1) as f64);
    let row = |j: usize| {
        let height = |i: usize| f64::from(cells[j * WIDTH + i % WIDTH]).powi(2) / 8.;
        let h = height(x as usize);
        h + (height(x as usize + 1) - h) * x.fract()
    };
    let h = row(y as usize);
    h + (row((y as usize + 1).min(HEIGHT - 1)) - h) * y.fract()
}

pub struct Region {
    center: DVec3,
    radius: f64,
    tiles: HashMap<Cell, Tile>,
}

impl Region {
    /// Load the nearest cells first. Bound the fan of longitudinal tiles
    /// at the poles even if the entire parallel fits inside the footprint.
    pub fn load(center: DVec3) -> Self {
        let source = Source::new();
        let location = geographic(center);
        let focus = Cell::at(location);
        let mut jobs = Vec::new();
        let mut radius = if location[1].abs() > 88. {
            36_000.
        } else {
            RADIUS
        };
        for south in (focus.south - 2).max(-90)..=(focus.south + 2).min(89) {
            for west in -180..180 {
                let key = Cell { south, west };
                if key.coverage() == 0 {
                    continue;
                }
                let [u, v] = key.uv(location);
                let dx = (u - u.clamp(0., 1.)) * location[1].to_radians().cos();
                let dy = v - v.clamp(0., 1.);
                let distance = dx.hypot(dy).to_radians() * RADIUS_M;
                if distance < radius + 1000. {
                    jobs.push((key, distance));
                }
            }
        }
        jobs.sort_by(|(k, a), (j, b)| {
            a.total_cmp(b)
                .then_with(|| (*j == focus).cmp(&(*k == focus)))
        });
        if location[1] < -89.65 {
            // The footprint can span every longitude. Retain the nearest
            // cells and add meridians across the rest of the ice cap.
            jobs.truncate(5);
            for n in 1..8 {
                let key = Cell::at([location[0] + n as f64 * 45., location[1]]);
                jobs.push((key, 0.));
            }
        } else if jobs.len() > 12 {
            // Shrink the overview at high latitude before the first
            // unloaded meridian. Keep native data around the destination.
            radius = radius.min(jobs[12].1.max(9000.));
            jobs.truncate(12);
        }
        let mut tiles = HashMap::new();
        for batch in jobs.chunks(3) {
            std::thread::scope(|scope| {
                let workers: Vec<_> = batch
                    .iter()
                    .map(|&(cell, _)| {
                        let src = &source;
                        scope.spawn(move || {
                            for (bit, spacing) in [(1, 30), (2, 90)] {
                                if cell.coverage() & bit == 0 {
                                    continue;
                                }
                                match Tile::load(src, cell, spacing, cell.uv(location)) {
                                    Ok(tile) => return Some((cell, tile)),
                                    Err(e) => eprintln!("{}: {e}", cell.name(spacing)),
                                }
                            }
                            None
                        })
                    })
                    .collect();
                for worker in workers {
                    if let Ok(Some((key, tile))) = worker.join() {
                        tiles.insert(key, tile);
                    }
                }
            })
        }
        Self {
            center,
            radius,
            tiles,
        }
    }

    // Around the South Pole only a few degrees of longitude fit in
    // memory. Interpolate along the parallel between loaded meridians
    // rather than introducing a vertical wall at the last loaded tile.
    fn polar_estimate(&self, location: [f64; 2], fine: f32) -> Option<f32> {
        let nearest = |east: bool| {
            self.tiles
                .iter()
                .filter(|(key, _)| key.south == -90)
                .map(|(key, tile)| {
                    let u = if east { 0. } else { 1. };
                    let delta = f64::from(key.west) + u - location[0];
                    let distance = (if east { delta } else { -delta }).rem_euclid(360.);
                    (distance, u, tile)
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .and_then(|(d, u, tile)| Some((d, tile.sample([u, -89. - location[1]], fine)?)))
        };
        let (left, a) = nearest(false)?;
        let (right, b) = nearest(true)?;
        Some(a + (b - a) * (left / (left + right)) as f32)
    }

    pub fn height(&self, direction: DVec3, distance: f64) -> Option<f32> {
        let location = geographic(direction);
        let cell = Cell::at(location);
        if cell.coverage() == 0 {
            return Some(0.);
        }
        let fine = (1. - smooth(4000., FINE_RADIUS_M, distance)) as f32;
        let Some(tile) = self.tiles.get(&cell) else {
            return if cell.south == -90 {
                self.polar_estimate(location, fine)
            } else {
                None
            };
        };
        // AWS drops the repeated east and south posts. Interpolate the
        // last grid interval against the adjacent tile, even across ±180°.
        let [u, v] = cell.uv(location);
        let tx = (1. - (1. - u) * f64::from(tile.width)).max(0.) as f32;
        let ty = (1. - (1. - v) * f64::from(tile.height)).max(0.) as f32;
        let sample = |x: f64, y: f64| {
            let other = Cell::at([x, y]);
            if other.coverage() == 0 {
                return Some(0.);
            }
            self.tiles.get(&other)?.sample(other.uv([x, y]), fine)
        };
        let row = |y: f64, a: f32| {
            if tx > 0.
                && let Some(b) = sample(f64::from(cell.west + 1), y)
            {
                a + (b - a) * tx
            } else {
                a
            }
        };
        let top = row(location[1], tile.sample([u, v], fine)?);
        let south = f64::from(cell.south);
        if ty > 0.
            && cell.south > -90
            && let Some(b) = sample(location[0], south)
        {
            Some(top + (row(south, b) - top) * ty)
        } else {
            Some(top)
        }
    }
}

/// Keep a single request in flight. A completed patch is faded in using
/// absolute positions, so moving the render origin never moves the samples.
#[derive(bevy::prelude::Resource, Default)]
pub(crate) struct Stream {
    job: Option<std::thread::JoinHandle<Region>>,
    current: Option<Region>,
    previous: Option<Region>,
    blend: f64,
    pub revision: u64,
    pub waiting: bool,
    pub ground_m: f64,
    candidate: Option<DVec3>,
    settled_s: f64,
    enabled: bool,
}

impl Stream {
    pub fn update(&mut self, focus: DVec3, requested: bool, delta: f64) {
        let requested = requested && home_distance(focus) > BAKED_M;
        if self.enabled != requested {
            self.enabled = requested;
            self.revision += 1;
        }
        if self.job.as_ref().is_some_and(|j| j.is_finished()) {
            let result = self.job.take().unwrap().join();
            if let Ok(region) = result
                && region.center.distance(focus) <= 2500.
            {
                self.previous = self.current.take();
                self.current = Some(region);
                self.blend = 0.;
                self.revision += 1;
            }
        }
        let missing = self
            .current
            .as_ref()
            .is_none_or(|r| r.center.distance(focus) > 2500.);
        self.waiting = requested && missing;
        // Do not launch a download for every point crossed during a drag.
        if !self.waiting {
            self.candidate = None;
        } else if self.candidate.is_none_or(|p| p.distance(focus) > 750.) {
            self.candidate = Some(focus);
            self.settled_s = 0.;
        }
        self.settled_s += delta;
        if self.waiting && self.job.is_none() && self.settled_s >= 0.18 {
            self.job = Some(std::thread::spawn(move || Region::load(focus)));
        }
        if self.current.is_some() && self.blend < 1. {
            self.blend = (self.blend + delta / 0.85).min(1.);
            if self.blend == 1. {
                self.previous = None;
            }
            self.revision += 1;
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn ready(&self) -> bool {
        !self.waiting && (self.current.is_none() || self.blend == 1.)
    }

    pub fn status(&self, focus: DVec3) -> &'static str {
        if home_distance(focus) <= BAKED_M {
            return "Wenchang";
        }
        if !self.enabled {
            return "Globe";
        }
        if self.waiting {
            return "Loading DEM";
        }
        let Some(region) = self
            .current
            .as_ref()
            .filter(|r| r.center.distance(focus) < r.radius)
        else {
            return "Globe";
        };
        let cell = Cell::at(geographic(focus));
        if cell.coverage() == 0 {
            "Sea level"
        } else if let Some(tile) = region.tiles.get(&cell) {
            if tile.height == 3600 {
                "GLO-30"
            } else {
                "GLO-90"
            }
        } else {
            "ETOPO fallback"
        }
    }

    /// Blend between ETOPO in the wider field and Copernicus near
    /// the target. A failed request leaves the overview in place.
    pub fn terrain(&self, point: DVec3, distance: f64) -> (f64, f64) {
        let strength = (1. - smooth(OVERVIEW_M * 0.5, OVERVIEW_M, distance))
            * smooth(BAKED_M, 9000., home_distance(point));
        if strength == 0. {
            return (0., 0.);
        }
        let (fine, weight) = self.sample(point);
        if weight == 1. {
            return (fine, strength);
        }
        let coarse = overview(geographic(point));
        (coarse + (fine - coarse) * weight, strength)
    }

    /// Return DEM meters and interpolation weight. A missing block contributes
    /// no height, leaving the original source triangle intact.
    fn sample(&self, point: DVec3) -> (f64, f64) {
        let lookup = |region: &Region| {
            let distance = region.center.distance(point);
            if distance >= region.radius {
                return (0., 0.);
            }
            let weight = 1. - smooth(region.radius * 0.5, region.radius, distance);
            match region.height(point, distance) {
                Some(h) => (f64::from(h) * weight, weight),
                None => (0., 0.),
            }
        };
        let a = self.previous.as_ref().map_or((0., 0.), lookup);
        let b = self.current.as_ref().map_or((0., 0.), lookup);
        let t = smooth(0., 1., self.blend);
        let weight = a.1 + (b.1 - a.1) * t;
        if weight > 0. {
            ((a.0 + (b.0 - a.0) * t) / weight, weight)
        } else {
            (0., 0.)
        }
    }
}

#[cfg(test)]
impl Stream {
    pub(crate) fn loaded(region: Region) -> Self {
        Self {
            current: Some(region),
            enabled: true,
            blend: 1.,
            ..Default::default()
        }
    }

    pub(crate) fn flat(center: DVec3, height: f32) -> Self {
        let focus = Cell::at(geographic(center));
        let mut tiles = HashMap::new();
        for south in (focus.south - 1).max(-90)..=(focus.south + 1).min(89) {
            for west in -180..180 {
                tiles.insert(Cell { west, south }, Tile::constant(height));
            }
        }
        Self::loaded(Region {
            center,
            radius: RADIUS,
            tiles,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::position_m;
    use super::*;

    #[test]
    fn coverage_and_coordinate_conventions() {
        let seam = Cell::at([180., 66.]);
        assert_eq!(seam, Cell::at([-180., 66.]));
        assert_eq!(seam.uv([180., 66.]), [0., 0.]);
        assert_eq!(seam.name(30), "Copernicus_DSM_COG_10_N65_00_W180_00_DEM");
        assert_eq!(
            Cell::at([-43.164, -22.957]).name(90),
            "Copernicus_DSM_COG_30_S23_00_W044_00_DEM"
        );
        assert_eq!(Cell::at([0., 90.]).south, 89);
        assert_eq!(Cell::at([0., -90.]).south, -90);
        assert_eq!(Cell::at([-140., -15.]).coverage(), 0);
        assert_eq!(Cell::at([46.36, 39.8]).coverage(), 2);
        assert_eq!(Cell::at([86.925, 27.9881]).coverage(), 3);
    }

    #[test]
    fn overview_wraps_and_preserves_high_relief_without_a_connection() {
        // The array indexes coincide exactly on opposite sides of the seam.
        assert_eq!(overview([-180., 66.]), overview([180., 66.]));
        assert_eq!(overview([-140., -15.]), 0.);
        assert!(overview([0., -90.]).is_finite());
        // Even a four arc-minute mean must retain the high Himalaya.
        assert!(overview([86.925, 27.9881]) > 5000.);
    }

    #[test]
    fn a_stale_download_cannot_replace_the_new_target() {
        let old = position_m(0., 0., 0.);
        let new = position_m(1., 0., 0.);
        let job = std::thread::spawn(move || Region {
            center: old,
            radius: RADIUS,
            tiles: HashMap::new(),
        });
        while !job.is_finished() {
            std::thread::yield_now();
        }
        let mut stream = Stream::flat(new, 1200.);
        stream.job = Some(job);
        stream.update(new, true, 0.1);
        assert!(stream.job.is_none());
        assert_eq!(stream.current.unwrap().center, new);
    }

    #[test]
    fn adjacent_east_and_south_posts_at_dateline() {
        let point = position_m(179.75_f64.to_radians(), 66.25_f64.to_radians(), 0.);
        let mut tiles = HashMap::new();
        for (west, south, h) in [
            (179, 66, 0.),
            (-180, 66, 4.),
            (179, 65, 8.),
            (-180, 65, 12.),
        ] {
            let key = Cell { west, south };
            assert_ne!(key.coverage(), 0);
            tiles.insert(key, Tile::constant(h));
        }
        let region = Region {
            center: point,
            radius: RADIUS,
            tiles,
        };
        // Both omitted border rows contribute half. A micrometer
        // tolerates rounding when converting the angles back from f64.
        assert!((region.height(point, 0.).unwrap() - 6.).abs() < 1e-6);
    }

    #[test]
    fn missing_cells_are_distinct_from_ocean_and_crossfade_is_continuous() {
        let p = position_m(86.925_f64.to_radians(), 27.9881_f64.to_radians(), 0.);
        let mut stream = Stream::loaded(Region {
            center: p,
            radius: RADIUS,
            tiles: HashMap::new(),
        });
        assert!(stream.enabled());
        let (fallback, weight) = stream.terrain(p, 0.);
        assert!(fallback > 5000.);
        assert_eq!(weight, 1.);
        assert_eq!(stream.status(p), "ETOPO fallback");
        assert_eq!(stream.sample(p), (0., 0.));
        let sea = position_m(-140_f64.to_radians(), -15_f64.to_radians(), 0.);
        stream.current.as_mut().unwrap().center = sea;
        assert_eq!(stream.sample(sea), (0., 1.));
        let mut stream = Stream::flat(p, 1200.);
        stream.previous = Stream::flat(p, 800.).current;
        stream.blend = 0.;
        stream.update(p, true, 0.425);
        assert_eq!(stream.sample(p), (1000., 1.));
        stream.update(p, true, 0.425);
        assert!(stream.ready() && stream.previous.is_none());
        assert_eq!(stream.sample(p), (1200., 1.));
    }
}
