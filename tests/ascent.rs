//! GPU acceptance test. Run cargo test --test ascent -- --ignored --nocapture.
mod common;
use image::RgbImage;
use std::{fs, io::ErrorKind};

#[derive(Debug)]
struct Difference {
    mean: f64,
    changed: f64,
    worst_tile: f64,
}

impl Difference {
    fn passes(&self) -> bool {
        // Allow rounding and isolated MSAA edges. A local limit catches a
        // missing landmark even when most of the frame remains unchanged.
        self.mean <= 2.0 && self.changed <= 0.01 && self.worst_tile <= 12.0
    }
}

fn compare(actual: &RgbImage, reference: &RgbImage) -> (Difference, RgbImage) {
    assert_eq!(actual.dimensions(), reference.dimensions());
    let (width, height) = actual.dimensions();
    let tile = 64;
    let stride = width.div_ceil(tile);
    let mut tiles = vec![(0_u64, 0_u64); (stride * height.div_ceil(tile)) as usize];
    let mut changed = 0;
    let diff = RgbImage::from_fn(width, height, |x, y| {
        let a = actual.get_pixel(x, y);
        let b = reference.get_pixel(x, y);
        let delta = [0, 1, 2].map(|i| a[i].abs_diff(b[i]));
        if delta.iter().any(|&v| v > 32) {
            changed += 1;
        }
        let (sum, count) = &mut tiles[((y / tile) * stride + x / tile) as usize];
        *sum += delta.into_iter().map(u64::from).sum::<u64>();
        *count += 3;
        image::Rgb(delta.map(|d| d.saturating_mul(4)))
    });
    let metrics = Difference {
        mean: tiles.iter().map(|t| t.0).sum::<u64>() as f64 / actual.len() as f64,
        changed: f64::from(changed) / f64::from(width * height),
        worst_tile: tiles
            .iter()
            .map(|&(s, n)| s as f64 / n as f64)
            .fold(0., f64::max),
    };
    (metrics, diff)
}

#[test]
fn detects_local_regressions_and_allows_rounding() {
    let blank = RgbImage::new(1280, 800);
    let mut frame = RgbImage::from_pixel(1280, 800, image::Rgb([1; 3]));
    assert!(compare(&frame, &blank).0.passes());
    for y in 0..20 {
        for x in 0..20 {
            frame.put_pixel(x, y, image::Rgb([255; 3]));
        }
    }
    assert!(!compare(&frame, &blank).0.passes());
}

#[test]
#[ignore = "requires a graphics adapter with Bevy render support"]
fn wenchang_ascent() {
    let names = [
        "01-ground",
        "02-low",
        "turn-09",
        "turn-10",
        "turn-11",
        "03-high",
        "climb-14",
        "04-leo",
    ];
    for name in names.into_iter().chain(["01-swash"]) {
        for suffix in ["", "-diff"] {
            if let Err(e) = fs::remove_file(format!("target/ascent/{name}{suffix}.png")) {
                assert_eq!(e.kind(), ErrorKind::NotFound, "{e}");
            }
        }
    }
    let result = common::offline_capture()
        .arg("--capture-ascent")
        .status()
        .unwrap();
    assert!(result.success(), "capture failed with {result}");
    let mut failed = Vec::new();
    for name in names {
        let actual = image::open(format!("target/ascent/{name}.png"))
            .unwrap()
            .to_rgb8();
        if name == "01-ground" {
            let later = image::open("target/ascent/01-swash.png").unwrap().to_rgb8();
            let motion = |x, y, width, height| {
                let crop = |frame| image::imageops::crop_imm(frame, x, y, width, height).to_image();
                compare(&crop(&actual), &crop(&later)).0.mean
            };
            // At this fixed camera, two seconds of wash and reflections
            // change both patches by well over five 8-bit levels. Allow
            // one level of rounding on the stationary land and sky.
            assert!(motion(0, 600, 280, 180) > 5., "Stationary surf");
            assert!(motion(1000, 400, 280, 230) > 5., "Stationary water");
            assert!(motion(0, 310, 350, 80) <= 1., "Moving land");
            assert!(motion(0, 0, 450, 200) <= 1., "Moving sky");
        }
        let reference = image::open(format!("tests/reference/wenchang/{name}.png"))
            .unwrap()
            .to_rgb8();
        assert_eq!(actual.dimensions(), (1280, 800), "{name}");
        let (metrics, diff) = compare(&actual, &reference);
        println!("{name} {metrics:?}");
        if !metrics.passes() {
            diff.save(format!("target/ascent/{name}-diff.png")).unwrap();
            failed.push(name);
        }
    }
    assert!(failed.is_empty(), "Inspect target/ascent for {failed:?}");
}
