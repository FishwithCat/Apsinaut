//! Fixed Earth entry shots, isolated from other captures and DEM caches.
use std::{fs, path::Path, process::Command};

#[test]
#[ignore = "requires a graphics adapter with Bevy render support"]
fn entry_peak_and_sphere_crossing() {
    let root = Path::new("target").join(format!("meteor-test-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    assert!(
        Command::new(env!("CARGO_BIN_EXE_apsinaut"))
            .current_dir(&root)
            .env("BEVY_ASSET_ROOT", env!("CARGO_MANIFEST_DIR"))
            .env("APSINAUT_DEM_CACHE", "target/empty-dem")
            .env_remove("APSINAUT_BASE_GLOBE")
            .args(["--offline", "--capture-meteor"])
            .status()
            .unwrap()
            .success()
    );
    let read = |name, elapsed: f64| {
        let dir = root.join("target/meteor");
        let csv = fs::read_to_string(dir.join(format!("{name}.csv"))).unwrap();
        let fields: Vec<_> = csv.lines().nth(1).unwrap().split(',').collect();
        let number = |i: usize| fields[i].parse::<f64>().unwrap();
        // Same 10 µs endpoint margin as the headless regression. The lens
        // and UTC offset allow one f32 and two epoch-scale f64 roundings.
        assert!((number(0) - elapsed).abs() < 1e-5);
        assert!((number(1) - 827_506_800. - number(0)).abs() < 3e-7);
        assert!((number(9) - 42_f64.to_radians()).abs() < 1e-7);
        let image = image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .to_rgb8();
        assert_eq!(image.dimensions(), (1280, 800));
        image
    };
    let entry = read("entry", 0.);
    let peak = read("peak", 7.40625);
    let last = read("last", 37.995125592);
    // The projected body center is near (751,475). Use broad ranges for
    // differences in facet coverage, MSAA, and atmospheric shading.
    let [r, g, b] = entry.get_pixel(751, 475).0;
    assert!(r > 60 && r > b && g < 210);
    assert!(peak.get_pixel(751, 475)[0] > 240);
    let warm = |pixel: &&image::Rgb<u8>| pixel[0] > 200 && pixel[0].saturating_sub(pixel[2]) > 30;
    let wake = image::imageops::crop_imm(&peak, 400, 100, 200, 190);
    assert!(wake.to_image().pixels().filter(warm).count() > 1000);
    // Only the upper half of the cyan endpoint ring clears the sea.
    let arc = |y| {
        image::imageops::crop_imm(&last, 715, y, 72, 30)
            .to_image()
            .pixels()
            .filter(|p| p[1] > 220 && p[2] > 220)
            .count()
    };
    assert!(arc(444) > 140);
    assert_eq!(arc(478), 0);
}
