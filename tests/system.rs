//! Fixed observer checks for scale, phase, and depth order. Use an isolated
//! output directory so no interactive captures can be overwritten.
use image::GrayImage;
use std::{fs, path::Path, process::Command};

fn bright(image: &GrayImage, x: u32, y: u32, width: u32, height: u32, threshold: u8) -> usize {
    image::imageops::crop_imm(image, x, y, width, height)
        .to_image()
        .pixels()
        .filter(|p| p[0] > threshold)
        .count()
}

#[test]
#[ignore = "requires a graphics adapter with Bevy render support"]
fn sky_from_earth_and_moon() {
    let root = Path::new("target").join(format!("system-test-{}", std::process::id()));
    let capture = |name: &str, args: &[&str]| {
        let dir = root.join(name);
        fs::create_dir_all(&dir).unwrap();
        assert!(
            Command::new(env!("CARGO_BIN_EXE_apsinaut"))
                .current_dir(dir)
                .env("BEVY_ASSET_ROOT", env!("CARGO_MANIFEST_DIR"))
                .args(["--offline", "--capture-system"])
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    };
    let read = |name: &str, path: &str| {
        let frame = image::open(root.join(name).join("target").join(path))
            .unwrap()
            .to_luma8();
        assert_eq!(frame.dimensions(), (1280, 800));
        frame
    };
    capture("default", &[]);
    let home = read("default", "system/home.png");
    // At 42° vertical FOV, the upper-left crescent is ~11 px wide.
    // Allow for MSAA and the low-poly limb. A single star is much smaller.
    assert!(bright(&home, 207, 173, 17, 17, 100) >= 7);
    assert!((85..170).contains(&bright(&home, 1136, 629, 20, 20, 200)));

    let sun = read("default", "system/sun.png");
    let moon = read("default", "system/moon.png");
    // 1.6° telescope, 0.53° Sun. Allow ~3% on area for limb shading.
    let solar_area = |frame| bright(frame, 490, 250, 300, 300, 175);
    assert!((54_000..58_000).contains(&solar_area(&sun)));
    // About 6000 right-hand pixels exceed luma 80. Allow 25% for lunar
    // albedo sampling while rejecting a full disk or a reversed phase.
    assert!((4500..7500).contains(&bright(&moon, 640, 270, 130, 260, 80)));
    assert!(bright(&moon, 510, 270, 130, 260, 80) < 1200);

    capture("full", &["--utc", "2026-03-03T03:00:00Z"]);
    let full = read("full", "system/moon.png");
    // A nearly full lunar disk covers ~56k pixels. Allow for dark maria.
    assert!((44_000..65_000).contains(&bright(&full, 490, 250, 300, 300, 80)));

    capture("transit", &["--utc", "2026-08-12T22:07:00Z"]);
    let transit = read("transit", "system/sun.png");
    // Partial overlap must remove a substantial fraction of the solar disk.
    assert!((15_000..40_000).contains(&solar_area(&transit)));
    capture("hidden", &["--utc", "2026-03-23T01:00:00Z"]);
    // Tracking through Earth must show terrain with no solar disk.
    assert!(solar_area(&read("hidden", "system/sun.png")) < 50);

    capture("lunar", &["--body", "moon"]);
    let earth = read("lunar", "moon/system/earth.png");
    // A crescent Earth spans ~300 pixels at 5°. Sample the illuminated limb.
    assert!(bright(&earth, 720, 290, 80, 220, 70) > 1000);
}
