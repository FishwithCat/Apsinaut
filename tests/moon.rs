//! GPU acceptance check for the offline body, material and capture sequence.
use std::{fs, path::Path, process::Command};

#[test]
#[ignore = "requires a graphics adapter with Bevy render support"]
fn lunar_hemispheres_and_landing() {
    // Keep the user's captures intact and avoid reading stale frames.
    let root = Path::new("target").join(format!("moon-test-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let capture = |args: &[&str]| {
        let status = Command::new(env!("CARGO_BIN_EXE_apsinaut"))
            .current_dir(&root)
            .env("BEVY_ASSET_ROOT", env!("CARGO_MANIFEST_DIR"))
            .args(["--offline", "--body", "moon"])
            .args(args)
            .status()
            .unwrap();
        assert!(status.success());
    };
    let read = |name: &str| {
        let frame = image::open(root.join(format!("target/moon/{name}.png")))
            .unwrap()
            .to_luma8();
        assert_eq!(frame.dimensions(), (1280, 800));
        frame
    };
    let mean = |image: &image::GrayImage, y: u32, height: u32| {
        let area = image::imageops::crop_imm(image, 440, y, 400, height);
        area.to_image()
            .pixels()
            .map(|p| f64::from(p[0]))
            .sum::<f64>()
            / f64::from(400 * height)
    };

    capture(&["--capture-globe"]);
    let near = read("globe/near");
    let far = read("globe/far");
    // In studio light the near-side maria lower central 8-bit luma by
    // about 50 levels. A 20-level margin tolerates GPU differences.
    assert!(mean(&far, 200, 400) > mean(&near, 200, 400) + 20.);

    capture(&["--capture-landing", "-20.08", "9.62"]);
    let orbit = read("landing/orbit");
    let low = read("landing/low");
    // At 2 km altitude, the surveyed slopes have about 26 levels of
    // luma deviation vs 8 with the global elevation grid alone. Leave
    // room for GPU differences while detecting a missing regional layer.
    let n = f64::from(low.width() * low.height());
    let average = low.pixels().map(|p| f64::from(p[0])).sum::<f64>() / n;
    let variance = low
        .pixels()
        .map(|p| (f64::from(p[0]) - average).powi(2))
        .sum::<f64>()
        / n;
    assert!(variance.sqrt() > 15.);
    let landed = read("landing/landed");
    // The nadir shot fills the frame. At touchdown, space above the rim
    // averages under 20 and illuminated terrain above 100 on a 0–255 scale.
    assert!(mean(&orbit, 0, 80) > 100.);
    assert!(mean(&landed, 0, 80) < 20.);
    assert!(mean(&landed, 600, 100) > 100.);
}
