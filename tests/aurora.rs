//! Night, motion and daylight at fixed polar cameras.
use image::RgbImage;
use std::{fs, path::Path, process::Command};

fn is_green(p: &image::Rgb<u8>) -> bool {
    // Stronger than the dark sea and distinct from blue haze or white stars.
    // Use broad 8-bit color margins to tolerate GPU rounding.
    let [r, g, b] = p.0;
    g > 70 && g.saturating_sub(r) > 35 && g.saturating_sub(b) > 10
}

fn green(image: &RgbImage) -> usize {
    image.pixels().filter(|p| is_green(p)).count()
}

fn check_limb(limb: &RgbImage) {
    // The broken arcs span about 57% of columns. Leave ample room for
    // GPU rounding and variations in detail, but reject a continuous ring.
    let columns = (0..limb.width())
        .filter(|&x| (0..limb.height()).any(|y| is_green(limb.get_pixel(x, y))))
        .count();
    assert!((400..1050).contains(&columns), "green columns: {columns}");

    // At 400 km, the central rays in rows 371–378 graze the warm airglow
    // layer below the aurora. Most samples should exceed the dark sky
    // (about 6 red levels) by much more than isolated stars can explain.
    let glow = image::imageops::crop_imm(limb, 610, 371, 60, 8).to_image();
    assert!(glow.pixels().filter(|p| p[0] > 40).count() > 400);
}

#[test]
#[ignore = "requires a graphics adapter with Bevy render support"]
fn polar_curtains_follow_sun_and_clock() {
    let root = Path::new("target").join(format!("aurora-test-{}", std::process::id()));
    let capture = |utc: &str| {
        let dir = root.join(utc.replace(':', "-"));
        fs::create_dir_all(&dir).unwrap();
        assert!(
            Command::new(env!("CARGO_BIN_EXE_apsinaut"))
                .current_dir(&dir)
                .env("BEVY_ASSET_ROOT", env!("CARGO_MANIFEST_DIR"))
                .env("APSINAUT_DEM_CACHE", "target/empty-dem")
                .env_remove("APSINAUT_BASE_GLOBE")
                .args(["--offline", "--capture-aurora", "--utc", utc])
                .status()
                .unwrap()
                .success()
        );
        move |name: &str| {
            image::open(dir.join(format!("target/aurora/{name}.png")))
                .unwrap()
                .to_rgb8()
        }
    };
    let night = capture("2026-03-23T03:00:00Z");
    let north = night("north");
    let landed = night("landed");
    let limb = night("limb");
    check_limb(&limb);
    // The faintest oval covers about 14k pixels. Require extended emission
    // across both terrain and sky views, with none below the sea horizon.
    for view in [&north, &night("south"), &limb, &night("approach"), &landed] {
        assert!(green(view) > 10_000);
    }
    assert_eq!(
        green(&image::imageops::crop_imm(&landed, 0, 730, 1280, 70).to_image()),
        0
    );

    let later = capture("2026-03-23T03:00:30Z")("north");
    // This nadir view contains no moving stars. Ignore small changes from
    // surface illumination and require motion over at least 1% of the frame.
    let changes = north
        .pixels()
        .zip(later.pixels())
        .filter(|(a, b)| a[1].abs_diff(b[1]) > 20)
        .count();
    assert!(changes > 10_240);
    let day = capture("2026-03-23T15:00:00Z")("landed");
    assert_eq!(green(&day), 0);
}
