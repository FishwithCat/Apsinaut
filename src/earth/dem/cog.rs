//! Sparse HTTP reads of Copernicus Cloud Optimized GeoTIFFs. Runs only on
//! terrain workers. Each cache entry is a compressed byte range, not a DSM.
use super::Cell;
use reqwest::{
    StatusCode,
    blocking::Client,
    header::{CONTENT_RANGE, RANGE},
};
use std::{
    error::Error,
    fs,
    io::{Cursor, Read},
    path::PathBuf,
    time::{Duration, Instant},
};
use tiff::{
    decoder::{Decoder, DecodingResult},
    tags::Tag,
};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;
const HEADER: usize = 16 * 1024;
const MAX_TILE_BYTES: usize = 80 * 1024 * 1024;

pub(super) struct Source {
    cache: PathBuf,
    http: Option<Client>,
    deadline: Instant,
}

impl Source {
    pub fn new() -> Self {
        let cache = std::env::var_os("APSINAUT_DEM_CACHE")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("target/dem"));
        let http = if std::env::var_os("APSINAUT_OFFLINE").is_some() {
            None
        } else {
            Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(20))
                .build()
                .ok()
        };
        Self {
            cache,
            http,
            deadline: Instant::now() + Duration::from_secs(25),
        }
    }

    fn range(&self, name: &str, spacing: u32, offset: usize, length: usize) -> Result<Vec<u8>> {
        let end = offset.checked_add(length).ok_or("invalid TIFF offset")?;
        if length == 0 || length > 12 * 1024 * 1024 || end > MAX_TILE_BYTES {
            return Err("invalid TIFF range".into());
        }
        let dir = self.cache.join(name);
        let path = dir.join(format!("{offset}-{length}"));
        if let Ok(data) = fs::read(&path)
            && data.len() == length
        {
            return Ok(data);
        }
        let http = self.http.as_ref().ok_or("DEM block unavailable offline")?;
        let remaining = self
            .deadline
            .checked_duration_since(Instant::now())
            .ok_or("DEM request budget exhausted")?;
        let url = format!("https://copernicus-dem-{spacing}m.s3.amazonaws.com/{name}/{name}.tif");
        let range = format!("{offset}-{}", end - 1);
        let response = http
            .get(url)
            .timeout(remaining.min(Duration::from_secs(12)))
            .header(RANGE, format!("bytes={range}"))
            .send()?
            .error_for_status()?;
        if response.status() != StatusCode::PARTIAL_CONTENT
            || !response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|s| s.to_str().ok())
                .is_some_and(|s| s.starts_with(&format!("bytes {range}/")))
        {
            return Err("S3 did not return the requested DEM range".into());
        }
        let mut data = Vec::with_capacity(length);
        response.take(length as u64 + 1).read_to_end(&mut data)?;
        if data.len() != length {
            return Err("truncated DEM block".into());
        }
        // A read-only cache must not prevent rendering a valid response.
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        if fs::create_dir_all(dir).is_ok() && fs::write(&tmp, &data).is_ok() {
            let _ = fs::rename(tmp, path);
        }
        Ok(data)
    }
}

struct Block {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    samples: Vec<f32>,
}

pub(super) struct Tile {
    pub(super) width: u32,
    pub(super) height: u32,
    stride: u32,
    blocks: Vec<Option<Block>>,
    overview: Block,
}

impl Block {
    fn read(decoder: &mut Decoder<Cursor<&[u8]>>, index: u32) -> Result<Self> {
        let (w, h) = decoder.chunk_dimensions();
        let columns = decoder.dimensions()?.0.div_ceil(w);
        let (width, height) = decoder.chunk_data_dimensions(index);
        let DecodingResult::F32(samples) = decoder.read_chunk(index)? else {
            return Err("expected float32 elevation".into());
        };
        if samples.len() != (width * height) as usize {
            return Err("wrong DEM sample count".into());
        }
        Ok(Self {
            x: (index % columns) * w,
            y: (index / columns) * h,
            width,
            height,
            samples,
        })
    }

    fn get(&self, x: u32, y: u32) -> Option<f32> {
        let value = self.samples[((y - self.y) * self.width + (x - self.x)) as usize];
        // Reject voids, non-finite pixels and physically implausible fill values.
        (-500.0..=9000.0).contains(&value).then_some(value)
    }
}

fn interpolate(
    x: f64,
    y: f64,
    w: u32,
    h: u32,
    sample: impl Fn(u32, u32) -> Option<f32>,
) -> Option<f32> {
    let x = x.clamp(0., f64::from(w - 1));
    let y = y.clamp(0., f64::from(h - 1));
    let (i, j) = (x as u32, y as u32);
    let (next_i, next_j) = ((i + 1).min(w - 1), (j + 1).min(h - 1));
    let dx = (x - f64::from(i)) as f32;
    let dy = (y - f64::from(j)) as f32;
    let row = |r| {
        let a = sample(i, r)?;
        Some(a + (sample(next_i, r)? - a) * dx)
    };
    let a = row(j)?;
    Some(a + (row(next_j)? - a) * dy)
}

impl Tile {
    pub fn load(source: &Source, cell: Cell, spacing: u32, focus: [f64; 2]) -> Result<Self> {
        let name = cell.name(spacing);
        let header = source.range(&name, spacing, 0, HEADER)?;
        let mut decoder = Decoder::new(Cursor::new(header.as_slice()))?;
        let (width, height) = decoder.dimensions()?;
        let (stride, rows) = decoder.chunk_dimensions();
        if height != if spacing == 30 { 3600 } else { 1200 }
            || width == 0
            || width > height
            || stride != rows
            || !matches!(stride, 1024 | 2048)
        {
            return Err("unexpected Copernicus raster layout".into());
        }
        let count = decoder.tile_count()? as usize;
        if count != (width.div_ceil(stride) * height.div_ceil(rows)) as usize {
            return Err("invalid tile count".into());
        }
        let offsets = decoder.get_tag_u32_vec(Tag::TileOffsets)?;
        let sizes = decoder.get_tag_u32_vec(Tag::TileByteCounts)?;
        if offsets.len() != count || sizes.len() != count {
            return Err("bad COG directory".into());
        }
        let mut levels = 0;
        while decoder.more_images() && levels < 4 {
            decoder.next_image()?;
            levels += 1;
        }
        if decoder.tile_count()? != 1 {
            return Err("unsupported COG overview".into());
        }
        let overview_offset = decoder.get_tag_u32(Tag::TileOffsets)? as usize;
        let overview_size = decoder.get_tag_u32(Tag::TileByteCounts)? as usize;
        // Keep the original offsets so the TIFF library handles predictor,
        // endianness and padded edge blocks. Only requested blocks are filled.
        let mut bytes = header;
        let mut fill = |offset: usize, len: usize| -> Result<()> {
            let data = source.range(&name, spacing, offset, len)?;
            bytes.resize(bytes.len().max(offset + len), 0);
            bytes[offset..offset + len].copy_from_slice(&data);
            Ok(())
        };
        fill(overview_offset, overview_size)?;
        let columns = width.div_ceil(stride);
        let mut needed = Vec::new();
        for i in 0..count {
            let x = f64::from(i as u32 % columns * stride);
            let y = f64::from(i as u32 / columns * rows);
            let fx = focus[0] * f64::from(width);
            let fy = focus[1] * f64::from(height);
            let dx = fx.clamp(x, (x + f64::from(stride)).min(width.into())) - fx;
            let dy = fy.clamp(y, (y + f64::from(rows)).min(height.into())) - fy;
            let cos = (cell.south as f64 + 0.5).to_radians().cos();
            let separation = (dx * cos / f64::from(width)).hypot(dy / f64::from(height)) * 111_195.;
            if separation < super::FINE_RADIUS_M + 1000. {
                fill(offsets[i] as usize, sizes[i] as usize)?;
                needed.push(i);
            }
        }
        let mut decoder = Decoder::new(Cursor::new(bytes.as_slice()))?;
        let mut blocks: Vec<_> = (0..count).map(|_| None).collect();
        for i in needed {
            blocks[i] = Some(Block::read(&mut decoder, i as u32)?);
        }
        for _ in 0..levels {
            decoder.next_image()?;
        }
        let overview = Block::read(&mut decoder, 0)?;
        Ok(Self {
            width,
            height,
            stride,
            blocks,
            overview,
        })
    }

    /// Fractions from the northwestern grid point. The AWS COGs omit
    /// the east and south duplicate samples. Overview pixels are averages.
    pub fn sample(&self, uv: [f64; 2], fine: f32) -> Option<f32> {
        let x = uv[0] * self.width as f64;
        let y = uv[1] * self.height as f64;
        let detail = if fine > 0. {
            interpolate(x, y, self.width, self.height, |i, j| {
                let index = j / self.stride * self.width.div_ceil(self.stride) + i / self.stride;
                self.blocks[index as usize].as_ref()?.get(i, j)
            })
        } else {
            None
        };
        if fine == 1. && detail.is_some() {
            return detail;
        }
        let o = &self.overview;
        let base = interpolate(
            (x + 0.5) * o.width as f64 / self.width as f64 - 0.5,
            (y + 0.5) * o.height as f64 / self.height as f64 - 0.5,
            o.width,
            o.height,
            |i, j| o.get(i, j),
        );
        match (detail, base) {
            (Some(a), Some(b)) => Some(b + (a - b) * fine),
            (Some(a), None) => Some(a),
            (_, b) => b,
        }
    }
}

#[cfg(test)]
impl Tile {
    pub(super) fn constant(h: f32) -> Self {
        let block = || Block {
            x: 0,
            y: 0,
            width: 2,
            height: 2,
            samples: vec![h; 4],
        };
        Self {
            width: 2,
            height: 2,
            stride: 2,
            blocks: vec![Some(block())],
            overview: block(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolation_and_void_fallback() {
        let mut tile = Tile::constant(-12.);
        tile.blocks[0].as_mut().unwrap().samples = vec![0., 4., 8., 12.];
        // Dyadic coordinates make these bilinear weights exact in f32.
        assert_eq!(tile.sample([0.25, 0.25], 1.), Some(6.));
        assert_eq!(tile.sample([0.25, 0.25], 0.5), Some(-3.));
        assert_eq!(tile.sample([1., 1.], 1.), Some(12.));
        tile.blocks[0].as_mut().unwrap().samples[1] = f32::NAN;
        assert_eq!(tile.sample([0.25, 0.25], 1.), Some(-12.));
        tile.overview.samples.fill(-32768.);
        assert_eq!(tile.sample([0.25, 0.25], 1.), None);
    }
}
