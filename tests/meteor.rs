//! Fixed Earth entry shots, isolated from other captures and DEM caches.
use std::{fs, path::Path, process::Command};

#[test]
#[ignore = "requires a graphics adapter with Bevy render support"]
fn fixed_exposure_layers_and_sphere_crossing() {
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
    let dir = root.join("target/meteor");
    let read = |name: &str, elapsed: f64| {
        let csv = fs::read_to_string(dir.join(format!("{name}.csv"))).unwrap();
        let fields: Vec<_> = csv.lines().nth(1).unwrap().split(',').collect();
        let number = |i: usize| fields[i].parse::<f64>().unwrap();
        // Same 10 µs endpoint margin as the headless regression. The lens
        // and UTC offset allow one f32 and two epoch-scale f64 roundings.
        assert!((number(0) - elapsed).abs() < 1e-5);
        assert!((number(1) - 827_506_800. - number(0)).abs() < 3e-7);
        assert!((number(9) - 42_f64.to_radians()).abs() < 1e-7);
        assert_eq!(&fields[25..28], &["0", "Reinhard", "false"]);
        let image = image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .to_rgb8();
        assert_eq!(image.dimensions(), (1280, 800));
        let clipped = image.pixels().filter(|p| p.0.contains(&255)).count();
        assert_eq!(fields[28].parse::<usize>().unwrap(), clipped);
        if name.ends_with("-gas") {
            assert_eq!(clipped, 0);
        }
        image
    };
    let entry = read("entry", 0.);
    let peak = read("peak", 7.40625);
    let last = read("last", 37.995125592);
    let optical = read("optical", 6.65625);
    let rock = read("optical-rock", 6.65625);
    let gas = read("optical-gas", 6.65625);
    let wake = read("optical-wake", 6.65625);
    let late = read("late", 37.9921875);
    for angle in ["oblique", "axial", "wide"] {
        read(&format!("optical-{angle}"), 6.65625);
        read(&format!("optical-{angle}-natural"), 6.65625);
    }
    // The projected center is near (751,475). Test well inside the disk
    // to exclude differences in MSAA coverage at the faceted silhouette.
    let center = |im: &image::RgbImage| im.get_pixel(751, 475).0;
    assert_eq!(center(&gas), [0; 3]);
    assert_eq!(center(&wake), [0; 3]);
    assert_eq!(center(&optical), center(&rock));
    assert!(center(&entry)[0] > 60);
    assert!(center(&read("entry-natural", 0.))[0] < 10);
    assert!(center(&late)[0] > 140);
    assert!(center(&read("20s-natural", 20.))[0] > 140);
    // Motion projects down and right. Require a bright upstream region
    // even with bloom off, and no head light at the opposite point.
    assert!(gas.get_pixel(779, 503)[0] > 220);
    assert!(optical.get_pixel(779, 503)[0] > 220);
    assert!(peak.get_pixel(779, 503)[0] > 170);
    assert_eq!(gas.get_pixel(723, 447).0, [0; 3]);
    assert_eq!(wake.get_pixel(779, 503).0, [0; 3]);
    // Compare column maxima along the undulating ribbon. A 10-code
    // margin is larger than rounding noise but allows sampling variation.
    let column = |x| (0..800).map(|y| wake.get_pixel(x, y)[0]).max().unwrap();
    assert!(column(700).saturating_sub(column(300)) > 10 && column(300) > 100);
    assert!(read("12s-wake", 12.).as_raw().iter().max().unwrap() < &50);

    let probe = |name: &str| {
        let csv = fs::read_to_string(dir.join(format!("{name}-linear.csv"))).unwrap();
        let row: Vec<f64> = csv
            .lines()
            .nth(1)
            .unwrap()
            .split(',')
            .map(|s| s.parse().unwrap())
            .collect();
        (row[2], row[3])
    };
    let (signal, sum) = probe("optical-gas");
    let (double_signal, double_sum) = probe("optical-gas-2x");
    assert!(signal > 1. && sum > 0.);
    // 1% allows half-float rounding, including subnormal values in the halo.
    for ratio in [double_signal / signal, double_sum / sum] {
        assert!((ratio / 2. - 1.).abs() < 0.01, "GPU power ratio {ratio}");
    }
    let mut codes = Vec::new();
    for (name, time) in [("9s-gas", 9.), ("5s-gas", 5.), ("optical-gas", 6.65625)] {
        let (linear, _) = probe(name);
        let im = read(name, time);
        let code = f64::from(*im.as_raw().iter().max().unwrap());
        let mapped = linear / (1. + linear);
        // All three maxima are above the linear toe of sRGB. Allow two
        // code values for GPU pow, half-float intermediates and UNORM rounding.
        let expected = 255. * (1.055 * mapped.powf(1. / 2.4) - 0.055);
        assert!((code - expected).abs() < 2., "{name}: {code} vs {expected}");
        eprintln!("{name} linear peak {linear}, sRGB peak {code}");
        codes.push(code);
    }
    // Leave at least 30 of 255 display codes between the three instants.
    assert!(codes.windows(2).all(|pair| pair[1] - pair[0] > 30.));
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
