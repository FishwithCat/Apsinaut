//! Copernicus elevation in WGS84 degrees, EGM2008 meters. Tile selection is
//! independent of the render origin, camera bearing and longitude wrapping.
mod cog;
use super::RADIUS_M;
use crate::terrain::{OVERVIEW_M, smooth};
use bevy::math::DVec3;
use cog::{Source, Tile};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
};

const RADIUS: f64 = 132_000.;
const REFRESH_M: f64 = 2500.;
const NATIVE_M: f64 = 4000.;
const FINE_RADIUS_M: f64 = 7_500.;
const BLOCK_RADIUS_M: f64 = FINE_RADIUS_M + 1000.;
const COVERAGE: &[u8; 360 * 180] = include_bytes!("../../assets/earth/coverage.bin");

#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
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

/// Plan the same discrete sea-level subpoints as the renderer, including
/// adjacent overview cells. Inputs are Earth-fixed meters on the reference sphere.
pub(crate) fn prepare(points: &[DVec3], download: bool) -> Result<(), String> {
    let mut cells = std::collections::BTreeMap::<Cell, Vec<[f64; 2]>>::new();
    for &point in points {
        let location = geographic(point);
        for (cell, _) in Region::footprint(location).1 {
            cells.entry(cell).or_default().push(cell.uv(location));
        }
    }
    let mut total = 0;
    let mut cached = 0;
    for (&cell, positions) in &cells {
        // Each tile gets its own network budget. Retry by resuming the cache.
        let (bytes, existing) = Source::new(Arc::default())
            .prepare(cell, positions, download)
            .map_err(|e| format!("Terrain cell ({}, {}) failed: {e}", cell.west, cell.south))?;
        total += bytes;
        cached += existing;
    }
    let status = if download {
        "Verified offline"
    } else {
        "Estimated"
    };
    println!(
        "{status} | sites {} | tiles {} | {total} bytes ({:.2} MiB) | {cached} bytes already cached | {} new bytes",
        points.len(),
        cells.len(),
        total as f64 / 1_048_576.,
        total - cached
    );
    Ok(())
}

const WIDTH: usize = 5400;
const HEIGHT: usize = 2700;

/// Decode on the first Earth view to keep decompression out of the first zoom.
pub(super) fn overview_cells() -> &'static [u8] {
    use std::{io::Read, sync::OnceLock};
    static INDEX: OnceLock<Vec<u8>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let bytes = include_bytes!("../../assets/earth/overview.zlib");
        let mut data = vec![0; WIDTH * HEIGHT];
        flate2::read::ZlibDecoder::new(&bytes[..])
            .read_exact(&mut data)
            .expect("embedded ETOPO overview");
        data
    })
}

/// Packaged ETOPO intermediate scale. The input uses north-first 4 arc-minute
/// cells. Interpolate decoded meters, wrapping longitude at the date line.
fn overview([lon, lat]: [f64; 2]) -> f64 {
    let cells = overview_cells();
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

type Tiles = HashMap<Cell, Arc<Tile>>;

#[derive(Clone)]
pub struct Region {
    center: DVec3,
    radius: f64,
    tiles: Tiles,
}

impl Region {
    #[cfg(test)]
    pub fn load(center: DVec3) -> Self {
        Self::load_from(center, &Source::new(Arc::default()))
    }

    #[cfg(test)]
    fn load_from(center: DVec3, source: &Source) -> Self {
        let mut result = None;
        Self::stream(center, Tiles::new(), source, |r| result = Some(r));
        result.unwrap()
    }

    /// Nearest cells first. Bound the fan of longitudinal tiles at the
    /// poles even if the entire parallel fits inside the footprint.
    fn footprint(location: [f64; 2]) -> (f64, Vec<(Cell, f64)>) {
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
            jobs.sort_by(|a, b| a.1.total_cmp(&b.1));
        } else if jobs.len() > 12 {
            // Shrink the overview at high latitude before the first
            // unloaded meridian. Keep native data around the destination.
            radius = radius.min(jobs[12].1.max(9000.));
            jobs.truncate(12);
        }
        (radius, jobs)
    }

    fn stream(center: DVec3, cached: Tiles, source: &Source, mut publish: impl FnMut(Self)) {
        let location = geographic(center);
        let (radius, mut jobs) = Self::footprint(location);
        // Preserve decoded tiles across nearby requests. The retained set
        // is bounded by this footprint, even on a long flight.
        let mut region = Self {
            center,
            radius,
            tiles: HashMap::new(),
        };
        jobs.retain(|&(cell, _)| {
            if let Some(tile) = cached.get(&cell)
                && tile.covers(cell, cell.uv(location))
            {
                region.tiles.insert(cell, tile.clone());
                false
            } else {
                true
            }
        });
        // Finish the footprint of native samples before fetching distant
        // overviews. This includes neighboring cells at seams and corners.
        let local = jobs.partition_point(|&(_, distance)| distance < BLOCK_RADIUS_M);
        for (first, group) in [(true, &jobs[..local]), (false, &jobs[local..])] {
            let before = region.tiles.len();
            for batch in group.chunks(3) {
                if source.cancelled() {
                    return;
                }
                std::thread::scope(|scope| {
                    let workers: Vec<_> = batch
                        .iter()
                        .map(|&(cell, _)| {
                            scope
                                .spawn(move || source.tile(cell, location).map(|tile| (cell, tile)))
                        })
                        .collect();
                    for worker in workers {
                        if let Ok(Some((key, tile))) = worker.join() {
                            region.tiles.insert(key, tile);
                        }
                    }
                });
            }
            if first || region.tiles.len() > before {
                publish(region.clone());
            }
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
        let fine = (1. - smooth(NATIVE_M, FINE_RADIUS_M, distance)) as f32;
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

// The worker publishes a local footprint and then the wider region. If
// both arrive within a frame, only the latest needs a mesh update.
struct Job {
    center: DVec3,
    result: Arc<Mutex<Option<Region>>>,
    cancelled: Arc<AtomicBool>,
    worker: JoinHandle<()>,
}

impl Job {
    fn start(center: DVec3, cached: Tiles) -> Self {
        let result = Arc::new(Mutex::new(None));
        let cancelled = Arc::new(AtomicBool::new(false));
        let output = result.clone();
        let stop = cancelled.clone();
        let worker = std::thread::spawn(move || {
            Region::stream(center, cached, &Source::new(stop), |region| {
                *output.lock().unwrap() = Some(region);
            });
        });
        Self {
            center,
            result,
            cancelled,
            worker,
        }
    }
}

/// Predict the sea-level subpoint in Earth-fixed meters. Ignore jumps and
/// rapid mouse drags. Cap the lead inside the native-resolution plateau so
/// a sudden stop still leaves the observer covered.
fn forecast(focus: DVec3, motion: DVec3, previous: DVec3, delta: f64) -> Option<DVec3> {
    if motion == DVec3::ZERO {
        return Some(focus);
    }
    let velocity = motion / delta;
    if !velocity.is_finite() || velocity.length() > 10_000. {
        return None;
    }
    // An isolated move between still camera poses has no forward track.
    if motion.dot(previous) <= 0. {
        return Some(focus);
    }
    let lead = (velocity * 2.).clamp_length_max(REFRESH_M - 100.);
    Some((focus + lead).normalize() * RADIUS_M)
}

#[derive(Default)]
pub(crate) struct Stream {
    job: Option<Job>,
    // At most one cancelled batch can be finishing blocking HTTP reads.
    retiring: Option<JoinHandle<()>>,
    current: Option<Region>,
    previous: Option<Region>,
    blend: f64,
    pub revision: u64,
    pub waiting: bool,
    last: Option<DVec3>,
    motion: DVec3,
    enabled: bool,
}

impl Stream {
    pub fn update(&mut self, focus: DVec3, requested: bool, delta: f64) {
        if let Some(center) = self.advance(focus, requested, delta) {
            let cached = self
                .current
                .as_ref()
                .map(|r| r.tiles.clone())
                .unwrap_or_default();
            self.job = Some(Job::start(center, cached));
        }
    }

    pub(super) fn suspend(&mut self) {
        if let Some(focus) = self.last {
            self.update(focus, false, 0.);
            self.last = None;
        }
    }

    // Decide what to request separately from starting I/O so a recorded
    // trajectory can drive the scheduler with controlled response times.
    fn advance(&mut self, focus: DVec3, requested: bool, delta: f64) -> Option<DVec3> {
        if self.enabled != requested {
            self.enabled = requested;
            self.revision += 1;
        }
        let motion = focus - self.last.replace(focus).unwrap_or(focus);
        let target = forecast(focus, motion, self.motion, delta);
        self.motion = motion;
        self.poll(focus, target);
        if self.current.is_some() && self.blend < 1. {
            // At high ground speeds finish the fade within 2 km of travel,
            // before the next region needs to take over.
            let step = (delta / 0.85).max(motion.length() / 2000.);
            self.blend = (self.blend + step).min(1.);
            if self.blend == 1. {
                self.previous = None;
            }
            self.revision += 1;
        }
        let missing = |p| {
            self.current
                .as_ref()
                .is_none_or(|r| r.center.distance(p) > REFRESH_M)
        };
        self.waiting = requested && missing(focus);
        target.filter(|&p| requested && self.job.is_none() && (self.waiting || missing(p)))
    }

    fn poll(&mut self, focus: DVec3, target: Option<DVec3>) {
        if self.retiring.as_ref().is_some_and(JoinHandle::is_finished) {
            self.retiring = None;
        }
        let Some(job) = &self.job else { return };
        // A slow peripheral overview must not block the next native footprint.
        let peripheral = self
            .current
            .as_ref()
            .is_some_and(|r| r.center == job.center);
        if !self.enabled
            || job.center.distance(focus) > NATIVE_M
            || (peripheral && target.is_some_and(|p| job.center.distance(p) > REFRESH_M))
        {
            job.cancelled.store(true, Ordering::Relaxed);
        }
        // Read completion first so the last publication cannot be lost.
        let finished = job.worker.is_finished();
        if job.cancelled.load(Ordering::Relaxed) {
            if finished {
                self.job = None;
            } else if self.retiring.is_none() {
                self.retiring = Some(self.job.take().unwrap().worker);
            }
            return;
        }
        // Never interrupt a fade with a second arrival.
        if self.current.is_some() && self.blend < 1. {
            return;
        }
        if let Some(region) = job.result.lock().unwrap().take() {
            self.previous = self.current.take();
            self.current = Some(region);
            self.blend = 0.;
        }
        if finished {
            self.job = None;
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn ready(&self) -> bool {
        !self.enabled || (!self.waiting && self.job.is_none() && self.blend == 1.)
    }

    pub fn status(&self, focus: DVec3) -> &'static str {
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
        let strength = 1. - smooth(OVERVIEW_M * 0.5, OVERVIEW_M, distance);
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
pub(crate) fn prepare_wenchang() {
    static PREPARE: std::sync::Once = std::sync::Once::new();
    PREPARE.call_once(|| {
        assert!(
            std::process::Command::new("python3")
                .arg("tools/prepare_ascent.py")
                .status()
                .unwrap()
                .success()
        );
    });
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

    pub(crate) fn wenchang_fixture(center: DVec3) -> Self {
        Self::loaded(Region::load_from(center, &Source::fixture()))
    }

    pub(crate) fn flat(center: DVec3, height: f32) -> Self {
        Self::synthetic(center, |_| height)
    }

    pub(crate) fn synthetic(center: DVec3, elevation: impl Fn(i32) -> f32) -> Self {
        let focus = Cell::at(geographic(center));
        let mut tiles = HashMap::new();
        for south in (focus.south - 1).max(-90)..=(focus.south + 1).min(89) {
            for west in -180..180 {
                tiles.insert(
                    Cell { west, south },
                    Arc::new(Tile::constant(elevation(west))),
                );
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

    // Hold the worker until the test delivers a response at a specific tick.
    fn pending(center: DVec3) -> (Job, std::sync::mpsc::Sender<()>) {
        let (send, receive) = std::sync::mpsc::channel();
        let job = Job {
            center,
            result: Arc::default(),
            cancelled: Arc::default(),
            worker: std::thread::spawn(move || {
                let _ = receive.recv();
            }),
        };
        (job, send)
    }

    #[test]
    fn leaving_earth_cancels_the_pending_footprint() {
        let focus = position_m(1., 0., 0.);
        let (job, _hold) = pending(focus);
        let cancelled = job.cancelled.clone();
        let mut stream = Stream {
            job: Some(job),
            ..Default::default()
        };
        stream.update(focus, true, 0.);
        assert!(stream.waiting);
        stream.suspend();
        assert!(cancelled.load(Ordering::Relaxed));
        assert!(!stream.waiting && stream.ready());
        assert!(stream.last.is_none());
    }

    #[test]
    fn local_footprint_unblocks_descent_before_peripheral_reads_finish() {
        let p = position_m(1., 0., 0.);
        let (job, _hold) = pending(p);
        *job.result.lock().unwrap() = Stream::flat(p, 100.).current;
        let mut stream = Stream {
            job: Some(job),
            ..Default::default()
        };
        assert_eq!(stream.advance(p, true, 0.85), None);
        assert!(!stream.waiting);
        assert!(!stream.ready(), "capture still needs the wider region");
        let cancelled = stream.job.as_ref().unwrap().cancelled.clone();
        let next = position_m(1. + 3000. / RADIUS_M, 0., 0.);
        assert_eq!(stream.advance(next, true, 0.5), Some(next));
        assert!(cancelled.load(Ordering::Relaxed));
        assert!(stream.retiring.is_some());
    }

    #[test]
    fn ground_track_keeps_native_coverage_across_the_date_line() {
        // Synthetic stress cases, not a vehicle model. Each request takes
        // exactly nine 60 Hz ticks (150 ms), independent of machine speed.
        for speed in [300., 1500., 7800.] {
            let point = |i: u32| {
                let distance = speed * (f64::from(i) / 60. - 6.);
                let lat = 66.25_f64.to_radians();
                position_m(
                    std::f64::consts::PI + distance / (RADIUS_M * lat.cos()),
                    lat,
                    0.,
                )
            };
            let mut stream = Stream::flat(point(0), 100.);
            let tiles = stream.current.as_ref().unwrap().tiles.clone();
            let mut response = None;
            let mut requests = 0;
            for i in 0..=720 {
                if response.as_ref().is_some_and(|(tick, _)| *tick == i) {
                    drop(response.take());
                    let job = stream.job.as_ref().unwrap();
                    while !job.worker.is_finished() {
                        std::thread::yield_now();
                    }
                    *job.result.lock().unwrap() = Some(Region {
                        center: job.center,
                        radius: RADIUS,
                        tiles: tiles.clone(),
                    });
                }
                let focus = point(i);
                if let Some(center) = stream.advance(focus, true, 1. / 60.) {
                    assert!(response.is_none());
                    assert!((center - focus).dot(point(i + 1) - focus) > 0.);
                    let (job, hold) = pending(center);
                    stream.job = Some(job);
                    response = Some((i + 9, hold));
                    requests += 1;
                }
                assert!(!stream.waiting, "{speed} m/s at tick {i}");
                // Constant samples and unit coverage give an exact result.
                assert_eq!(stream.sample(focus), (100., 1.));
                for region in stream.current.iter().chain(&stream.previous) {
                    assert!(region.center.distance(focus) < NATIVE_M);
                }
            }
            // One initial lookahead plus at most one refresh per 2.5 km.
            assert!(requests > 0 && requests <= 1 + (speed * 12. / REFRESH_M) as usize);
        }
    }

    #[test]
    fn a_stale_download_cannot_replace_the_new_target() {
        let old = position_m(0., 0., 0.);
        let new = position_m(1., 0., 0.);
        let job = Job {
            center: old,
            result: Arc::new(Mutex::new(Stream::flat(old, 0.).current)),
            cancelled: Arc::default(),
            worker: std::thread::spawn(|| ()),
        };
        while !job.worker.is_finished() {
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
            tiles.insert(key, Arc::new(Tile::constant(h)));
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
