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
fn sky_from_all_observers() {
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
    // The luminous inner corona extends past the photosphere. Count
    // only near-white samples and keep the dimmest lunar pixels above stars.
    assert!((85..180).contains(&bright(&home, 1136, 629, 20, 20, 251)));
    assert_eq!(bright(&home, 0, 0, 190, 800, 75), 0);

    let sun = read("default", "system/sun.png");
    let moon = read("default", "system/moon.png");
    // 1.6° field of view, 0.53° Sun. Allow ~3% on area for limb shading.
    let solar_area = |frame| bright(frame, 490, 250, 300, 300, 175);
    assert!((54_000..58_000).contains(&solar_area(&sun)));
    // About 6300 right-hand pixels exceed luma 110. Allow 25% for lunar
    // albedo sampling while rejecting a full disk or a reversed phase.
    assert!((4700..7900).contains(&bright(&moon, 640, 270, 130, 260, 110)));
    assert!(bright(&moon, 510, 270, 130, 260, 80) < 1200);

    capture("milky-way", &["--utc", "2026-03-23T19:00:00Z"]);
    let band = read("milky-way", "system/home.png");
    // Altair (J2000 19h50m47s, +8°52′06″) projects to (52,468).
    // Retain a visible peak near 46 with room for subpixel placement.
    // About five pixels exceed half brightness, versus 50+ in the atlas.
    assert!(bright(&band, 50, 466, 5, 5, 35) >= 1);
    assert!((3..=12).contains(&bright(&band, 46, 462, 13, 13, 23)));
    assert_eq!(bright(&band, 48, 464, 9, 9, 70), 0);
    assert_eq!(bright(&home, 48, 464, 9, 9, 35), 0);
    assert!(bright(&band, 0, 0, 300, 800, 18) < 2_000);

    capture("dark", &["--utc", "2026-06-18T01:00:00Z"]);
    let dark_sky = read("dark", "system/home.png");
    // Near the upper left, even a saturated peak must stay compact at
    // maximum exposure. Allow subpixel shifts around 12 half-bright pixels.
    assert!((6..=18).contains(&bright(&dark_sky, 20, 44, 15, 15, 90)));
    // With the Sun behind Earth the diffuse band returns. Both strips
    // clear the limb. Allow 20% variation in its ~207k illuminated pixels.
    assert!(bright(&dark_sky, 0, 0, 300, 800, 18) > 160_000);
    assert!(bright(&dark_sky, 980, 0, 300, 800, 18) < 20_000);

    capture("full", &["--utc", "2026-03-03T03:00:00Z"]);
    let full = read("full", "system/moon.png");
    // A nearly full lunar disk covers ~56k pixels. Allow for dark maria.
    assert!((44_000..65_000).contains(&bright(&full, 490, 250, 300, 300, 80)));

    capture("total", &["--utc", "2026-03-03T11:34:00Z"]);
    let eclipsed = read("total", "system/moon.png");
    // The dark-adapted indirect component peaks near 23. Even after
    // adaptation the umbra should have no sunlit facets.
    assert_eq!(bright(&eclipsed, 490, 250, 300, 300, 40), 0);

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

    // The primary star has no terrain. Both rocky bodies must still be
    // visible from the same orbit and use independent catalog slots.
    capture("star", &["--body", "sun"]);
    let disk = read("star", "sun/system/home.png");
    for path in ["sun/system/earth.png", "sun/system/moon.png"] {
        let frame = read("star", path);
        // At this optical zoom the sunlit planet fills a ~200 px disk.
        assert!(bright(&frame, 530, 290, 220, 220, 65) > 14_000);
    }
    // Solid photosphere, dark spots, and extended emission beyond the
    // ~280 pixel limb. Thresholds leave room for MSAA and differing GPUs.
    assert!(bright(&disk, 430, 190, 420, 420, 150) > 150_000);
    assert!(bright(&disk, 300, 340, 50, 120, 65) > 150);
    let dark = 400 * 400 - bright(&disk, 440, 200, 400, 400, 105);
    assert!(dark > 250);
    capture(
        "activity",
        &["--body", "sun", "--utc", "2026-03-23T03:00:12Z"],
    );
    let later = read("activity", "sun/system/home.png");
    // At the same camera, many cells must visibly change in 12 simulated
    // seconds. A second capture at the initial instant should repeat it.
    let changes = |other: &GrayImage| {
        disk.pixels()
            .zip(other.pixels())
            .filter(|(a, b)| a[0].abs_diff(b[0]) > 8)
            .count()
    };
    assert!(changes(&later) > 30_000);
    capture("repeat", &["--body", "sun"]);
    assert!(changes(&read("repeat", "sun/system/home.png")) < 100);
}
