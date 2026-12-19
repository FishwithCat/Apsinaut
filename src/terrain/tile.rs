//! Local square, north-first, cell-centered DEM with a feathered border.
//! Each coarser level averages four posts. Sampling adjacent levels avoids
//! switching abruptly between surveys as the camera changes altitude.
use super::smooth;
use bevy::math::DVec2;
use std::io::Read;

pub struct HeightTile {
    center_deg: DVec2,
    span_deg: f64,
    width: usize,
    cell_m: f64,
    levels: Vec<Vec<f32>>,
}

impl HeightTile {
    /// Zlib stream of little-endian i16 deltas, reset at each row.
    /// Center is longitude east, latitude north in degrees. Heights are
    /// signed offsets from the body reference sphere, in meters after scaling.
    pub fn decode(
        bytes: &[u8],
        center_deg: DVec2,
        span_deg: f64,
        width: usize,
        radius_m: f64,
        unit_m: f32,
    ) -> Self {
        assert!(width.is_power_of_two() && width >= 64);
        let mut data = Vec::new();
        flate2::read::ZlibDecoder::new(bytes)
            .read_to_end(&mut data)
            .unwrap();
        assert_eq!(data.len(), 2 * width * width);
        let mut samples = Vec::with_capacity(width * width);
        for row in data.chunks_exact(2 * width) {
            let mut h = 0i16;
            for &code in row.as_chunks::<2>().0 {
                h = h.wrapping_add(i16::from_le_bytes(code));
                samples.push(f32::from(h) * unit_m);
            }
        }
        let mut levels = vec![samples];
        let mut n = width;
        while n > 64 {
            let fine = levels.last().unwrap();
            let mut coarse = Vec::with_capacity(n * n / 4);
            for y in (0..n).step_by(2) {
                for x in (0..n).step_by(2) {
                    let i = y * n + x;
                    coarse.push((fine[i] + fine[i + 1] + fine[i + n] + fine[i + n + 1]) * 0.25);
                }
            }
            levels.push(coarse);
            n /= 2;
        }
        Self {
            center_deg,
            span_deg,
            width,
            cell_m: radius_m * span_deg.to_radians() / width as f64,
            levels,
        }
    }

    /// Return elevation in meters and the coverage weight over the base DEM.
    pub fn sample(&self, coords_deg: DVec2, spacing_m: f64) -> (f64, f64) {
        let delta = coords_deg - self.center_deg;
        let uv = DVec2::new((delta.x + 180.).rem_euclid(360.) - 180., -delta.y) / self.span_deg;
        let edge = 0.5 - uv.abs().max_element();
        let footprint = spacing_m / self.cell_m;
        let max_level = self.levels.len() - 1;
        let coarse = (self.width / 64) as f64;
        let weight = smooth(0., 0.0625, edge) * (1. - smooth(coarse * 0.5, coarse * 2., footprint));
        if weight == 0. {
            return (0., 0.);
        }
        let read = |level: usize| {
            let n = self.width >> level;
            let cells = &self.levels[level];
            let p = ((uv + 0.5) * n as f64 - 0.5).clamp(DVec2::ZERO, DVec2::splat((n - 1) as f64));
            let [x, y] = [p.x as usize, p.y as usize];
            let row = |r: usize| {
                let a = f64::from(cells[r * n + x]);
                let b = f64::from(cells[r * n + (x + 1).min(n - 1)]);
                a + (b - a) * p.x.fract()
            };
            let a = row(y);
            a + (row((y + 1).min(n - 1)) - a) * p.y.fract()
        };
        let lod = footprint.max(1.).log2().min(max_level as f64);
        let level = lod as usize;
        let a = read(level);
        let h = if lod.fract() == 0. {
            a
        } else {
            a + (read(level + 1) - a) * lod.fract()
        };
        (h, weight)
    }
}
