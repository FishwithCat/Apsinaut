//! Fixed Earth entry shots, isolated from other captures and DEM caches.
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn capture(folder: &str, options: &[&str]) -> PathBuf {
    let root = Path::new("target").join(format!("{folder}-test-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    assert!(
        Command::new(env!("CARGO_BIN_EXE_apsinaut"))
            .current_dir(&root)
            .env("BEVY_ASSET_ROOT", env!("CARGO_MANIFEST_DIR"))
            .env("APSINAUT_DEM_CACHE", "target/empty-dem")
            .env_remove("APSINAUT_BASE_GLOBE")
            .args(["--offline", "--capture-meteor"])
            .args(options)
            .status()
            .unwrap()
            .success()
    );
    root.join("target").join(folder)
}

#[test]
#[ignore = "requires a graphics adapter with Bevy render support"]
fn two_temperature_surface_fades_in_shadow() {
    let dir = capture("meteor-two-temperature", &["--two-temperature"]);
    // In this side view the tip moves left. Ignore the faintest 12 red
    // codes and allow half a rock radius of motion over the ignition step.
    let leftmost = |name: &str| {
        image::open(dir.join(format!("{name}-wake.png")))
            .unwrap()
            .to_rgb8()
            .enumerate_pixels()
            .filter_map(|(x, _, p)| (p[0] > 12).then_some(x))
            .min()
            .unwrap()
    };
    let before = leftmost("onset-before");
    let after = leftmost("onset-after");
    assert!(before > 640 && before.abs_diff(after) < 16);
    // After 0.4 s the plume has grown by more than one projected diameter.
    assert!(leftmost("growth") + 65 < after);
    let center_red = |name: &str| {
        let (x, y) = if name.starts_with("late") {
            (640, 508)
        } else {
            (751, 475)
        };
        image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .to_rgb8()
            .get_pixel(x, y)[0]
    };
    // Same dark-side center probe as the control. Allow 10 sRGB codes
    // for the background and require the earlier glow to exceed half scale.
    assert!(center_red("12s-natural") > 128);
    assert!(center_red("20s-natural") < 10);
    assert!(center_red("late-natural") < 10);
    assert!(center_red("late") > 50);
    assert!(center_red("20s") > 50); // The studio key still lights the rock.
    // The cooler, heavier remnant still launches a well-lit plume. Allow
    // 10 µs for the same solver endpoint margin used by the control.
    let csv = fs::read_to_string(dir.join("impact.csv")).unwrap();
    let contact: Vec<_> = csv.lines().nth(1).unwrap().split(',').collect();
    assert!((contact[0].parse::<f64>().unwrap() - 34.995323618).abs() < 1e-5);
    let splash = image::open(dir.join("splash.png")).unwrap().to_rgb8();
    assert!(splash.pixels().filter(|p| p[0] > 180 && p[2] > 190).count() > 2000);
    let summary = fs::read_to_string(dir.join("cooling.csv")).unwrap();
    let mut rows = summary.lines().skip(1);
    for (source, expected) in [("gas", 26.4140625), ("surface", 14.0859375)] {
        let fields: Vec<_> = rows.next().unwrap().split(',').collect();
        assert_eq!(fields[0], "TwoTemperature");
        assert_eq!(&fields[5..8], &[source, "2000", "true"]);
        // Allow one accepted sample for the downward threshold crossing.
        assert!((fields[8].parse::<f64>().unwrap() - expected).abs() <= 1. / 128.);
    }
}

#[test]
#[ignore = "requires a graphics adapter with Bevy render support"]
fn fixed_exposure_layers_and_splashdown() {
    let dir = capture("meteor", &[]);
    let reference = fs::read_to_string(dir.join("optical.csv")).unwrap();
    let optical_fields: Vec<_> = reference.lines().nth(1).unwrap().split(',').collect();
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
        // The accepted flight series ends at the center crossing. Compare
        // both time columns against the same 10 µs endpoint budget.
        assert!((number(42) - elapsed.min(37.995125592)).abs() < 1e-5);
        assert!((number(43) - (elapsed - 37.993361953)).abs() < 1e-5);
        if name.starts_with("optical") {
            // Flow, shock and wake history must be bit-identical across
            // all camera poses and isolated passes.
            assert_eq!(&fields[29..39], &optical_fields[29..39]);
            assert!(number(36) > number(37) && number(37) > 0.);
            assert!(number(38) > 0.);
            assert_eq!(number(33), 1.);
            assert!(number(34) > 0. && number(35) > 0.);
        }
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
    for angle in ["oblique", "axial", "detail", "wide"] {
        read(&format!("optical-{angle}"), 6.65625);
        read(&format!("optical-{angle}-natural"), 6.65625);
    }
    // The near flank now emits in front of the rock. At disk center
    // it should brighten the rock without hiding the surface.
    let center = |im: &image::RgbImage| im.get_pixel(751, 475).0;
    // Fixed side pose. Across the amber wake, distinguish a gold core
    // from the copper edge by at least 50 sRGB codes. The windward face
    // must likewise read hotter than the trailing face under studio fill.
    let [red, green, blue] = wake.get_pixel(500, 215).0;
    let rim = wake.get_pixel(500, 260);
    assert!(red > 210 && green > 160 && green.saturating_sub(blue) > 40);
    assert!(rim[0].saturating_sub(rim[1]) > 50 && green.saturating_sub(rim[1]) > 50);
    assert!(rock.get_pixel(765, 489)[0].saturating_sub(rock.get_pixel(737, 461)[0]) > 50);
    // Sample across the projected wake at the trailing pole, neck and
    // expanding tail. Exclude the faint fringe below 40 red codes. Allow
    // for several pixels of faceting but require a visible 10 px pinch.
    let width = |distance: f64| {
        (-50..=50)
            .filter(|&i| {
                let x = 751. - 0.693 * distance + 0.721 * f64::from(i);
                let y = 475. - 0.721 * distance - 0.693 * f64::from(i);
                wake.get_pixel(x.round() as u32, y.round() as u32)[0] > 40
            })
            .count()
    };
    let neck = width(80.);
    assert!(width(32.) >= neck + 10 && width(160.) >= neck + 10);
    assert_eq!(center(&wake), [0; 3]);
    assert!(center(&gas)[0] > 0 && center(&gas)[0] < center(&rock)[0]);
    assert!(center(&optical)[0] > center(&rock)[0]);
    assert!(center(&entry)[0] > 60);
    assert!(center(&read("entry-natural", 0.))[0] < 10);
    assert!(late.get_pixel(640, 523)[0] > 140);
    assert!(center(&read("20s-natural", 20.))[0] > 140);
    // Motion projects down and right. Require a bright upstream region
    // and dim swept flanks. The smaller pressure-peak body puts the
    // leading edge closer to the center than at the optical peak.
    assert!(gas.get_pixel(779, 503)[0] > 220);
    assert!(optical.get_pixel(779, 503)[0] > 220);
    assert!(peak.get_pixel(771, 495)[0] > 220);
    assert!(gas.get_pixel(723, 447)[0] < 60);
    assert_eq!(wake.get_pixel(779, 503).0, [0; 3]);
    let oblique = read("optical-oblique-gas", 6.65625);
    assert!(oblique.get_pixel(730, 495)[0] > 220);
    assert!(oblique.get_pixel(685, 450)[0] < 120);
    // A 2-degree view into the nose must retain a bright disk, not a
    // line. From directly behind, the opaque rock hides the whole core.
    let axial = read("optical-axial-gas", 6.65625);
    let rear = read("optical-downstream-gas", 6.65625);
    for x in 625..655 {
        for y in 385..415 {
            assert!(axial.get_pixel(x, y)[0] > 220);
            assert_eq!(rear.get_pixel(x, y).0, [0; 3]);
        }
    }
    // Equidistant from the nose, the amber and ivory planes should differ
    // by at least a quarter of the blue range despite the bright red core.
    assert!(axial.get_pixel(648, 405)[2].saturating_sub(axial.get_pixel(632, 394)[2]) > 63);
    // Probe outside the roughly 32-pixel rock radius on all sides.
    for (x, y) in [(600, 400), (680, 400), (640, 360), (640, 440)] {
        assert!(axial.get_pixel(x, y)[0] > 170);
        assert!(rear.get_pixel(x, y)[0] > 170);
    }
    for (name, t) in [("entry-gas", 0.), ("20s-gas", 20.)] {
        assert!(read(name, t).as_raw().iter().all(|&v| v == 0));
    }
    // The 14 m tracking view samples only a fraction of one RK step.
    // Every column across the bright core must receive light. At ten
    // times the range this includes the old 16 m cutoff (near x=570).
    let wide = read("optical-wide-wake", 6.65625);
    let trail = read("optical-trail-wake", 6.65625);
    let column = |im: &image::RgbImage, x| (0..800).map(|y| im.get_pixel(x, y)[0]).max().unwrap();
    assert!((300..710).all(|x| column(&wake, x) > 180));
    assert!((260..640).all(|x| column(&wide, x) > 80));
    // At 50x range the old 16 ms tail reached x=400. The new tip
    // ends inside 200 m and fades through a dim, broken fringe.
    assert!((300..420).all(|x| column(&trail, x) == 0));
    let fringe = (450..520).map(|x| column(&trail, x)).max().unwrap();
    assert!((5..60).contains(&fringe));
    // A separate wisp beyond the gap must clear quantization noise.
    let wisp = (470..500).map(|x| column(&trail, x)).max().unwrap();
    let gap = (500..515).map(|x| column(&trail, x)).min().unwrap();
    assert!(wisp > gap + 3);
    assert!(column(&trail, 550) > 60 && column(&trail, 600) > 120);
    // Allow 12 codes per pixel for subpixel sampling and grain highlights.
    for x in 350..625 {
        assert!(column(&trail, x).abs_diff(column(&trail, x + 1)) < 12);
    }
    assert!(read("entry-wake", 0.).as_raw().iter().all(|&v| v == 0));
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
    // 1% allows half-float rounding over the additive layers.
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
    // In the leveled approach pose the rock spans roughly 30 px. Count
    // amber pixels in a generous box to allow for rounding and partial
    // immersion. Only part of the disk should survive the center crossing.
    let amber = |im: &image::RgbImage| {
        image::imageops::crop_imm(im, 600, 480, 100, 90)
            .to_image()
            .pixels()
            .filter(|p| p[0] > 140 && p[0].saturating_sub(p[1]) > 20)
            .count()
    };
    let contact_s = 37.993361953;
    let impact = read("impact", contact_s);
    let strike = read("strike", contact_s + 0.065);
    assert!(amber(&impact) > 600);
    assert!(amber(&last) > 200 && amber(&last) < amber(&impact));
    assert_eq!(amber(&strike), 0);

    // Pale foam clears the muted sea by > 30 sRGB codes. Require broad
    // coverage above the waterline first and in the outer wave later,
    // leaving margin for edge rasterization on different adapters.
    let foam = |im: &image::RgbImage, x, y, w, h| {
        image::imageops::crop_imm(im, x, y, w, h)
            .to_image()
            .pixels()
            .filter(|p| p[0] > 150 && p[1] > 180 && p[2] > 180)
            .count()
    };
    assert_eq!(foam(&impact, 150, 180, 980, 520), 0);
    assert!(foam(&strike, 490, 200, 300, 390) > 1500);
    for (name, age) in [("crown", 0.35), ("splash", 0.74)] {
        let im = read(name, contact_s + age);
        assert!(foam(&im, 150, 180, 980, 210) > 2000);
    }
    let ripples = read("ripples", contact_s + 2.5);
    assert_eq!(foam(&ripples, 150, 180, 980, 210), 0);
    // Check actual size in the north-up camera. Its 16 m vertical
    // span gives 50 px/m at sea level. The five meter bars begin at
    // x=50. Allow a two-pixel edge for MSAA and the 5 mm bar lift.
    let scaled = read("ripples-scale", contact_s + 2.5);
    for x in 52..298 {
        let segment = (x - 50) / 50;
        if (2..48).contains(&((x - 50) % 50)) {
            let red = scaled.get_pixel(x, 745)[0];
            assert!(if segment % 2 == 0 {
                red > 210
            } else {
                red < 40
            });
        }
    }
    // Opposite corners of the two dodecagons expose different pieces
    // of foam. Look along the same east-west diameter in both captures.
    // Allow 8 px for the width of the foam and its small elevation.
    for (im, outer_m, inner_m) in [
        (read("fall-scale", contact_s + 1.42), 7.568, 4.438),
        (scaled, 10.947, 7.817),
    ] {
        for x in [640. + outer_m * 25., 640. - inner_m * 25.] {
            assert!(foam(&im, x as u32 - 8, 398, 17, 5) > 8);
        }
    }
    for (name, age) in [("settled", 5.), ("splash-natural", 0.74)] {
        assert_eq!(foam(&read(name, contact_s + age), 0, 180, 1280, 620), 0);
    }
}
